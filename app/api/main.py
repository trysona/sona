from __future__ import annotations

import asyncio
import logging
import os
import subprocess
from contextlib import asynccontextmanager
from pathlib import Path

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, JSONResponse, RedirectResponse

from app.api.auth import SanctionedError
from starlette.middleware.gzip import GZipMiddleware

from app.api.privacy import PrivacyMiddleware
from app.api.routers import (
    accounts, announcements, clips, device_login, browse, connect, exclusives, extras, catalog, friends, history, home, karaoke, library, lyrics, party,
    public, internal,
    playlists,
    local, prefs, search, share, stats, stream, tv, uploads, user_settings,
)
from app.api.routers import health as health_admin
from app.api.state import ApiDeps
from app.config import load_settings
from app.services import alerts, audio_vault, karaoke as karaoke_service, lookup, playlist_import, sosie, stream_health, youtube_session, ytdlp_updater
from app.services.backup import run_backups
from app.services.discord_storage import DiscordStorage
from app.services.lyrics import LyricsService
from app.db.database import Database
from app.db.repository import Repository
from app.logging_config import setup_logging
from app.providers.apple import AppleMusicClient
from app.providers.deezer import DeezerClient
from app.providers.lastfm_auth import LastfmAuthClient
from app.services.sona_accounts import SonaAccounts
from app.providers.lrclib import LrclibClient
from app.providers.musicbrainz import MusicBrainzClient
from app.providers.musixmatch import MusixmatchClient
from app.providers.genius import GeniusClient
from app.providers.netease import NeteaseClient
from app.providers.spotify import SpotifyClient

logger = logging.getLogger(__name__)


def _server_version() -> str:
    """Commit Git en cours (les 7 premiers caractères), ou « inconnue »."""
    try:
        out = subprocess.run(
            ["git", "rev-parse", "--short=7", "HEAD"], capture_output=True, text=True, timeout=5,
            cwd=Path(__file__).resolve().parents[2],
        )
        return out.stdout.strip() or "inconnue"
    except (OSError, subprocess.SubprocessError):
        return "inconnue"


SERVER_VERSION = _server_version()


@asynccontextmanager
async def lifespan(app: FastAPI):
    setup_logging()
    settings = load_settings()
    if not settings.api_token:
        logger.warning(
            "API_TOKEN manquant dans .env : seules les connexions Last.fm de l'app sont acceptées."
        )

    db = Database(settings.database_path)
    await db.connect()
    deezer = DeezerClient()
    apple = AppleMusicClient()
    spotify = SpotifyClient(settings.spotify_client_id, settings.spotify_client_secret)
    lrclib = LrclibClient()
    netease = NeteaseClient() if settings.lyrics_extra_sources else None
    musixmatch = MusixmatchClient(settings.musixmatch_token) if settings.lyrics_extra_sources else None
    genius = GeniusClient() if settings.lyrics_extra_sources else None
    musicbrainz = MusicBrainzClient()
    lastfm_auth = (
        LastfmAuthClient(settings.lastfm_api_key, settings.lastfm_api_secret)
        if settings.lastfm_api_key and settings.lastfm_api_secret
        else None
    )

    accounts = (
        SonaAccounts(settings.sona_accounts_url, settings.sona_internal_secret)
        if settings.sona_accounts_url and settings.sona_internal_secret
        else None
    )

    # Un import de playlist coupé par un redémarrage ne reprendra pas.
    await Repository(db).playlists_fail_interrupted_imports()

    app.state.deps = ApiDeps(
        settings=settings,
        repo=Repository(db),
        deezer=deezer,
        apple=apple,
        spotify=spotify,
        lrclib=lrclib,
        lastfm_auth=lastfm_auth,
        accounts=accounts,
        musicbrainz=musicbrainz,
        lyrics=LyricsService(Repository(db), lrclib, netease, musixmatch, genius),
        exclusive_storage=DiscordStorage(settings.exclusives_webhook, key=settings.storage_key),
        vault_storage=DiscordStorage(settings.audio_vault_webhook or settings.exclusives_webhook, key=settings.storage_key),
    )
    logger.info("API Sona démarrée (utilisateur API #%d)", settings.api_user_id)
    # Tâches de fond (sauvegarde quotidienne, surveillance…) — jamais pendant les tests.
    backups = None
    watcher = None
    syncer = None
    vaulter = None
    twins = None
    if "PYTEST_CURRENT_TEST" not in os.environ:
        # Toujours : confiées au bot, plus personne ne sauvegardait une fois celui-ci arrêté.
        backups = asyncio.create_task(run_backups(settings.database_path, settings.backup_dir))
        watcher = asyncio.create_task(_watch_streaming(app.state.deps))
        # Playlists importées : leurs nouveaux titres, une fois par jour.
        syncer = asyncio.create_task(playlist_import.auto_sync_loop(app.state.deps))
        # Karaoké : la nuit, séparation des titres les plus écoutés.
        karaoke_service.start_nightly(app.state.deps)
        # Coffre Drivecord : met peu à peu de côté les titres déjà sur le disque.
        vaulter = asyncio.create_task(audio_vault.backfill_loop(app.state.deps))
        # Sosie musical : calculé hors requête.
        twins = asyncio.create_task(sosie.background_loop(app.state.deps))
        cron = asyncio.create_task(asyncio.to_thread(ytdlp_updater.ensure_cron))
        app.state.cron_task = cron  # gardée : sans référence elle pourrait disparaître avant la fin
    try:
        yield
    finally:
        for task in (backups, watcher, syncer, vaulter, twins):
            if task is not None:
                task.cancel()
        karaoke_service.reset()
        await deezer.aclose()
        await apple.aclose()
        await spotify.aclose()
        await lrclib.aclose()
        await app.state.deps.exclusive_storage.aclose()
        await app.state.deps.vault_storage.aclose()
        for client in (netease, musixmatch, genius):
            if client is not None:
                await client.aclose()
        await musicbrainz.aclose()
        if lastfm_auth is not None:
            await lastfm_auth.aclose()
        if accounts is not None:
            await accounts.aclose()
        await db.close()


