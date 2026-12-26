from __future__ import annotations

import os
import shutil
from dataclasses import dataclass, field
from datetime import date
from pathlib import Path

from dotenv import load_dotenv

BASE_DIR = Path(__file__).resolve().parent.parent

load_dotenv(BASE_DIR / ".env")


def _parse_ids(raw: str | None) -> frozenset[int]:
    if not raw:
        return frozenset()
    ids = set()
    for chunk in raw.split(","):
        chunk = chunk.strip()
        if chunk:
            ids.add(int(chunk))
    return frozenset(ids)


# Le client Google (PUBLIC) du projet Supabase de Sona ; un autre projet donne le sien dans `GOOGLE_CLIENT_ID`.
SONA_SUPABASE_URL = "https://gllporndfbxalznddgfz.supabase.co"
SONA_GOOGLE_CLIENT_ID = "493672404640-pkii7a1i7aah1tee0spftlv5hsh19793.apps.googleusercontent.com"


def google_client(value: str | None, supabase_url: str | None) -> str | None:
    """`GOOGLE_CLIENT_ID`, sinon celui de Sona pour son projet Supabase. Variable présente mais vide : pas de client."""
    if value is None and (supabase_url or "").strip().rstrip("/") == SONA_SUPABASE_URL:
        return SONA_GOOGLE_CLIENT_ID
    return (value or "").strip() or None


@dataclass(frozen=True)
class Settings:
    bot_token: str | None
    allowed_user_ids: frozenset[int]
    spotify_client_id: str | None
    spotify_client_secret: str | None
    ffmpeg_path: str
    database_path: Path
    youtube_cookies_file: Path | None
    backup_dir: Path
    downloads_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "cache")
    # API privée pour l'app iOS : jeton fixe à présenter dans l'en-tête
    # `Authorization: Bearer <token>`. None désactive l'API (pas de compte,
    # pas de whitelist Telegram côté API : usage strictement personnel).
    api_token: str | None = None
    # Identifiant utilisateur interne utilisé pour la bibliothèque, l'historique
    # et les réglages côté API (indépendant des `user_id` Telegram).
    api_user_id: int = 1
    # À partir de cette date, le Sonadump de l'année en cours est consultable (les admins le voient avant).
    sonadump_open_from: date = date(2026, 12, 1)
    stream_cache_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "stream_cache")
    # Dossier de musique lossless (FLAC, ALAC, WAV…) lu tel quel, sans
    # réencodage (services/local_library.py). None : fonction désactivée.
    local_music_dir: Path | None = None
    # Exclus (titres inédits ajoutés par l'admin) : webhook Discord qui sert
    # de stockage (services/discord_storage.py) et dossier de cache des
    # fichiers déjà rassemblés. Sans webhook : section désactivée.
    exclusives_webhook: str | None = None
    # Coffre audio Drivecord (services/audio_vault.py) : copie de secours des titres
    # préparés, relue quand le cache du disque les a effacés. Utilise son propre
    # webhook (AUDIO_VAULT_WEBHOOK) ou, à défaut, celui des exclus ; AUDIO_VAULT=0 le coupe.
    audio_vault: bool = True
    audio_vault_webhook: str | None = None
    # Fichiers envoyés par les gens (« Mes fichiers ») et place permise par compte.
    uploads_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "uploads")
    upload_quota_mb: int = 1024
    # Clé de chiffrement de tout ce qui part sur Discord (32 octets).
    storage_key: bytes | None = None
    # Alertes aux administrateurs (panne de lecture, demande d'accès).
    alerts_webhook: str | None = None
    # Rattrapage : les titres déjà dans le cache du disque sont envoyés peu à peu
    # au coffre (AUDIO_VAULT_BACKFILL=0 pour ne garder que les nouveaux titres).
    audio_vault_backfill: bool = True
    exclusives_cache_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "exclusives")
    # Clips vidéo (image et son) téléchargés quand YouTube refuse le relais direct : au-delà de
    # cette taille, les clips regardés il y a le plus longtemps sont supprimés.
    clips_cache_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "clips")
    clips_cache_max_mb: int = 3072
    # Import de l'historique Last.fm dans les stats d'écoute (optionnel) :
    # clé API gratuite (https://www.last.fm/api/account/create) + pseudo.
    # Taille maximale des fichiers audio gardés pour l'app (data/stream_cache) :
    # au-delà, les titres écoutés il y a le plus longtemps sont supprimés.
    stream_cache_max_mb: int = 2048
    lastfm_api_key: str | None = None
    lastfm_user: str | None = None
    # Secret partagé de l'application Last.fm : nécessaire à la connexion
    # « Se connecter avec Last.fm » de l'app et au scrobbling.
    lastfm_api_secret: str | None = None
    # Pseudos Last.fm administrateurs de l'app (acceptés d'office, accès au
    # panel d'admin). Par défaut : LASTFM_USER.
    admin_lastfm_users: frozenset[str] = frozenset()
    # Comptes (service Rust `sona-accounts`) : adresse interne et secret partagé. Sans eux, seuls les anciens
    # jetons (API_TOKEN, sessions Last.fm) fonctionnent et il n'y a aucun ami.
    sona_accounts_url: str | None = None
    sona_internal_secret: str | None = None
    # Valeurs PUBLIQUES du projet Supabase (adresse + clé « anon »), données aux apps natives via GET /auth/config.
    supabase_url: str | None = None
    supabase_anon_key: str | None = None
    # Identifiant client Google (PUBLIC, le même que dans Supabase) : avec lui, les apps passent par trysona.fr et Google
    # n'affiche plus l'adresse du projet Supabase. Déjà connu pour le projet de Sona (`google_client`) ; vide : Supabase.
    google_client_id: str | None = None
    # UUID Supabase du propriétaire : lui seul gère la lecture (vide : tous les administrateurs).
    owner_uid: str | None = None
    # Karaoké (app/services/karaoke.py) : pistes voix / instru séparées par
    # IA, gardées dans `karaoke_dir` (les plus anciennes supprimées au-delà
    # de la taille max), et modèle de séparation téléchargé dans
    # `models_dir` à la première utilisation — jamais dans le dépôt.
    karaoke_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "karaoke")
    models_dir: Path = field(default_factory=lambda: BASE_DIR / "data" / "models")
    karaoke_cache_max_mb: int = 1500
    # Cœurs donnés au calcul (en priorité basse : l'API passe toujours avant).
    karaoke_threads: int = 2
    # Paroles (services/lyrics.py) : en plus de LRCLIB, NetEase et Musixmatch
    # (mot par mot). LYRICS_EXTRA_SOURCES=0 n'interroge que LRCLIB.
    lyrics_extra_sources: bool = True
    # Jeton d'utilisateur Musixmatch (app de bureau) : sans lui, Musixmatch
    # ne répond plus correctement et reste en veille.
    musixmatch_token: str | None = None
    # Liens de partage (routers/share.py) : adresse publique HTTPS de l'API,
    # telle qu'on la voit d'Internet (« https://sona.exemple.fr »), pour
    # fabriquer les liens /s/… ; sinon celle de la requête reçue. Et adresse
    # du site Sona, pour le bouton « Ouvrir dans Sona » de la page publique.
    share_base_url: str | None = None
    web_app_url: str | None = None

    @property
    def is_private_mode(self) -> bool:
        return len(self.allowed_user_ids) > 0


