"""Import d'une playlist dans l'app : Deezer, Spotify, Apple Music, YouTube /
YouTube Music et SoundCloud (playlists et likes publics).

L'import tourne en tâche de fond : la playlist est créée tout de suite
(« import en cours »), l'app suit l'avancement, et les morceaux arrivent
d'un bloc à la fin, dans l'ordre d'origine.

Chaque morceau est rapproché de son équivalent Deezer (par ISRC quand on
l'a, sinon par titre, artiste, version et durée) : c'est Deezer qui donne
pochette, album, fiche artiste et radio dans l'app. Le rapport d'import
(`playlist_import_items`) garde, titre par titre, ce qui a été retenu :
- « trouvé » : même enregistrement, sans doute possible ;
- « incertain » : retenu, mais à vérifier (durée un peu différente, titre
  approchant, ou pas d'équivalent au catalogue : l'audio sera cherché
  d'après le titre) ;
- « introuvable ».
Chaque titre se corrige à la main (`fix_item`) : valider, retirer, choisir
un autre titre, ou coller un lien YouTube / SoundCloud.

La resynchronisation (`start_reimport`, et chaque jour toute seule) relit
la playlist d'origine et n'ajoute que les nouveaux titres : les corrections
et l'ordre choisi dans Sona sont gardés.
"""

from __future__ import annotations

import asyncio
import csv
import logging
import re
import time
import unicodedata
from collections import Counter
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone

import httpx

from app.db.repository import ImportItem
from app.providers import youtube
from app.providers.apple import AppleMusicError
from app.providers.base import ExternalPlaylist, TrackInfo
from app.providers.deezer import DeezerError
from app.providers.link_detect import resolve_link, spotify_uris_to_links
from app.providers.soundcloud import SoundcloudError, shared_client as soundcloud_client
from app.providers.spotify import PLAYLIST_MAX_TRACKS, SpotifyError

logger = logging.getLogger(__name__)

_APPLE_PLAYLIST_RE = re.compile(
    r"https?://(?:[a-z]+\.)?music\.apple\.com/[a-z]{2}/playlist/[^\s?#]+", re.IGNORECASE
)
_SPOTIFY_SHORT_RE = re.compile(r"https?://(?:spotify\.link|spotify\.app\.link)/\S+", re.IGNORECASE)
_URL_RE = re.compile(r"https?://\S+")

# Deezer tolère 50 requêtes par 5 s et par adresse IP : on reste en dessous,
# le serveur sert aussi l'app pendant ce temps.
DEEZER_REQUESTS_PER_SECOND = 7
MATCH_CONCURRENCY = 3
DURATION_TOLERANCE_SECONDS = 8
# En dessous, même enregistrement sans hésiter ; au-delà (jusqu'à la
# tolérance), « incertain ».
SURE_DURATION_GAP = 3
# Resynchronisation automatique des playlists importées.
AUTO_SYNC_EVERY = timedelta(hours=24)
AUTO_SYNC_CHECK_SECONDS = 3600
# Le temps laissé à la lecture d'une playlist avant de répondre à l'app : au-delà, elle continue en tâche de fond.
READ_FIRST_SECONDS = 9

SOURCE_LABELS = {
    "deezer": "Deezer", "spotify": "Spotify", "apple": "Apple Music",
    "youtube": "YouTube", "soundcloud": "SoundCloud", "appareil": "l'iPhone",
}


class PlaylistImportError(Exception):
    """Erreur à montrer telle quelle dans l'app."""


@dataclass(slots=True)
class PlaylistLink:
    source: str  # "deezer" | "spotify" | "apple" | "youtube" | "soundcloud"
    ref: str  # identifiant (Deezer, Spotify, YouTube) ou URL de la page (Apple, SoundCloud)
    url: str
    kind: str = "playlist"  # ou « likes » (SoundCloud), « titres » (liens Spotify collés), « csv » (fichier Exportify)
    name: str | None = None  # nom du fichier importé


EXPORTIFY_MAX_TRACKS = 3000
_SPOTIFY_TRACK_RE = re.compile(r"(?:open\.spotify\.com/(?:intl-[a-z-]+/)?track/|spotify:track:)([A-Za-z0-9]{22})")


