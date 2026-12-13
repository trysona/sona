"""Clips vidéo des morceaux (lecteur plein écran de l'app).

Le clip se lit avec SON propre son : quand on choisit le clip, c'est lui qui
joue (image et son), pas le fichier du morceau. Pas de calage à faire.

Deux étapes, chacune séparée pour pouvoir être testée sans réseau :

1. **Trouver** le clip officiel d'un morceau sur YouTube Music (`find_clip`).
   Le résolveur audio fuit les clips (intros, dialogues, bruitages) ; ici on
   fait l'inverse : on ne garde que le clip officiel de CET enregistrement, et
   jamais un live, un remix, une reprise ou une vidéo de paroles. « Aucun
   clip » est une réponse normale : mieux vaut ne rien proposer qu'un autre
   morceau.
2. **Extraire** les adresses de la meilleure image (MP4 H.264 jusqu'à 1080p, lu
   partout) et de la meilleure piste son (`resolve_clip`, une seule extraction).
   YouTube les sert séparément ; le serveur les relaie à l'app, qui les joue
   ensemble (les adresses de YouTube sont liées à l'IP qui les a demandées).
"""

from __future__ import annotations

import asyncio
import logging
import re
from dataclasses import dataclass, replace
from pathlib import Path
from urllib.parse import parse_qs, urlparse

import httpx
import yt_dlp

from app.logging_config import ytdlp_logger
from app.providers.base import TrackInfo
from app.services import live_stream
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

_VIDEO_ID = re.compile(r"^[\w-]{11}$")
_YOUTUBE_HOSTS = ("youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtube-nocookie.com", "www.youtube-nocookie.com")


def video_id_from_url(text: str) -> str | None:
    """L'identifiant d'une vidéo YouTube à partir d'un lien (watch, youtu.be, shorts, embed, live, music.youtube.com) ou d'un
    identifiant seul. None si ce n'est pas une vidéo YouTube (une playlist ou une chaîne n'est pas un clip)."""
    text = (text or "").strip()
    if _VIDEO_ID.match(text):
        return text
    try:
        url = urlparse(text if "://" in text else f"https://{text}")
    except ValueError:
        return None
    host = (url.hostname or "").lower()
    found = None
    if host in ("youtu.be", "www.youtu.be"):
        found = url.path.strip("/").split("/")[0]
    elif host in _YOUTUBE_HOSTS:
        parts = [p for p in url.path.split("/") if p]
        if url.path.rstrip("/") == "/watch":
            found = (parse_qs(url.query).get("v") or [""])[0]
        elif len(parts) >= 2 and parts[0] in ("shorts", "embed", "live", "v"):
            found = parts[1]
    return found if found and _VIDEO_ID.match(found) else None


def _describe_sync(video_id: str, cookies_file: Path | None) -> dict | None:
    """Les informations de la vidéo, avec les mêmes cookies et la même cascade de clients que la lecture du clip (sans eux,
    YouTube refuse souvent depuis un serveur)."""
    for clients in live_stream._CLIENT_ATTEMPTS:
        opts: dict = {
            "quiet": True, "logger": ytdlp_logger, "skip_download": True, "noplaylist": True,
            "ignore_no_formats_error": True, "socket_timeout": 15,
        }
        if cookies_file is not None:
            opts["cookiefile"] = str(cookies_file)
        if clients:
            opts["extractor_args"] = {"youtube": {"player_client": clients}}
        try:
            with yt_dlp.YoutubeDL(with_js_runtimes(opts)) as ydl:
                info = ydl.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=False)
        except Exception:
            continue
        if info and info.get("title"):
            return info
    return None


async def describe_video(video_id: str, cookies_file: Path | None = None) -> ClipRef:
    """Titre, chaîne et durée d'une vidéo choisie à la main. Ne refuse jamais : si YouTube ne répond pas à la description, le
    lien est gardé tel quel (titre générique) et c'est la lecture du clip qui dira s'il ne passe pas."""
    async with live_stream._extract_slots:
        info = await asyncio.to_thread(_describe_sync, video_id, cookies_file)
    if info is None:
        logger.info("Description de la vidéo %s impossible : gardée avec un titre générique", video_id)
        return ClipRef(video_id=video_id, title="Clip choisi à la main", channel="", duration_seconds=None, kind=KIND_CLIP)
    duration = int(info["duration"]) if info.get("duration") else None
    return ClipRef(
        video_id=video_id, title=info["title"], channel=info.get("channel") or info.get("uploader") or "",
        duration_seconds=duration, kind=KIND_CLIP,
    )


