"""Clips vidéo des morceaux (lecteur plein écran de l'app).

Trois étapes, chacune séparée pour pouvoir être testée sans réseau :

1. **Trouver** le clip officiel d'un morceau sur YouTube Music (`find_clip`).
   Le résolveur audio fuit les clips (intros, dialogues, bruitages) ; ici on
   fait l'inverse : on ne garde que le clip officiel de CET enregistrement, et
   jamais un live, un remix, une reprise ou une vidéo de paroles. « Aucun
   clip » est une réponse normale : mieux vaut ne rien proposer qu'un autre
   morceau.
2. **Extraire** l'adresse d'un flux vidéo seul (`resolve_stream`), en MP4 H.264
   — lu partout, sans bibliothèque. Le serveur le relaie à l'app (les adresses
   de YouTube sont liées à l'IP qui les a demandées).
3. **Caler** le clip sur le morceau (`estimate_offset`). L'app joue le fichier
   audio de la personne (FLAC compris) et affiche le clip en muet, asservi à
   son horloge : il faut donc savoir où, dans le clip, commence le morceau
   (intro parlée, scène d'ouverture…). On compare les empreintes chromaprint
   de trois passages du morceau à celles de la piste son du clip ; si les trois
   sont retrouvés au même décalage, il est fiable, sinon (clip remonté, autre
   mixage) on ne prétend pas le connaître (`None`) et l'app laisse la
   personne régler à la main.
"""

from __future__ import annotations

import asyncio
import logging
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from statistics import median

import httpx
import yt_dlp

from app.logging_config import ytdlp_logger
from app.providers.base import TrackInfo
from app.services import audio_match, live_stream
from app.services.resolver import (
    ACCEPT_TITLE_SIMILARITY,
    MUSIC_VIDEO_TYPE,
    SEARCH_LIMIT,
    Candidate,
    _CLIP_RE,
    _candidate_from_ytmusic,
    _is_by_artist,
    _plain,
    _query_variants,
    _word_re,
    _ytmusic,
    artist_matches,
    derivative_labels,
    title_similarity,
)
from app.services.ytdlp_runtime import with_js_runtimes

logger = logging.getLogger(__name__)

# Sources dont on cherche un clip : celles d'un catalogue (les fichiers de la
# personne, les exclus et la musique locale n'ont pas de clip à retrouver).
CATALOG_SOURCES = frozenset({"deezer", "apple", "spotify", "youtube", "soundcloud"})

# Hauteurs proposées ; 720 par défaut (net en plein écran sur un portable). Le
# serveur relaie toute la vidéo : compter 10 à 20 Mo par minute en 720p, la
# moitié en 480p (téléphone), le double ou plus en 1080p.
HEIGHTS = (360, 480, 720, 1080)
DEFAULT_HEIGHT = 720

# Vidéo de paroles, audio seul : une image fixe, pas un clip (Sona a déjà les
# paroles synchronisées). Un « visualizer » est une boucle animée : gardé, mais
# seulement faute de clip.
_STATIC_RE = _word_re(r"lyrics?|lyric\s+video|paroles?|letra|official\s+audio|audio\s+officiel|full\s+audio|topic")
_VISUALIZER_RE = _word_re(r"visuali[sz]er|visualiseur")
# Un clip est plus long que le morceau (intro, scène finale) mais rarement de
# plus d'une ou deux minutes ; bien plus court, c'est un extrait ou un teaser.
MAX_LONGER = 150
MAX_RATIO_LONGER = 0.6
# Le clip officiel d'un titre d'album est souvent monté sur la version single, plus courte
# (Michael Jackson, 4 min contre 6) : on accepte jusqu'à la moitié du morceau. Il s'arrête alors
# avant la fin et l'app remet la pochette. Seules des vidéos officielles arrivent jusqu'ici.
MIN_RATIO_SHORTER = 0.5
# Un « clip » qui dépasse cette durée est un court-métrage ou un live entier.
MAX_DURATION = 20 * 60
ACCEPT_SCORE = 0.5

KIND_CLIP = "clip"
KIND_VISUALIZER = "visualizer"


@dataclass(frozen=True, slots=True)
class ClipRef:
    video_id: str
    title: str
    channel: str
    duration_seconds: int | None
    kind: str


def clip_kind(candidate: Candidate) -> str | None:
    """`clip`, `visualizer`, ou None (pas une vidéo qu'on veut montrer)."""
    plain = _plain(candidate.title)
    if _STATIC_RE.search(plain):
        return None
    if _VISUALIZER_RE.search(plain):
        return KIND_VISUALIZER
    if candidate.video_type == MUSIC_VIDEO_TYPE or _CLIP_RE.search(plain):
        return KIND_CLIP
    return None