def _is_exportify(text: str) -> bool:
    """Fichier CSV d'Exportify : une ligne d'en-têtes puis une ligne par titre.
    exportify.net écrit « Track URI,ISRC,… » sans guillemets ; exportify.app met
    tout entre guillemets, avec des en-têtes traduits."""
    lines = text.lstrip("\ufeff \r\n").split("\n", 2)
    if len(lines) < 2:
        return False
    return lines[0].startswith("Track URI,ISRC,") or (lines[0].startswith('"') and lines[1].startswith('"spotify:'))


def parse_exportify(text: str) -> list[TrackInfo]:
    """Titres d'un fichier Exportify, lus par position. exportify.net : URI, ISRC,
    titre, album, artistes (séparés par « ; »), date, durée en ms. exportify.app :
    0 URI, 1 titre, 3 artistes (virgules d'un nom notées « \\, »), 5 album,
    12 durée en ms, 16 ISRC."""
    rows = csv.reader(text.lstrip("\ufeff \r\n").splitlines(keepends=True))
    net = next(rows, [])[:2] == ["Track URI", "ISRC"]
    tracks = []
    for row in rows:
        if len(row) < (7 if net else 17):
            continue
        if net:
            uri, isrc, title, album, names, _, ms = row[:7]
            artists = names.split(";")
        else:
            uri, title, album, ms, isrc = row[0], row[1], row[5], row[12], row[16]
            artists = [a.replace("\\,", ",") for a in re.split(r"(?<!\\),", row[3])]
        artist = ", ".join(a.strip() for a in artists if a.strip())
        if not uri.startswith(("spotify:track:", "spotify:local:")) or not title or not artist:
            continue
        duration = int(ms) if ms.isdigit() else 0
        tracks.append(TrackInfo(
            source="spotify",
            source_id=uri.rsplit(":", 1)[-1] if uri.startswith("spotify:track:") else "",
            title=title, artist=artist, album=album or None, year=None,
            duration_seconds=duration // 1000 or None, cover_url=None, isrc=isrc or None,
        ))
    return tracks


async def detect_playlist_link(text: str) -> PlaylistLink:
    """Lien de playlist (ou de likes SoundCloud) dans un texte collé."""
    text = text if _is_exportify(text or "") else spotify_uris_to_links(text or "")
    if _is_exportify(text or ""):
        return PlaylistLink("spotify", text, "", kind="csv")
    pasted = _SPOTIFY_TRACK_RE.findall(text or "")
    if len(pasted) >= 2:
        return PlaylistLink("spotify", ",".join(pasted[:PLAYLIST_MAX_TRACKS]), "", kind="titres")
    match = _URL_RE.search(text or "")
    if not match:
        raise PlaylistImportError(
            "Colle le lien de partage d'une playlist Deezer, Spotify, Apple Music, YouTube ou SoundCloud."
        )
    url = match.group(0).rstrip(").,;»\"'")

    apple = _APPLE_PLAYLIST_RE.search(url)
    if apple:
        return PlaylistLink("apple", apple.group(0), url)

    if _SPOTIFY_SHORT_RE.match(url):
        try:
            async with httpx.AsyncClient(follow_redirects=True, timeout=10) as client:
                url = str((await client.get(url)).url)
        except httpx.HTTPError as exc:
            raise PlaylistImportError(f"Lien Spotify injoignable : {exc}") from exc

    detected = await resolve_link(url)
    if detected and detected.kind == "playlist" and detected.source in ("deezer", "spotify", "youtube", "soundcloud"):
        return PlaylistLink(detected.source, detected.ref, url)
    if detected and detected.kind == "likes":
        return PlaylistLink(detected.source, detected.ref, url, kind="likes")
    if detected:
        raise PlaylistImportError("Ce lien n'est pas celui d'une playlist.")
    raise PlaylistImportError(
        "Lien non reconnu : seules les playlists Deezer, Spotify, Apple Music, YouTube (Music) "
        "et SoundCloud (playlists et likes) s'importent."
    )