# Sources dont on cherche un clip : celles d'un catalogue (les fichiers de la
# personne, les exclus et la musique locale n'ont pas de clip, voulu).
CATALOG_SOURCES = frozenset({"deezer", "apple", "spotify", "youtube", "soundcloud"})
# Même plafond en direct et sur disque. Au-delà du H.264, on privilégie le VP9 à hauteur égale.
HEIGHTS = (360, 480, 720, 1080, 1440, 2160)
DEFAULT_HEIGHT = 1080
_FORMAT_SORT = ["height", "vcodec:vp9"]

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
    # Deezer ne met qu'un artiste principal (parfois une chaîne : « DVM »), alors que le clip est au nom des invités :
    # les résultats sont jugés avec tous les artistes crédités.
    credited = [a["name"] for a in track.artists or [] if a.get("name")]
    if credited:
        track = replace(track, artist=", ".join(dict.fromkeys([track.artist, *credited])))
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


def _clip_selector(height: int) -> str:
    """Image ET son du clip en une seule extraction : H.264 en MP4 d'abord (lu par tous les navigateurs et par
    AVPlayer), puis n'importe quel MP4, puis n'importe quelle image ; la meilleure piste son en AAC (M4A, lue
    partout), sinon la meilleure disponible. En dernier recours, un MP4 avec son (itag 18) : l'image servira,
    la piste son sera absente."""
    # `protocol^=https` : le relais transmet un fichier ; un flux découpé (HLS) n'en est pas un, l'image ne s'affichait pas.
    return f"(({_video_selector(height)})+({_AUDIO_SELECTOR})/b[ext=mp4][height<={height}])[protocol^=https]"


def _video_selector(height: int) -> str:
    if height <= 1080:
        return f"bv*[ext=mp4][vcodec^=avc1][height<={height}]/bv*[ext=mp4][height<={height}]/bv*[height<={height}]"
    # Un sélecteur par codec faisait passer du VP9 720p devant de l'AV1 2160p et ignorait le libellé « vp9 ».
    # Classer toutes les pistes par hauteur avant le codec, y compris si la meilleure est en dessous de 1080p.
    return f"bv*[height<={height}]"


# Meilleure piste son en AAC (M4A : lue partout), sinon la meilleure disponible.
_AUDIO_SELECTOR = "ba[ext=m4a]/ba[acodec^=mp4a]/ba"


# La cascade de la lecture audio, plus `tv_downgraded`, qui garde souvent le 1080p quand les autres tombent au 360p.
_CLIP_CLIENTS = (None, ["tv_downgraded"], *live_stream._CLIENT_ATTEMPTS[1:])
HD = 700   # en dessous (hauteur, ou équivalent 16:9 d'un clip large), on essaie le client suivant