def clip_rejection(track: TrackInfo, candidate: Candidate) -> str | None:
    """Pourquoi ce résultat n'est pas le clip du morceau, ou None s'il peut l'être."""
    derived = derivative_labels(track, candidate)
    if derived:
        return "version dérivée (" + ", ".join(sorted(derived)) + ")"
    if clip_kind(candidate) is None:
        return "pas un clip"
    if not artist_matches(track, candidate):
        return "autre artiste"
    if candidate.video_type != MUSIC_VIDEO_TYPE and not _is_by_artist(track, candidate):
        # Ni « clip officiel » pour YouTube Music, ni publié par l'artiste : une copie de fan.
        return "chaîne non officielle"
    if title_similarity(track, candidate) < ACCEPT_TITLE_SIMILARITY:
        return "titre différent"
    if candidate.duration_seconds:
        if candidate.duration_seconds > MAX_DURATION:
            return "trop long"
        if track.duration_seconds:
            extra = candidate.duration_seconds - track.duration_seconds
            if candidate.duration_seconds < track.duration_seconds * MIN_RATIO_SHORTER:
                return "bien plus court que le morceau"
            if extra > max(MAX_LONGER, track.duration_seconds * MAX_RATIO_LONGER):
                return "bien plus long que le morceau"
    return None


def score_clip(track: TrackInfo, candidate: Candidate) -> float:
    kind = clip_kind(candidate)
    score = title_similarity(track, candidate) * 0.5
    if _is_by_artist(track, candidate):
        score += 0.2
    elif artist_matches(track, candidate):
        score += 0.1
    if candidate.video_type == MUSIC_VIDEO_TYPE:
        score += 0.25  # le type « clip officiel » de YouTube Music
    elif kind == KIND_CLIP:
        score += 0.05
    if kind == KIND_VISUALIZER:
        score -= 0.3
    if track.duration_seconds and candidate.duration_seconds:
        # Un clip dure souvent quelques secondes de plus que le morceau ; au-delà
        # de 20 s d'écart, l'intro risque d'être longue : on départage seulement.
        gap = abs(candidate.duration_seconds - track.duration_seconds)
        score -= min(0.15, max(0, gap - 20) / 400)
    return score


def rank_clips(track: TrackInfo, candidates: list[Candidate], excluded: frozenset[str] | set[str] = frozenset()) -> list[Candidate]:
    """Clips acceptables, du plus probable au moins probable (un visualizer
    ne passe jamais devant un vrai clip)."""
    eligible = [
        c for c in candidates
        if c.video_id not in excluded and clip_rejection(track, c) is None and score_clip(track, c) >= ACCEPT_SCORE
    ]
    return sorted(eligible, key=lambda c: score_clip(track, c), reverse=True)


class SearchFailed(Exception):
    """La recherche n'a pas pu se faire (réseau, YouTube Music) : ce n'est pas « il n'y a pas de clip »."""


def _search_videos_sync(queries: list[str]) -> list[Candidate]:
    yt = _ytmusic()
    found: dict[str, Candidate] = {}
    failures: list[Exception] = []
    for query in queries:
        try:
            results = yt.search(query, filter="videos", limit=SEARCH_LIMIT)
        except Exception as exc:
            logger.warning("YouTube Music (clips) a échoué sur %r : %s", query, exc)
            failures.append(exc)
            continue
        for item in results or []:
            candidate = _candidate_from_ytmusic(item)
            if candidate and candidate.video_id not in found:
                found[candidate.video_id] = candidate
    if failures and len(failures) == len(queries):
        raise SearchFailed(f"{type(failures[-1]).__name__}: {failures[-1]}"[:200])
    return list(found.values())


def _queries(track: TrackInfo) -> list[str]:
    variants = _query_variants(track)
    queries = [f"{track.artist} {track.title} clip officiel", *variants[:2]]
    ordered: list[str] = []
    for query in queries:
        cleaned = " ".join(query.split())
        if cleaned and cleaned.lower() not in (q.lower() for q in ordered):
            ordered.append(cleaned)
    return ordered


def explain_rejections(track: TrackInfo, candidates: list[Candidate], excluded: frozenset[str] | set[str] = frozenset(), limit: int = 4) -> list[str]:
    """Pourquoi les premiers résultats ne sont pas retenus (pour comprendre une absence de clip)."""
    notes: list[str] = []
    for c in candidates:
        if len(notes) >= limit:
            break
        if c.video_id in excluded:
            why = "écarté (mauvais clip signalé)"
        else:
            why = clip_rejection(track, c) or (f"score trop bas ({score_clip(track, c):.2f})" if score_clip(track, c) < ACCEPT_SCORE else None)
        if why:
            notes.append(f"{c.title[:60]} — {c.artist[:30]} : {why}")
    return notes