async def fetch_playlist(deps, link: PlaylistLink) -> ExternalPlaylist:
    try:
        if link.source == "deezer":
            return await deps.deezer.get_playlist_for_import(link.ref)
        if link.source == "spotify":
            if link.kind == "csv":
                return ExternalPlaylist(
                    name=link.name or "Playlist Spotify", description=None, cover_url=None,
                    tracks=parse_exportify(link.ref)[:EXPORTIFY_MAX_TRACKS],
                )
            if link.kind == "titres":
                return await deps.spotify.get_pasted_tracks(link.ref.split(","))
            return await deps.spotify.get_playlist(link.ref)
        if link.source == "youtube":
            return await youtube.get_playlist_for_import(link.ref)
        if link.source == "soundcloud":
            soundcloud = getattr(deps, "soundcloud", None) or soundcloud_client()
            if link.kind == "likes":
                return await soundcloud.get_likes(link.ref)
            return await soundcloud.get_playlist(link.ref)
        return await deps.apple.get_playlist(link.ref)
    except (DeezerError, SpotifyError, AppleMusicError, youtube.YoutubeError, SoundcloudError) as exc:
        raise PlaylistImportError(str(exc)) from exc


# -- Rapprochement avec Deezer ------------------------------------------

def _key(text: str | None) -> str:
    """Forme comparable : sans casse, accents, ponctuation, ni mentions entre
    parenthèses (« (feat. X) », « [Remastered] ») ou après un tiret."""
    text = (text or "").casefold()
    text = re.sub(r"[(\[].*?[)\]]", " ", text)
    text = re.sub(r"\s[-–—]\s.*$", " ", text)
    text = re.sub(r"\b(?:feat|ft)\.?\s.*$", " ", text)
    decomposed = unicodedata.normalize("NFKD", text)
    return "".join(ch for ch in decomposed if ch.isalnum() and not unicodedata.combining(ch))


def _first_artist(artist: str) -> str:
    return re.split(r",|&| x | et | feat\.? | ft\.? ", artist, maxsplit=1, flags=re.IGNORECASE)[0].strip()


# Une autre version que l'enregistrement demandé (« - Live », « (Remix) ») :
# `_key` ne garde pas ces mentions, on les compare à part.
_VERSION_RE = re.compile(
    r"\b(live|remix|rmx|acoustic|acoustique|unplugged|instrumental|karaoke|cover|sped\s*up|slowed|"
    r"nightcore|extended|a\s*cappella|acapella|demo)\b",
    re.IGNORECASE,
)


def _versions(title: str | None) -> set[str]:
    return {re.sub(r"\s+", "", m.lower()) for m in _VERSION_RE.findall(title or "")}


def is_same_track(wanted: TrackInfo, candidate: TrackInfo) -> bool:
    wanted_title, found_title = _key(wanted.title), _key(candidate.title)
    if not wanted_title or not found_title:
        return False
    if not (wanted_title == found_title or wanted_title.startswith(found_title) or found_title.startswith(wanted_title)):
        return False
    if _versions(wanted.title) != _versions(candidate.title):
        return False
    wanted_artist = _key(_first_artist(wanted.artist))
    found_artist = _key(candidate.artist)
    if wanted_artist and found_artist and wanted_artist not in found_artist and found_artist not in _key(wanted.artist):
        return False
    if wanted.duration_seconds and candidate.duration_seconds:
        return abs(wanted.duration_seconds - candidate.duration_seconds) <= DURATION_TOLERANCE_SECONDS
    return True


def match_quality(wanted: TrackInfo, candidate: TrackInfo) -> tuple[str, str | None]:
    """« found » ou « uncertain » (avec la raison) pour un équivalent retenu."""
    if wanted.isrc and candidate.isrc and wanted.isrc.upper() == candidate.isrc.upper():
        return "found", None
    if wanted.duration_seconds and candidate.duration_seconds:
        gap = abs(wanted.duration_seconds - candidate.duration_seconds)
        if gap > SURE_DURATION_GAP:
            return "uncertain", f"Durée différente ({gap} s d'écart) : peut-être une autre version."
    if _key(wanted.title) != _key(candidate.title):
        return "uncertain", f"Titre approchant : « {candidate.title} »."
    return "found", None