def resolve_youtube_cookies_file() -> Path | None:
    """Fichier de cookies YouTube : `YOUTUBE_COOKIES_FILE`, sinon
    `data/cookies.txt`. None s'il n'existe pas."""
    cookies_raw = os.getenv("YOUTUBE_COOKIES_FILE", "").strip()
    cookies_file = Path(cookies_raw) if cookies_raw else (BASE_DIR / "data" / "cookies.txt")
    if not cookies_file.is_absolute():
        cookies_file = BASE_DIR / cookies_file
    return cookies_file if cookies_file.is_file() else None


def _storage_key(raw: str) -> bytes | None:
    """64 caractères hexadécimaux (`openssl rand -hex 32`). Une valeur mal formée arrête le démarrage."""
    raw = raw.strip()
    if not raw:
        return None
    try:
        key = bytes.fromhex(raw)
    except ValueError:
        key = b""
    if len(key) != 32:
        raise RuntimeError("STORAGE_KEY doit faire 64 caractères hexadécimaux (openssl rand -hex 32).")
    return key


def load_settings() -> Settings:
    # Optionnel ici : seul le bot Telegram (run.py) en a besoin, pas l'API
    # (run_api.py), qui peut donc tourner sans jamais créer de bot Telegram.
    token = os.getenv("BOT_TOKEN", "").strip() or None

    db_path_raw = os.getenv("DATABASE_PATH", "data/sona.db").strip()
    db_path = Path(db_path_raw)
    if not db_path.is_absolute():
        db_path = BASE_DIR / db_path
    db_path.parent.mkdir(parents=True, exist_ok=True)

    ffmpeg = os.getenv("FFMPEG_PATH", "").strip() or shutil.which("ffmpeg") or "ffmpeg"

    downloads_dir = BASE_DIR / "data" / "cache"
    downloads_dir.mkdir(parents=True, exist_ok=True)

    cookies_file = resolve_youtube_cookies_file()

    backup_dir_raw = os.getenv("BACKUP_DIR", "data/backups").strip() or "data/backups"
    backup_dir = Path(backup_dir_raw)
    if not backup_dir.is_absolute():
        backup_dir = BASE_DIR / backup_dir

    stream_cache_dir = BASE_DIR / "data" / "stream_cache"
    stream_cache_dir.mkdir(parents=True, exist_ok=True)

    api_user_id_raw = os.getenv("API_USER_ID", "").strip()

    def data_dir(name: str, default: str) -> Path:
        raw = Path(os.getenv(name, "").strip() or default)
        return raw if raw.is_absolute() else BASE_DIR / raw

    return Settings(
        bot_token=token,
        allowed_user_ids=_parse_ids(os.getenv("ALLOWED_USER_IDS")),
        spotify_client_id=os.getenv("SPOTIFY_CLIENT_ID", "").strip() or None,
        spotify_client_secret=os.getenv("SPOTIFY_CLIENT_SECRET", "").strip() or None,
        ffmpeg_path=ffmpeg,
        database_path=db_path,
        youtube_cookies_file=cookies_file,
        backup_dir=backup_dir,
        downloads_dir=downloads_dir,
        api_token=os.getenv("API_TOKEN", "").strip() or None,
        api_user_id=int(api_user_id_raw) if api_user_id_raw else 1,
        sonadump_open_from=date.fromisoformat(os.getenv("SONADUMP_OPEN_FROM", "").strip() or "2026-12-01"),
        stream_cache_dir=stream_cache_dir,
        local_music_dir=(data_dir("LOCAL_MUSIC_DIR", "") if os.getenv("LOCAL_MUSIC_DIR", "").strip() else None),
        exclusives_webhook=os.getenv("DISCORD_STORAGE_WEBHOOK", "").strip() or None,
        audio_vault=os.getenv("AUDIO_VAULT", "1").strip().lower() not in ("0", "false", "non", "no"),
        audio_vault_webhook=os.getenv("AUDIO_VAULT_WEBHOOK", "").strip() or None,
        alerts_webhook=os.getenv("ALERTS_DISCORD_WEBHOOK", "").strip() or None,
        storage_key=_storage_key(os.getenv("STORAGE_KEY", "")),
        audio_vault_backfill=os.getenv("AUDIO_VAULT_BACKFILL", "1").strip().lower() not in ("0", "false", "non", "no"),
        exclusives_cache_dir=data_dir("EXCLUSIVES_CACHE_DIR", "data/exclusives"),
        clips_cache_dir=data_dir("CLIPS_CACHE_DIR", "data/clips"),
        clips_cache_max_mb=int(os.getenv("CLIPS_CACHE_MAX_MB", "").strip() or 3072),
        stream_cache_max_mb=int(os.getenv("STREAM_CACHE_MAX_MB", "").strip() or 2048),
        lastfm_api_key=os.getenv("LASTFM_API_KEY", "").strip() or None,
        lastfm_user=os.getenv("LASTFM_USER", "").strip() or None,
        lastfm_api_secret=os.getenv("LASTFM_API_SECRET", "").strip() or None,
        karaoke_dir=data_dir("KARAOKE_DIR", "data/karaoke"),
        models_dir=data_dir("MODELS_DIR", "data/models"),
        uploads_dir=data_dir("UPLOADS_DIR", "data/uploads"),
        upload_quota_mb=int(os.getenv("UPLOAD_QUOTA_MB", "").strip() or 1024),
        karaoke_cache_max_mb=int(os.getenv("KARAOKE_CACHE_MAX_MB", "").strip() or 1500),
        karaoke_threads=int(os.getenv("KARAOKE_THREADS", "").strip() or min(2, os.cpu_count() or 1)),
        lyrics_extra_sources=os.getenv("LYRICS_EXTRA_SOURCES", "1").strip().lower() not in ("0", "false", "non", "no"),
        musixmatch_token=os.getenv("MUSIXMATCH_TOKEN", "").strip() or None,
        share_base_url=os.getenv("SHARE_BASE_URL", "").strip().rstrip("/") or None,
        web_app_url=os.getenv("SONA_WEB_URL", "").strip().rstrip("/") or None,
        sona_accounts_url=os.getenv("SONA_ACCOUNTS_URL", "").strip().rstrip("/") or None,
        sona_internal_secret=os.getenv("INTERNAL_API_SECRET", "").strip() or None,
        supabase_url=os.getenv("SUPABASE_URL", "").strip().rstrip("/") or None,
        supabase_anon_key=os.getenv("SUPABASE_ANON_KEY", "").strip() or None,
        google_client_id=google_client(os.getenv("GOOGLE_CLIENT_ID"), os.getenv("SUPABASE_URL")),
        owner_uid=os.getenv("SONA_OWNER_UID", "").strip().lower() or None,
        admin_lastfm_users=frozenset(
            name.strip().casefold()
            for name in (os.getenv("ADMIN_LASTFM_USERS") or os.getenv("LASTFM_USER") or "").split(",")
            if name.strip()
        ),
    )