async def find_clip(
    track: TrackInfo, excluded: frozenset[str] | set[str] = frozenset(), notes: list[str] | None = None
) -> ClipRef | None:
    """Le meilleur clip du morceau, ou None. Les requêtes s'arrêtent dès qu'un
    clip officiel de l'artiste a été trouvé (chacune coûte une à deux secondes).
    `SearchFailed` quand aucune recherche n'a pu aboutir : ce n'est pas une
    absence de clip. `notes` reçoit de quoi expliquer un None."""
    candidates: list[Candidate] = []
    queries = _queries(track)
    failed = 0
    last_failure = ""
    for query in queries:
        known = {c.video_id for c in candidates}
        try:
            found = await asyncio.to_thread(_search_videos_sync, [query])
        except SearchFailed as exc:
            failed += 1
            last_failure = str(exc)
            continue
        candidates += [c for c in found if c.video_id not in known]
        ranked = rank_clips(track, candidates, excluded)
        if ranked and ranked[0].video_type == MUSIC_VIDEO_TYPE and _is_by_artist(track, ranked[0]):
            break
    ranked = rank_clips(track, candidates, excluded)
    if not ranked:
        if failed == len(queries) and not candidates:
            raise SearchFailed(last_failure)
        logger.info("Aucun clip pour %s — %s (%d résultats vus)", track.artist, track.title, len(candidates))
        if notes is not None:
            notes.append(f"{len(candidates)} résultats vus")
            notes.extend(explain_rejections(track, candidates, excluded))
        return None
    best = ranked[0]
    logger.info("Clip retenu pour %s — %s : %s (%s)", track.artist, track.title, best.video_id, best.title)
    return ClipRef(
        video_id=best.video_id,
        title=best.title,
        channel=best.artist,
        duration_seconds=best.duration_seconds,
        kind=clip_kind(best) or KIND_CLIP,
    )


# -- Flux vidéo -----------------------------------------------------------------


def _format_selector(height: int) -> str:
    # H.264 en MP4 d'abord (lu par tous les navigateurs et par AVPlayer), puis
    # n'importe quel MP4, puis un MP4 avec son (itag 18 : la piste son est ignorée).
    return (
        f"bv*[ext=mp4][vcodec^=avc1][height<={height}]/bv*[ext=mp4][height<={height}]/b[ext=mp4][height<={height}]"
    )


def _extract_info_sync(video_id: str, selector: str, cookies_file: Path | None) -> dict | None:
    """Une extraction yt-dlp avec la même cascade de clients que la lecture
    audio : quand l'un est cassé, un autre passe généralement."""
    last_error: Exception | None = None
    for clients in live_stream._CLIENT_ATTEMPTS:
        opts: dict = {
            "quiet": True,
            "logger": ytdlp_logger,
            "skip_download": True,
            "noplaylist": True,
            "format": selector,
            "socket_timeout": 15,
        }
        if cookies_file is not None:
            opts["cookiefile"] = str(cookies_file)
        if clients:
            opts["extractor_args"] = {"youtube": {"player_client": clients}}
        try:
            with yt_dlp.YoutubeDL(with_js_runtimes(opts)) as ydl:
                info = ydl.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=False)
        except Exception as exc:
            last_error = exc
            continue
        if info and info.get("url"):
            return info
    if last_error is not None:
        logger.info("Pas de flux pour la vidéo %s : %s", video_id, last_error)
    return None


def _headers(info: dict) -> dict[str, str]:
    return {k: v for k, v in (info.get("http_headers") or {}).items() if k.lower() != "accept-encoding"}


async def resolve_stream(video_id: str, cookies_file: Path | None, height: int = DEFAULT_HEIGHT) -> live_stream.LiveSource | None:
    """Adresse d'un flux vidéo seul (MP4), prête à être relayée, ou None."""
    async with live_stream._extract_slots:
        info = await asyncio.to_thread(_extract_info_sync, video_id, _format_selector(height), cookies_file)
    if info is None or info.get("ext") != "mp4":
        return None
    return live_stream.LiveSource(url=info["url"], headers=_headers(info), content_type="video/mp4", video_id=video_id)


# -- Calage sur le morceau ------------------------------------------------------