class _Throttle:
    """Espace les requêtes : au plus `rate` par seconde, toutes tâches confondues."""

    def __init__(self, rate: float) -> None:
        self._interval = 1 / rate
        self._next = 0.0
        self._lock = asyncio.Lock()

    async def wait(self) -> None:
        async with self._lock:
            now = time.monotonic()
            delay = self._next - now
            self._next = max(now, self._next) + self._interval
        if delay > 0:
            await asyncio.sleep(delay)


async def _deezer_call(throttle: _Throttle, coro_factory):
    """Appel Deezer espacé ; un dépassement de quota (« Quota limit
    exceeded ») est réessayé une fois après une pause."""
    for attempt in (1, 2):
        await throttle.wait()
        try:
            return await coro_factory()
        except DeezerError as exc:
            if attempt == 1 and "quota" in str(exc).lower():
                await asyncio.sleep(5)
                continue
            raise


async def deezer_candidates(deezer, track: TrackInfo, throttle: _Throttle) -> list[TrackInfo]:
    """Équivalents Deezer plausibles du titre, le meilleur d'abord (au plus
    trois). Un ISRC identique est sans ambiguïté : il est seul."""
    if track.isrc:
        found = await _deezer_call(throttle, lambda: deezer.get_track_by_isrc(track.isrc))
        if found:
            return [found]
    title = re.sub(r"\s*[(\[].*?[)\]]", "", track.title).strip() or track.title
    artist = _first_artist(track.artist)
    queries = [
        f'artist:"{artist.replace(chr(34), "")}" track:"{title.replace(chr(34), "")}"',
        f"{artist} {title}",
    ]
    for query in queries:
        items, _ = await _deezer_call(throttle, lambda q=query: deezer.search_tracks(q, limit=10))
        accepted = [c for c in items if is_same_track(track, c)]
        if accepted:
            return accepted[:3]
    return []


async def match_on_deezer(deezer, track: TrackInfo, throttle: _Throttle) -> TrackInfo | None:
    found = await deezer_candidates(deezer, track, throttle)
    return found[0] if found else None


def ambiguity(wanted: TrackInfo, candidates: list[TrackInfo]) -> str | None:
    """Raison du doute quand plusieurs enregistrements différents conviennent
    (même titre, albums et durées qui divergent : album, single, version
    radio…) sans que l'ISRC ou la durée d'origine ne tranche. None : le
    premier est le bon."""
    if len(candidates) < 2:
        return None
    best = candidates[0]
    if wanted.isrc and best.isrc and wanted.isrc.upper() == best.isrc.upper():
        return None
    if wanted.duration_seconds and best.duration_seconds and abs(wanted.duration_seconds - best.duration_seconds) <= SURE_DURATION_GAP:
        return None
    for other in candidates[1:]:
        if other.album and best.album and _key(other.album) == _key(best.album):
            continue
        if other.duration_seconds and best.duration_seconds and abs(other.duration_seconds - best.duration_seconds) > SURE_DURATION_GAP:
            return "Plusieurs versions du titre existent (durées différentes) : vérifie que c'est la bonne."
    return None


@dataclass(slots=True)
class Match:
    track: TrackInfo | None
    status: str  # « found » | « uncertain » | « missing »
    reason: str | None = None


async def match_track(deps, track: TrackInfo, throttle: _Throttle) -> Match:
    """Ce que l'import retient pour un titre de la playlist d'origine."""
    if track.source == "deezer":
        return Match(track, "found")
    found = None
    try:
        options = await deezer_candidates(deps.deezer, track, throttle)
        found = options[0] if options else None
    except DeezerError as exc:
        options = []
        logger.info("Rapprochement Deezer impossible pour « %s » : %s", track.title, exc)
    if found:
        status, reason = match_quality(track, found)
        if status == "found":
            doubt = ambiguity(track, options)
            if doubt:
                status, reason = "uncertain", doubt
        return Match(found, status, reason)
    label = SOURCE_LABELS.get(track.source, track.source)
    if not track.source_id:
        return Match(None, "missing", "Introuvable sur Deezer, et illisible depuis la source.")
    if track.source in ("youtube", "soundcloud"):
        # L'audio d'origine lui-même : c'est bien ce titre-là.
        return Match(track, "found", f"Lu depuis {label} (pas d'équivalent au catalogue).")
    # Sans équivalent Deezer, le morceau se lit quand même : l'audio est
    # cherché d'après son titre (identifiant Spotify ou Apple connu).
    return Match(track, "uncertain", f"Pas trouvé sur Deezer : l'audio sera cherché d'après le titre ({label}).")