def _picture_size(info: dict) -> int:
    """La taille de l'image retenue, en lignes d'une image 16:9 (un clip large est plus bas que sa vraie définition)."""
    return max((max(f.get("height") or 0, (f.get("width") or 0) * 9 // 16)
                for f in info.get("requested_formats") or [info] if f.get("vcodec") != "none"), default=0)


def _extract_info_sync(video_id: str, selector: str, cookies_file: Path | None, height: int = DEFAULT_HEIGHT) -> dict | None:
    """Une extraction yt-dlp, client après client : quand l'un est cassé, un autre passe généralement. Certains
    n'offrent que du 360p : on ne s'en contente que si aucun ne fait mieux."""
    last_error: Exception | None = None
    best: dict | None = None
    for clients in _CLIP_CLIENTS:
        opts: dict = {
            "quiet": True,
            "logger": ytdlp_logger,
            "skip_download": True,
            "noplaylist": True,
            "format": selector,
            "format_sort": _FORMAT_SORT,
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
        # Image + son demandés ensemble : le résultat est « fusionné » et ses adresses sont dans `requested_formats`.
        if info and (info.get("url") or info.get("requested_formats")):
            if _picture_size(info) >= min(height, HD):
                return info
            if best is None or _picture_size(info) > _picture_size(best):
                best = info
    if best is None and last_error is not None:
        logger.info("Pas de flux pour la vidéo %s : %s", video_id, last_error)
    return best


def _headers(info: dict) -> dict[str, str]:
    return {k: v for k, v in (info.get("http_headers") or {}).items() if k.lower() != "accept-encoding"}


def _source_of(fmt: dict, fallback_headers: dict[str, str], video_id: str, kind: str) -> live_stream.LiveSource:
    ext = fmt.get("ext") or ("mp4" if kind == "video" else "m4a")
    mime = f"video/{ext}" if kind == "video" else ("audio/mp4" if ext == "m4a" else f"audio/{ext}")
    return live_stream.LiveSource(url=fmt["url"], headers=_headers(fmt) or fallback_headers, content_type=mime, video_id=video_id)


async def resolve_clip(
    video_id: str, cookies_file: Path | None, height: int = DEFAULT_HEIGHT
) -> tuple[live_stream.LiveSource | None, live_stream.LiveSource | None]:
    """Adresses de l'image et du son du clip, prêtes à être relayées : `(image, son)`, chacune None si elle
    manque. Une seule extraction pour les deux (chacune lance un moteur JavaScript, et le lecteur les demande
    ensemble)."""
    async with live_stream._extract_slots:
        info = await asyncio.to_thread(_extract_info_sync, video_id, _clip_selector(height), cookies_file, height)
    if info is None:
        return None, None
    inherited = _headers(info)
    video = audio = None
    for fmt in info.get("requested_formats") or [info]:
        if not fmt.get("url"):
            continue
        has_video = fmt.get("vcodec") not in (None, "none")
        has_audio = fmt.get("acodec") not in (None, "none")
        if has_video and video is None:
            video = _source_of(fmt, inherited, video_id, "video")  # (muxé : l'image sert, son son est ignoré)
        elif has_audio and not has_video and audio is None:
            audio = _source_of(fmt, inherited, video_id, "audio")
    return video, audio


# -- Repli : le clip téléchargé -------------------------------------------------
#
# Relayer l'adresse que donne YouTube échoue souvent depuis un serveur (adresse refusée, liée à autre chose que
# `yt-dlp` sait gérer). Le téléchargement par `yt-dlp` lui-même, lui, passe, comme pour l'audio des titres : quand
# le relais direct ne marche pas, l'image et le son sont téléchargés une fois, puis servis depuis le disque.

_ATTEMPTS: tuple[tuple[list[str] | None, bool], ...] = (
    (None, False), (["tv"], False), (["tv_downgraded"], False), (["web_safari", "mweb"], False), (None, True),
)  # (clients, sans cookies)
# Peu de téléchargements à la fois : chacun lance un moteur JavaScript. Deux images, pour que celle d'un titre qu'on
# vient de passer ne bloque pas celle qu'on regarde. Le son (quelques Mo) a sa propre file :
# derrière une image de centaines de Mo, le mélange du son de Sona (et le calage des paroles) attendait des minutes.
_download_slots = asyncio.Semaphore(2)
_audio_slots = asyncio.Semaphore(1)
_PARTIAL_SUFFIXES = (".part", ".ytdl", ".temp")


def file_stem(video_id: str, kind: str, height: int) -> str:
    # `q` et non `v` : les images gardées avant la préférence HD peuvent être en 360p, elles sont retéléchargées.
    return f"{video_id}.a" if kind == "audio" else f"{video_id}.q{height}"


def cached_file(directory: Path, stem: str) -> Path | None:
    """Le fichier déjà téléchargé pour ce clip (image ou son), s'il est complet."""
    if not directory.is_dir():
        return None
    for path in directory.glob(f"{glob_escape(stem)}.*"):
        if path.is_file() and not path.name.endswith(_PARTIAL_SUFFIXES) and path.stat().st_size > 0:
            return path
    return None


def glob_escape(text: str) -> str:
    return "".join(f"[{c}]" if c in "*?[" else c for c in text)


def _download_sync(
    video_id: str, selector: str, directory: Path, stem: str, cookies_file: Path | None, hd_first: bool = False
) -> Path | None:
    directory.mkdir(parents=True, exist_ok=True)
    last_error: Exception | None = None
    # `hd_first` : un premier tour n'accepte que la HD ; un clip qui n'en a pas est pris tel quel au second.
    selectors = [f"({selector})[height>={HD}]/({selector})[width>=1280]", selector] if hd_first else [selector]
    for wanted, (clients, no_cookies) in ((s, a) for s in selectors for a in _ATTEMPTS):
        opts: dict = {
            "quiet": True,
            "logger": ytdlp_logger,
            "noprogress": True,
            "noplaylist": True,
            "format": wanted,
            "format_sort": _FORMAT_SORT,
            "outtmpl": str(directory / f"{stem}.%(ext)s"),
            "socket_timeout": 20,
            "retries": 3,
            "overwrites": True,
        }
        if cookies_file is not None and not no_cookies:
            opts["cookiefile"] = str(cookies_file)
        if clients:
            opts["extractor_args"] = {"youtube": {"player_client": clients}}
        try:
            with yt_dlp.YoutubeDL(with_js_runtimes(opts)) as ydl:
                ydl.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=True)
        except Exception as exc:
            last_error = exc
            logger.warning("Téléchargement du clip %s (%s) : tentative %s échouée : %s", video_id, stem, clients or "par défaut", exc)
            continue
        found = cached_file(directory, stem)
        if found is not None:
            return found
    logger.info("Clip %s (%s) non téléchargé : %s", video_id, stem, last_error)
    return None


async def download_clip_file(
    video_id: str, kind: str, height: int, directory: Path, cookies_file: Path | None
) -> Path | None:
    """Télécharge l'image (`kind` « video », sans son) ou le son (« audio », la meilleure piste) du clip."""
    selector = _AUDIO_SELECTOR if kind == "audio" else _video_selector(height)
    async with (_audio_slots if kind == "audio" else _download_slots):
        found = cached_file(directory, file_stem(video_id, kind, height))  # un autre appel vient de le finir
        if found is not None:
            return found
        return await asyncio.to_thread(_download_sync, video_id, selector, directory, file_stem(video_id, kind, height),
                                       cookies_file, kind == "video" and height >= 720)