# Durée d'une valeur d'empreinte chromaprint (1365 échantillons à 11025 Hz).
ITEM_SECONDS = 1365 / 11025
# Passages du morceau comparés (part de sa durée) et leur longueur (valeurs, ~15 s).
WINDOW_STARTS = (0.2, 0.45, 0.7)
WINDOW_ITEMS = 120
MIN_WINDOW_ITEMS = 48
# Écart d'empreinte au-delà duquel le passage n'est pas dans le clip.
WINDOW_MAX_ERROR = 0.2
# Les passages donnent « le même » décalage à cette précision près.
AGREEMENT = 0.45
# Taille maximale de la piste son téléchargée pour le calage.
MAX_AUDIO_BYTES = 40 * 1024 * 1024


class SyncFailed(Exception):
    """Le calage n'a pas pu être tenté (YouTube injoignable, piste son illisible…) : à retenter plus tard,
    contrairement à `None`, qui veut dire que le clip ne concorde pas avec le morceau."""


@dataclass(frozen=True, slots=True)
class Offset:
    seconds: float  # à l'instant t du morceau correspond t + seconds dans le clip
    error: float


def estimate_offset(track_fp: list[int], clip_fp: list[int]) -> Offset | None:
    """Décalage du clip par rapport au morceau, d'après leurs empreintes, ou
    None s'il n'est pas fiable (clip remonté, autre mixage, morceau absent)."""
    size = min(WINDOW_ITEMS, len(track_fp) // 4, len(clip_fp))
    if size < MIN_WINDOW_ITEMS:
        return None
    found: list[tuple[float, float]] = []  # (décalage, écart)
    for start in WINDOW_STARTS:
        at = min(int(len(track_fp) * start), len(track_fp) - size)
        error, where = audio_match.best_alignment(track_fp[at : at + size], clip_fp)
        if error > WINDOW_MAX_ERROR:
            # Un passage du morceau absent du clip : il a été remonté, un seul
            # décalage ne vaudrait que pour une partie du morceau.
            return None
        found.append(((where - at) * ITEM_SECONDS, error))
    seconds = median(offset for offset, _ in found)
    if any(abs(offset - seconds) > AGREEMENT for offset, _ in found):
        return None
    return Offset(seconds=round(seconds, 2), error=round(sum(e for _, e in found) / len(found), 3))


async def _download_audio(url: str, headers: dict[str, str], target: Path) -> bool:
    try:
        async with httpx.AsyncClient(timeout=httpx.Timeout(20.0, read=60.0), follow_redirects=True) as client:
            async with client.stream("GET", url, headers={**headers, "Accept-Encoding": "identity"}) as response:
                if response.status_code != 200:
                    return False
                size = 0
                with target.open("wb") as out:
                    async for chunk in response.aiter_bytes():
                        size += len(chunk)
                        if size > MAX_AUDIO_BYTES:
                            return False
                        out.write(chunk)
    except httpx.HTTPError as exc:
        logger.info("Piste son du clip illisible : %s", exc)
        return False
    return size > 0


async def sync_clip(video_id: str, track_audio: Path, ffmpeg_path: str, cookies_file: Path | None) -> Offset | None:
    """Calcule le décalage du clip `video_id` par rapport au fichier audio du
    morceau. None : les passages ne concordent pas, ou ffmpeg n'a pas chromaprint
    (rien à retenter). Lève `SyncFailed` quand le calage n'a pas pu avoir lieu."""
    if not await asyncio.to_thread(audio_match.chromaprint_available, ffmpeg_path):
        return None
    async with live_stream._extract_slots:
        info = await asyncio.to_thread(_extract_info_sync, video_id, "bestaudio[ext=m4a]/bestaudio", cookies_file)
    if info is None:
        raise SyncFailed("piste son du clip introuvable")
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="sona-clip-") as tmp:
        clip_audio = Path(tmp) / "clip.m4a"
        if not await _download_audio(info["url"], _headers(info), clip_audio):
            raise SyncFailed("piste son du clip non téléchargée")
        try:
            track_fp, clip_fp = await asyncio.gather(
                asyncio.to_thread(audio_match.fingerprint, ffmpeg_path, track_audio),
                asyncio.to_thread(audio_match.fingerprint, ffmpeg_path, clip_audio),
            )
        except Exception as exc:
            raise SyncFailed(f"empreinte impossible : {exc}") from exc
    offset = await asyncio.to_thread(estimate_offset, track_fp, clip_fp)
    logger.info(
        "Calage du clip %s : %s en %.1f s",
        video_id, f"{offset.seconds:+.2f} s (écart {offset.error})" if offset else "impossible", time.monotonic() - started,
    )
    return offset