async def match_tracks(deps, tracks: list[TrackInfo], on_progress=None) -> list[Match]:
    """Ce que l'import retient pour chaque morceau, dans l'ordre."""
    throttle = _Throttle(DEEZER_REQUESTS_PER_SECOND)
    semaphore = asyncio.Semaphore(MATCH_CONCURRENCY)
    results: list[Match | None] = [None] * len(tracks)
    done = 0

    async def one(index: int, track: TrackInfo) -> None:
        nonlocal done
        async with semaphore:
            results[index] = await match_track(deps, track, throttle)
            done += 1
            if on_progress:
                await on_progress(done)

    await asyncio.gather(*(one(i, t) for i, t in enumerate(tracks)))
    return [r for r in results if r is not None]


def origin_key(track: TrackInfo) -> str:
    """Identité d'un titre à sa source, pour le reconnaître à la
    resynchronisation."""
    if track.source_id:
        return f"{track.source}:{track.source_id}"
    return f"meta:{_key(track.title)}|{_key(_first_artist(track.artist))}"


# -- Tâche de fond --------------------------------------------------------

_running: set[asyncio.Task] = set()


def _spawn(coro) -> None:
    task = asyncio.create_task(coro)
    _running.add(task)
    task.add_done_callback(_running.discard)


async def start_import(deps, user_id: int, text: str, name: str | None = None, playlist_id: int | None = None) -> int:
    """Crée la playlist (import en cours) et lance l'import ; renvoie son id.
    `playlist_id` : le fichier complète cette playlist Spotify (son lien
    s'arrête à 100 titres), sans toucher à ce qui y est déjà."""
    link = await detect_playlist_link(text)
    link.name = (name or "").strip()[:200] or None
    if playlist_id is not None:
        target = await deps.repo.playlist_get(user_id, playlist_id)
        if target is None or target.origin != "spotify" or link.kind != "csv":
            raise PlaylistImportError("Cette playlist ne peut pas être complétée avec ce fichier.")
        if target.import_status == "importing":
            raise PlaylistImportError("Import déjà en cours.")
        # Un autre export choisi par erreur ne doit pas se mélanger à celle-ci.
        inside = {track.source_id for track in parse_exportify(link.ref)}
        known = [item.original.source_id for item in await deps.repo.import_items(playlist_id)]
        if not known or 2 * sum(k in inside for k in known) < len(known):
            raise PlaylistImportError("Ce fichier n'est pas celui de cette playlist.")
        await deps.repo.playlist_update(
            playlist_id, import_status="importing", import_total=None, import_done=0, import_error=None,
        )
        _spawn(run_import(deps, playlist_id, link, replace=True))
        return playlist_id
    # Lue d'abord, créée ensuite : un lien illisible répond par sa raison, sans playlist vide.
    reading = asyncio.create_task(_read_source(deps, link))
    done, _ = await asyncio.wait({reading}, timeout=READ_FIRST_SECONDS)
    playlist = reading.result() if done else None
    playlist_id = await deps.repo.playlist_create(
        user_id, playlist.name[:200] if playlist else "Import en cours…",
        origin=link.source, origin_url=link.url or None, import_status="importing",
    )
    _spawn(run_import(deps, playlist_id, link, playlist=playlist, reading=None if playlist else reading))
    return playlist_id


async def _read_source(deps, link: PlaylistLink) -> ExternalPlaylist:
    try:
        playlist = await fetch_playlist(deps, link)
    except PlaylistImportError:
        raise
    except Exception as exc:  # noqa: BLE001 — la raison doit arriver jusqu'à l'app
        logger.exception("Import de playlist %s échoué", link.url or link.source)
        raise PlaylistImportError(f"Import impossible : {exc}") from exc
    if not playlist.tracks:
        raise PlaylistImportError("Cette playlist est vide.")
    return playlist