async def _watch_streaming(deps: ApiDeps) -> None:
    """Surveille la santé de la lecture : les admins sont prévenus d'une
    panne (et de son retour à la normale), avec quoi faire."""
    youtube_session.register_notifier(lambda text: alerts.send(deps.settings, text))
    previous = "ok"
    while True:
        await asyncio.sleep(60)
        current = stream_health.status()
        message = stream_health.alert_for(previous, current)
        previous = current["state"]
        if message:
            logger.warning("Santé de la lecture : %s", message.splitlines()[0])
            await alerts.send(deps.settings, message)
            if current["cause"] == "cookies" and deps.settings.youtube_cookies_file:
                youtube_session.schedule_session_check(deps.settings.youtube_cookies_file, "panne de lecture")


class GZipExceptStream:
    """Compression gzip des réponses JSON (listes de titres, mixes, stats :
    bien plus rapides en 4G/5G), jamais de l'audio : les requêtes `Range` du
    lecteur exigent les octets tels quels."""

    def __init__(self, app) -> None:
        self.app = app
        self.gzip = GZipMiddleware(app, minimum_size=1024)

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] == "http" and not scope.get("path", "").startswith("/stream"):
            await self.gzip(scope, receive, send)
        else:
            await self.app(scope, receive, send)


def create_app() -> FastAPI:
    app = FastAPI(
        title="Sona API",
        description="API privée servant de backend à l'app iOS de Sona.",
        lifespan=lifespan,
    )
    @app.exception_handler(SanctionedError)
    async def _sanctioned(_request, exc: SanctionedError):
        return JSONResponse(exc.body, status_code=403)

    # Une source que le catalogue ne connaît pas (un CD, qui ne se lit que sur le PC…) : demande invalide, pas une panne.
    @app.exception_handler(lookup.UnknownSourceError)
    async def _unknown_source(_request, exc: lookup.UnknownSourceError):
        return JSONResponse({"detail": f"Source inconnue : {exc}"}, status_code=400)

    # Deezer, Apple, YouTube… en panne là où la route ne l'attendait pas : c'est la source qui ne répond pas, pas Sona.
    async def _provider(_request, exc: Exception):
        return JSONResponse({"detail": str(exc)}, status_code=502)

    for error in lookup.ProviderErrors:
        app.add_exception_handler(error, _provider)

    # Un nombre que la base ne peut pas contenir (ou une date hors du calendrier).
    @app.exception_handler(OverflowError)
    async def _too_big(_request, _exc: OverflowError):
        return JSONResponse({"detail": "Nombre hors limites."}, status_code=422)

    # Le premier ajouté est le plus près des routes : il lit les réponses avant leur compression.
    app.add_middleware(PrivacyMiddleware)
    app.add_middleware(GZipExceptStream)
    # Sona web hébergé ailleurs (Vercel) : appels de l'API depuis une autre
    # adresse. Sans risque ici : l'authentification passe par un jeton
    # (en-tête Authorization), jamais par un cookie.
    app.add_middleware(
        CORSMiddleware, allow_origins=["*"], allow_methods=["*"], allow_headers=["*"],
        expose_headers=["Content-Length", "Content-Range", "Accept-Ranges"],
    )
    app.include_router(accounts.router)
    app.include_router(internal.router)
    app.include_router(search.router)
    app.include_router(catalog.router)
    app.include_router(stream.router)
    app.include_router(clips.router)
    app.include_router(local.router)
    app.include_router(uploads.router)
    app.include_router(exclusives.router)
    app.include_router(karaoke.router)
    app.include_router(library.router)
    app.include_router(history.router)
    app.include_router(user_settings.router)
    app.include_router(prefs.router)
    app.include_router(browse.router)
    app.include_router(lyrics.router)
    app.include_router(stats.router)
    app.include_router(playlists.router)
    app.include_router(friends.router)
    app.include_router(home.router)
    app.include_router(party.router)
    app.include_router(tv.router)
    app.include_router(connect.router)
    app.include_router(device_login.router)
    app.include_router(health_admin.router)
    app.include_router(extras.router)
    app.include_router(public.router)
    app.include_router(share.router)
    app.include_router(announcements.router)

    @app.get("/health", tags=["health"])
    async def health() -> dict:
        # `version` : commit déployé — l'app l'affiche dans ses réglages, pour
        # savoir d'un coup d'œil si le serveur est à jour.
        # `streaming` : la lecture marche-t-elle ? (surveillance GitHub).
        health_state = stream_health.status()
        return {"status": "ok", "version": SERVER_VERSION,
                "streaming": health_state["state"], "streaming_cause": health_state["cause"],
                # Au moins un titre lancé récemment : la lecture marche vraiment.
                "streaming_verified": health_state["recent_ok"] > 0}

    # Sona sur ordinateur (dossier `web/` du dépôt, le même que sur Vercel),
    # qui passe ensuite par la même API.
    web_dir = Path(__file__).resolve().parents[2] / "web"
    # Liste fermée : rien d'autre du disque n'est servi par cette route.
    web_files = {"": ("index.html", "text/html"), "app.css": ("app.css", "text/css"),
                 "app.js": ("app.js", "application/javascript"),
                 # Habillage de l'app d'ordinateur (desktop/), sans effet sur le web.
                 "desktop.css": ("desktop.css", "text/css"),
                 # Appli installable (écran d'accueil du téléphone).
                 "sw.js": ("sw.js", "application/javascript"),
                 "manifest.webmanifest": ("manifest.webmanifest", "application/manifest+json")}
    # Comptes (Supabase) : scripts et styles de l'interface.
    for script in ("accounts.js", "accounts-ui.js", "accounts-settings.js", "accounts-social.js", "accounts-admin.js", "accounts-party.js", "station.js", "sidebar.js", "silk.js", "telecharger.js", "sonadump.js", "sonami.js", "hiver.js", "nouvelan.js", "mix.js", "accueil.js", "v3.js", "annonces.js", "maj.js", "cd.js", "communaute.js", "clips.js", "lecteur.js", "paroles.js", "diffusion.js", "vitrine.js", "voiture.js", "catalogue.js", "dessins.js", "telephone.js"):
        web_files[script] = (script, "application/javascript")
    web_files["accounts.css"] = ("accounts.css", "text/css")
    web_files["sidebar.css"] = ("sidebar.css", "text/css")
    web_files["pochette.css"] = ("pochette.css", "text/css")
    web_files["sonadump.css"] = ("sonadump.css", "text/css")
    web_files["accueil.css"] = ("accueil.css", "text/css")
    web_files["communaute.css"] = ("communaute.css", "text/css")
    web_files["paysage.css"] = ("paysage.css", "text/css")
    web_files["voiture.css"] = ("voiture.css", "text/css")
    web_files["telephone.css"] = ("telephone.css", "text/css")
    web_files["clips.css"] = ("clips.css", "text/css")
    web_files["lecteur.css"] = ("lecteur.css", "text/css")
    web_files["paroles.css"] = ("paroles.css", "text/css")
    web_files["vendor/supabase.js"] = ("vendor/supabase.js", "application/javascript")
    web_files["vendor/qrcode.js"] = ("vendor/qrcode.js", "application/javascript")
    for icon in ("icon-192.png", "icon-512.png", "maskable-512.png", "apple-touch-icon.png", "favicon-64.png"):
        web_files[f"icons/{icon}"] = (f"icons/{icon}", "image/png")
    web_files["icons/favicon.svg"] = ("icons/favicon.svg", "image/svg+xml")
    web_files["icons/favicon.ico"] = ("icons/favicon.ico", "image/x-icon")
    # Polices du site (Pricedown du thème GTA VI, IBM Plex Mono, Space Mono) : sans cette route elles
    # recevaient la page d'accueil. Liste établie au démarrage, uniquement des .woff2 de web/fonts.
    for font in sorted((web_dir / "fonts").glob("*.woff2")):
        web_files[f"fonts/{font.name}"] = (f"fonts/{font.name}", "font/woff2")

    @app.get("/web", include_in_schema=False)
    async def web_root() -> RedirectResponse:
        return RedirectResponse("/web/")

    @app.get("/web/{name:path}", include_in_schema=False)
    async def web(name: str) -> FileResponse:
        file, media_type = web_files.get(name, web_files[""])
        return FileResponse(web_dir / file, media_type=media_type, headers={"Cache-Control": "no-cache"})

    return app


app = create_app()