# Imports ratés dont la playlist a été retirée : la raison, le temps que l'app la demande.
_given_up: dict[int, str] = {}


def given_up(playlist_id: int) -> str | None:
    return _given_up.get(playlist_id)


async def _give_up(repo, playlist_id: int, error: str, replace: bool) -> None:
    """Import raté : une playlist neuve et vide disparaît ; une autre garde ses titres et l'erreur."""
    if not replace and await repo.playlist_delete_if_empty(playlist_id):
        if len(_given_up) > 200:
            _given_up.clear()
        _given_up[playlist_id] = error
        return
    await repo.playlist_update(playlist_id, import_status="failed", import_error=error)


async def start_reimport(deps, playlist) -> None:
    """« Resynchroniser » une playlist importée : relit la source et ajoute
    les titres apparus depuis (les corrections et l'ordre sont gardés)."""
    link = await _prepare_sync(deps, playlist)
    _spawn(run_import(deps, playlist.id, link, replace=True))


async def _prepare_sync(deps, playlist) -> PlaylistLink:
    if not playlist.origin_url:
        raise PlaylistImportError("Cette playlist n'a pas été importée : rien à mettre à jour.")
    if playlist.import_status == "importing":
        raise PlaylistImportError("Import déjà en cours.")
    link = await detect_playlist_link(playlist.origin_url)
    await deps.repo.playlist_update(
        playlist.id, import_status="importing", import_total=None, import_done=0, import_error=None,
    )
    return link


_APPLE_ID_RE = re.compile(r"pl\.[A-Za-z0-9._-]{1,100}")


async def start_import_from_tracks(
    deps, user_id: int, name: str, tracks: list[TrackInfo], *,
    playlist_id: int | None = None, apple_playlist_id: str | None = None,
) -> int:
    """Playlist envoyée par l'app elle-même (lue dans la bibliothèque Musique
    de l'iPhone, liste complète) : seulement le rapprochement avec Deezer.
    `playlist_id` : resynchronisation de celle-là. `apple_playlist_id` :
    identifiant public (`pl.…`), pour reprendre sa pochette."""
    if not tracks:
        raise PlaylistImportError("Cette playlist est vide.")
    replace = playlist_id is not None
    if replace:
        target = await deps.repo.playlist_by_id(playlist_id)
        if target is None or target.user_id != user_id or target.origin != "apple" or target.origin_url:
            raise PlaylistImportError("Cette playlist ne vient pas de la bibliothèque de l'iPhone.")
        if target.import_status == "importing":
            raise PlaylistImportError("Import déjà en cours.")
        await deps.repo.playlist_update(
            playlist_id, import_status="importing", import_total=None, import_done=0, import_error=None,
        )
    else:
        playlist_id = await deps.repo.playlist_create(user_id, name[:200], origin="apple", import_status="importing")

    async def read_then_import() -> None:
        cover = None
        if apple_playlist_id and _APPLE_ID_RE.fullmatch(apple_playlist_id):
            try:
                cover = await deps.apple.playlist_cover(apple_playlist_id)
            except Exception:  # noqa: BLE001 — sans pochette, l'import continue
                logger.exception("Pochette de la playlist Apple %s illisible", apple_playlist_id)
        playlist = ExternalPlaylist(name=name, description=None, cover_url=cover, tracks=tracks)
        await run_import(deps, playlist_id, None, replace=replace, playlist=playlist)

    _spawn(read_then_import())
    return playlist_id


async def _adopt(repo, playlist_id: int, tracks: list[TrackInfo]) -> list[ImportItem]:
    """Playlist de l'iPhone sans rapport : les titres déjà là y sont notés, pour
    n'ajouter que les autres. Rien n'est vidé."""
    free = await repo.playlist_tracks(playlist_id)
    items = []
    for position, track in enumerate(tracks):
        entry = next(
            (e for e in free if track.source_id and (e.track.source, e.track.source_id) == (track.source, track.source_id)),
            None,
        ) or next((e for e in free if is_same_track(track, e.track)), None)
        if entry is None:
            continue
        free.remove(entry)
        items.append(ImportItem(
            id=None, playlist_id=playlist_id, position=position, origin_key=origin_key(track), original=track,
            status="found", reason=None, matched=entry.track, entry_id=entry.entry_id,
        ))
    await repo.import_items_add(playlist_id, items)
    return items


def _now() -> str:
    return datetime.now(timezone.utc).isoformat()


async def run_import(
    deps, playlist_id: int, link: PlaylistLink | None, *, replace: bool = False,
    playlist: ExternalPlaylist | None = None, reading: asyncio.Task | None = None,
) -> None:
    """`replace` : resynchronisation d'une playlist déjà importée — seuls
    les nouveaux titres sont rapprochés et ajoutés à la fin, son nom (peut-
    être changé dans l'app) est gardé. Une playlist importée avant le
    rapport d'import est reprise entièrement.
    `playlist` : déjà lue (envoyée par l'app), rien à aller chercher.
    `reading` : lecture commencée, trop longue pour faire attendre l'app."""
    repo = deps.repo
    origin = link.source if link else "appareil"
    try:
        if playlist is None:
            playlist = await (reading or fetch_playlist(deps, link))
        if not playlist.tracks:
            raise PlaylistImportError("Cette playlist est vide.")

        known: list[ImportItem] = await repo.import_items(playlist_id) if replace else []
        if replace and not known:
            # Importée avant le rapport titre par titre.
            if link is None:
                known = await _adopt(repo, playlist_id, playlist.tracks)
            else:
                await repo.playlist_clear_tracks(playlist_id)  # on reprend tout
        incremental = bool(known)
        seen = Counter(item.origin_key for item in known)
        source_keys = Counter()
        wanted: list[tuple[int, TrackInfo]] = []
        for position, track in enumerate(playlist.tracks):
            key = origin_key(track)
            source_keys[key] += 1
            # Un titre présent deux fois à la source l'est deux fois ici.
            if source_keys[key] > seen.get(key, 0):
                wanted.append((position, track))
        removed = sum(max(0, n - source_keys.get(key, 0)) for key, n in seen.items())

        total = len(wanted)
        details = {
            "description": (playlist.description or None) and playlist.description[:1000],
            "cover_url": playlist.cover_url,
            "import_total": total,
        }
        if not replace:
            details["name"] = playlist.name[:200]
        if link is None or link.kind == "csv":  # envoyée par l'app, ou fichier : ce qu'ils ignorent ne s'efface pas
            details = {key: value for key, value in details.items() if value is not None}
        current = await repo.playlist_by_id(playlist_id) if replace else None
        if current is not None and current.custom_cover:
            details.pop("cover_url", None)  # la personne a choisi la sienne
        await repo.playlist_update(playlist_id, **details)

        async def progress(done: int) -> None:
            if done % 10 == 0 or done == total:
                await repo.playlist_update(playlist_id, import_done=done)

        matches = await match_tracks(deps, [t for _, t in wanted], progress)
        kept = [m.track for m in matches if m.track is not None]
        entry_ids = iter(await repo.playlist_add_tracks(playlist_id, kept) or [])
        items = []
        for (position, original), found in zip(wanted, matches):
            items.append(ImportItem(
                id=None, playlist_id=playlist_id, position=position, origin_key=origin_key(original),
                original=original, status=found.status, reason=found.reason, matched=found.track,
                entry_id=next(entry_ids, None) if found.track is not None else None,
            ))
        await repo.import_items_add(playlist_id, items)

        counts = await repo.import_counts(playlist_id)
        notes = [n for n in (
            playlist.note,
            f"{removed} titre(s) retiré(s) de la playlist d'origine restent ici." if incremental and removed else None,
        ) if n]
        # Complétée par un fichier : le lien, coupé à 100 titres, n'a rien à en redire.
        if playlist.note and len(known) > len(playlist.tracks):
            notes = []
        await repo.playlist_update(
            playlist_id, import_uncertain=counts.get("uncertain", 0),
            import_added=len(kept) if incremental else 0, synced_at=_now(),
        )
        await repo.playlist_update(
            playlist_id, import_status="done", import_done=total, import_missing=counts.get("missing", 0),
            import_error=" ".join(notes) or None,
        )
        logger.info(
            "Playlist %s (%s) : « %s », %d/%d morceaux retenus, %d à vérifier",
            "resynchronisée" if incremental else "importée", origin, playlist.name, len(kept), total,
            counts.get("uncertain", 0),
        )
    except PlaylistImportError as exc:
        await _give_up(repo, playlist_id, str(exc), replace)
    except Exception as exc:  # noqa: BLE001 — l'échec doit s'afficher dans l'app, pas disparaître
        logger.exception("Import de playlist %s échoué", link.url if link else origin)
        await _give_up(repo, playlist_id, f"Import impossible : {exc}", replace)


# -- Corrections ------------------------------------------------------------

FIX_ACTIONS = ("accept", "remove", "replace")


async def fix_item(deps, playlist, item_id: int, action: str, track: TrackInfo | None = None) -> ImportItem:
    """Corrige un titre du rapport : « accept » (c'est le bon), « remove »
    (le retirer de la playlist), « replace » (mettre `track` à sa place :
    un titre choisi dans la recherche, ou lu depuis un lien collé). Un titre
    corrigé n'est plus jamais remis en cause par la resynchronisation."""
    repo = deps.repo
    item = await repo.import_item(playlist.id, item_id)
    if item is None:
        raise PlaylistImportError("Ce titre n'est pas dans le rapport d'import.")
    if action == "accept":
        if item.matched is None:
            raise PlaylistImportError("Rien à valider : ce titre n'a pas été trouvé.")
        status, reason, matched, entry_id = "found", "Validé à la main.", item.matched, item.entry_id
    elif action == "remove":
        if item.entry_id is not None:
            await repo.playlist_remove_entry(playlist.id, item.entry_id)
        status, reason, matched, entry_id = "missing", "Retiré à la main.", None, None
    elif action == "replace" and track is not None:
        entry_id = item.entry_id
        if entry_id is None or not await repo.playlist_replace_entry(playlist.id, entry_id, track):
            entry_id = (await repo.playlist_add_tracks(playlist.id, [track]))[0]
        status, reason, matched = "found", "Corrigé à la main.", track
    else:
        raise PlaylistImportError("Correction inconnue.")
    await repo.import_item_update(item.id, status=status, reason=reason, matched=matched, entry_id=entry_id, fixed=True)
    counts = await repo.import_counts(playlist.id)
    await repo.playlist_update(
        playlist.id, import_uncertain=counts.get("uncertain", 0), import_missing=counts.get("missing", 0),
    )
    return await repo.import_item(playlist.id, item.id)


async def track_from_link(url: str) -> TrackInfo:
    """Titre lu depuis un lien YouTube ou SoundCloud collé pour corriger un
    import : il se lira depuis cet audio-là."""
    from app.services.resolver import ResolutionError, source_from_url

    try:
        source_id = await source_from_url(url)
    except ResolutionError as exc:
        raise PlaylistImportError(str(exc)) from exc
    try:
        if source_id.startswith("soundcloud:"):
            return await soundcloud_client().get_track(source_id.split(":", 1)[1])
        track = await youtube.get_video_info(source_id)
    except (SoundcloudError, youtube.YoutubeError) as exc:
        raise PlaylistImportError(str(exc)) from exc
    track.title, track.artist = youtube.split_video_title(track.title, track.artist)
    return track


# -- Resynchronisation automatique ----------------------------------------

async def auto_sync_loop(deps) -> None:
    """Toutes les heures : les playlists importées depuis un lien et pas
    resynchronisées depuis un jour récupèrent leurs nouveaux titres, l'une
    après l'autre (sans bousculer les quotas des plateformes)."""
    while True:
        await asyncio.sleep(AUTO_SYNC_CHECK_SECONDS)
        try:
            before = (datetime.now(timezone.utc) - AUTO_SYNC_EVERY).isoformat()
            for playlist in await deps.repo.playlists_to_sync(before):
                try:
                    link = await _prepare_sync(deps, playlist)
                except PlaylistImportError as exc:
                    logger.info("Resynchronisation de « %s » impossible : %s", playlist.name, exc)
                    await deps.repo.playlist_update(playlist.id, synced_at=_now())
                    continue
                await run_import(deps, playlist.id, link, replace=True)
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001 — la boucle ne doit jamais mourir
            logger.exception("Resynchronisation automatique des playlists")
