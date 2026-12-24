"""Clips vidéo : le clip officiel d'un morceau, relayé à l'app (voir services/clips.py).

Quand on choisit le clip, l'app joue SON image et SON son : `GET /tracks/{source}/{id}/clip`
dit s'il existe, `GET /stream/{source}/{id}/clip.mp4` en relaie l'image et
`GET /stream/{source}/{id}/clip-audio` le son (requêtes `Range` comprises,
jeton dans l'adresse comme pour l'audio). Quand YouTube refuse le relais direct, le
clip est téléchargé une fois (`clips_cache_dir`) puis servi depuis le disque."""

from __future__ import annotations

import asyncio
import hashlib
import json
import logging
import time
from collections import Counter, defaultdict
from dataclasses import asdict, replace
from datetime import datetime, timedelta, timezone
from pathlib import Path

from fastapi import APIRouter, Depends, HTTPException, Query, Request, status
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field

from app.api import limits
from app.api.auth import require_owner, require_token
from app.api.routers import stream
from app.api.schemas import Track
from app.api.state import ApiDeps
from app.db.repository import QUALITY_CHOICES
from app.providers.base import TrackInfo
from app.services import audio_match, clip_mix, clips, live_stream, lookup, releases
from app.services import stats as stats_service

logger = logging.getLogger(__name__)
router = APIRouter(tags=["clips"])

# « Pas de clip » est mémorisé pour ne pas relancer la recherche à chaque
# ouverture du lecteur ; un clip peut sortir, on réessaie au bout de ce délai.
MISS_TTL = 6 * 3600
_misses: dict[tuple[str, str], float] = {}
# Pourquoi il n'y a pas (encore) de clip : montré au propriétaire (menu ⋯), pour comprendre sans lire les journaux.
_why: dict[tuple[str, str], dict] = {}
# Recherche impossible (réseau, YouTube) : on ne l'enregistre pas comme « pas de clip » pour des heures.
SEARCH_RETRY = 60
_locks: defaultdict[tuple[str, str], asyncio.Lock] = defaultdict(asyncio.Lock)
_streams = live_stream.LiveCache()


def reset() -> None:
    _misses.clear()
    _why.clear()
    _locks.clear()
    _streams.clear()
    _direct_broken.clear()
    _downloads.clear()
    for task in _warming.values():
        task.cancel()
    _warming.clear()
    _mixes.clear()
    for task in _mix_tasks.values():
        task.cancel()
    _mix_tasks.clear()
    for task in _hunts.values():
        task.cancel()
    _hunts.clear()
    _fresh.clear()


def _quality(q: str, deps: ApiDeps) -> str:
    """La qualité d'écoute demandée par l'appli (celle du mode Sona) ; une valeur inconnue vaut « meilleure »."""
    # Seul l'administrateur peut écouter les fichiers locaux. Son mélange doit rester séparé, même sur disque.
    if q == "lossless" and deps.is_admin and deps.settings.local_music_dir is not None:
        return "local"
    return q if q in QUALITY_CHOICES else "best"


# Clips montés autrement que le morceau (couplet et refrain dans un autre ordre, version single) : réglés à la main quand
# la recherche automatique ne les repère pas. Le son de Sona n'y est jamais mélangé et les paroles suivent le montage du clip.
OTHER_EDIT_VIDEOS = frozenset({
    "bxi67akqWN0",   # 113 · Tonton du bled : le clip commence par le refrain
})
# En dessous de cette part du clip couverte par le son de Sona, le clip n'est pas ce morceau-là mais un autre montage.
MIN_COVERED_SHARE = 0.6


def _is_other_edit(row: dict, mix: dict | None) -> bool:
    """Le clip est un autre montage du morceau : le morceau ne s'y retrouve pas, ou seulement par petits bouts."""
    if row["video_id"] in OTHER_EDIT_VIDEOS:
        return True
    if mix is None or mix["video_id"] != row["video_id"]:
        return False
    if mix["state"] == "none":
        return "retry" not in mix   # une panne passagère (YouTube refuse…) ne dit rien du montage
    duration = row.get("duration_seconds") or 0
    covered = sum(b - a for a, b in mix.get("runs", []))
    return mix["state"] == "ready" and duration > 0 and covered < MIN_COVERED_SHARE * duration


def _info(source: str, source_id: str, row: dict | None, quality: str = "best") -> dict:
    if row is None:
        return {"available": False, **_why.get((source, source_id), {})}
    base = f"/stream/{source}/{source_id}"
    info = {
        "available": True,
        "video_id": row["video_id"],
        "title": row["title"],
        "channel": row["channel"],
        "kind": row["kind"],
        "duration_seconds": row["duration_seconds"],
        "video_path": f"{base}/clip.mp4",
        "audio_path": f"{base}/clip-audio",
    }
    mix = _known_mix((source, source_id, quality))
    if _is_other_edit(row, mix):
        # Le son du clip joue tel quel ; les paroles se cherchent pour la durée du clip (`own_version`), pas pour celle du morceau.
        info["mix"] = "none"
        info["mix_why"] = "le clip est monté autrement que le morceau (autre ordre des couplets et refrains)"
        info["own_version"] = True
        return info
    if mix is not None and mix["video_id"] == row["video_id"]:
        # « pending » : le son de Sona est en préparation (l'app redemande) ; « ready » : `audio_path` devient le son mélangé
        # (même durée et mêmes instants que le son de YouTube) et `shift` dit où est le morceau dans le clip.
        info["mix"] = mix["state"]
        if mix.get("why"):
            info["mix_why"] = mix["why"]
        if mix["state"] == "ready":
            info["audio_path"] = f"{base}/clip-mix"
            info["shift"] = mix["shift"]
            info["mix_runs"] = mix.get("runs", [])   # où le son de Sona est dans le clip (début, fin en secondes)
    return info


async def _ensure_clip(deps: ApiDeps, source: str, source_id: str, track: TrackInfo | None = None,
                       limited: bool = True) -> dict | None:
    """La ligne du clip retenu pour ce morceau ; le cherche s'il n'y en a pas encore. `track` : fiche déjà obtenue de la
    source. `limited=False` : la vitrine des clips, qui a ses propres limites."""
    key = (source, source_id)
    row = await deps.repo.clip_get(source, source_id)
    if row is not None:
        return row
    if _misses.get(key, 0) > time.monotonic():
        return None
    async with _locks[key]:
        row = await deps.repo.clip_get(source, source_id)
        if row is not None:
            return row
        if track is None:
            if limited:
                limits.check(deps, "clip-search", 60, 600)
            track = await stream._track_for(deps, source, source_id)
        notes: list[str] = []
        try:
            found = await clips.find_clip(track, await deps.repo.clip_rejected(source, source_id), notes)
        except clips.SearchFailed as exc:
            _misses[key] = time.monotonic() + SEARCH_RETRY
            _why[key] = {"reason": "search_failed", "notes": [str(exc)]}
            return None
        if found is None:
            _misses[key] = time.monotonic() + MISS_TTL
            _why[key] = {"reason": "not_found", "notes": notes}
            return None
        _why.pop(key, None)
        await deps.repo.clip_set(
            source, source_id, found.video_id, found.title, found.channel, found.kind, found.duration_seconds
        )
        return await deps.repo.clip_get(source, source_id)


@router.get("/tracks/{source}/{source_id}/clip")
async def get_clip(
    source: str,
    source_id: str,
    h: int = Query(clips.DEFAULT_HEIGHT, description="Hauteur d'image que l'app va demander : préparée à l'avance"),
    q: str = Query("best", description="Qualité d'écoute de la personne : le mélange part du même fichier"),
    mix: bool = Query(False, description="L'app affiche l'image sur la musique : préparer dès maintenant le calage du morceau"),
    deps: ApiDeps = Depends(require_token),
) -> dict:
    """Le clip du morceau (adresses de son image et de son son), ou `available: false`
    avec la raison (`reason`, `notes`) quand il n'y en a pas."""
    if source not in clips.CATALOG_SOURCES:
        return {"available": False}
    row = await _ensure_clip(deps, source, source_id)
    quality = _quality(q, deps)
    if row is not None:
        _prepare(deps, source, source_id, row["video_id"], _height(h))
        if mix:   # l'iPhone montre l'image sans jamais demander le son du clip : sans ça, le calage ne se faisait jamais
            _start_mix(deps, source, source_id, row["video_id"], quality)
        else:
            _recall_mix(deps, source, source_id, row["video_id"], quality)
    return _info(source, source_id, row, quality)


# Le son du clip mélangé au son de Sona (voir services/clip_mix.py) : fabriqué en arrière-plan, une fois par clip.
MIX_RETRY = 10 * 60   # une panne passagère (téléchargement, YouTube) : nouvel essai au bout de ce délai
_mixes: dict[tuple[str, str, str], dict] = {}   # (source, titre, qualité d'écoute)
_mix_tasks: dict[tuple[str, str, str], asyncio.Task] = {}


def _known_mix(key: tuple[str, str, str]) -> dict | None:
    mix = _mixes.get(key)
    if mix and mix["state"] == "ready" and not Path(mix["path"]).is_file():
        # Le cache disque a pu être purgé entre deux écoutes. Autoriser une nouvelle préparation.
        _mixes.pop(key)
        return None
    return mix


def _mix_paths(deps: ApiDeps, source: str, source_id: str, video_id: str, quality: str = "best") -> tuple[Path, Path]:
    stem = f"mix-{video_id}-{hashlib.sha1(f'{source}:{source_id}:{quality}'.encode()).hexdigest()[:10]}"
    return deps.settings.clips_cache_dir / f"{stem}.flac", deps.settings.clips_cache_dir / f"{stem}.json"


def _recall_mix(deps: ApiDeps, source: str, source_id: str, video_id: str, quality: str = "best") -> bool:
    """Reprend le mélange déjà fabriqué (ou le constat qu'il n'y en a pas) s'il est sur le disque : le clip démarre alors
    directement avec le son de Sona, même après un redémarrage du serveur."""
    audio, sidecar = _mix_paths(deps, source, source_id, video_id, quality)
    try:
        saved = json.loads(sidecar.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return False
    if saved.get("v") != clip_mix.VERSION:
        return False  # fabriqué avec une ancienne version du calcul : à refaire
    if saved.get("none"):
        _mixes[(source, source_id, quality)] = {"video_id": video_id, "state": "none", "why": "le morceau ne se retrouve pas dans le son du clip (autre version ?)"}
    elif audio.is_file():
        _mixes[(source, source_id, quality)] = {"video_id": video_id, "state": "ready", "shift": saved["shift"], "runs": saved.get("runs", []), "path": str(audio)}
    else:
        return False
    return True


def _start_mix(deps: ApiDeps, source: str, source_id: str, video_id: str, quality: str = "best") -> None:
    """Lance (une fois) la recherche du morceau dans le son du clip et la fabrication du son mélangé ; relit le résultat
    déjà fabriqué s'il est sur le disque."""
    key = (source, source_id, quality)
    if video_id in OTHER_EDIT_VIDEOS:
        _mixes[key] = {"video_id": video_id, "state": "none", "why": "le clip est monté autrement que le morceau"}
        return
    known = _known_mix(key)
    if known is not None and known["video_id"] == video_id and (known["state"] != "pending" or key in _mix_tasks):
        if known["state"] != "none" or time.monotonic() < known.get("retry", float("inf")):
            return
    if _recall_mix(deps, source, source_id, video_id, quality):
        return
    audio, sidecar = _mix_paths(deps, source, source_id, video_id, quality)
    _mixes[key] = {"video_id": video_id, "state": "pending"}

    async def build() -> None:
        # `why` : ce que le propriétaire lit dans « Infos sur le clip » ; `retry` : panne passagère, on réessaiera plus tard.
        outcome: dict = {"video_id": video_id, "state": "none", "why": "erreur inattendue", "retry": time.monotonic() + MIX_RETRY}
        try:
            ffmpeg = deps.settings.ffmpeg_path
            if not audio_match.chromaprint_available(ffmpeg):
                outcome["why"] = "ffmpeg du serveur sans chromaprint"
                return
            try:
                # Le même fichier que le mode Sona : ta musique locale (qualité Lossless), sinon le fichier du serveur.
                listening = "lossless" if quality == "local" else quality
                local = await stream.local_file(deps, source, source_id, listening)
                track_path = local[0] if local is not None else (await stream.ensure_file(deps, source, source_id, listening, "auto"))[0]
            except HTTPException as exc:
                outcome["why"] = f"le morceau n'a pas pu être récupéré ({exc.detail})"
                return
            clip_path = await _downloaded(deps, video_id, "audio", clips.DEFAULT_HEIGHT)
            if clip_path is None:
                outcome["why"] = "le son du clip n'a pas pu être téléchargé"
                return
            prints = await asyncio.gather(
                asyncio.to_thread(audio_match.fingerprint, ffmpeg, Path(track_path)),
                asyncio.to_thread(audio_match.fingerprint, ffmpeg, clip_path),
            )
            found = await asyncio.to_thread(clip_mix.align, *prints)
            deps.settings.clips_cache_dir.mkdir(parents=True, exist_ok=True)
            if found is None:
                sidecar.write_text(json.dumps({"v": clip_mix.VERSION, "none": True}), encoding="utf-8")
                logger.info("Clip %s : le morceau %s:%s ne s'y retrouve pas, le son reste celui de YouTube", video_id, source, source_id)
                outcome = {"video_id": video_id, "state": "none", "why": "le morceau ne se retrouve pas dans le son du clip (autre version ?)"}
                return
            partial = audio.with_name(audio.stem + ".part.flac")
            await asyncio.to_thread(clip_mix.render, ffmpeg, clip_path, Path(track_path), found, partial)
            partial.replace(audio)
            sidecar.write_text(json.dumps({"v": clip_mix.VERSION, "shift": found.shift, "runs": found.runs}), encoding="utf-8")
            logger.info("Clip %s : son mélangé (décalage %.2f s, %d passage(s))", video_id, found.shift, len(found.runs))
            outcome = {"video_id": video_id, "state": "ready", "shift": found.shift, "runs": [list(r) for r in found.runs], "path": str(audio)}
        except Exception as exc:  # facultatif : le son de YouTube joue très bien seul
            logger.info("Son mélangé du clip %s impossible : %s", video_id, exc)
            outcome["why"] = f"{type(exc).__name__} : {exc}"[:200]
        finally:
            if _mixes.get(key, {}).get("video_id") == video_id:  # le clip n'a pas changé entretemps
                _mixes[key] = outcome

    task = asyncio.create_task(build())
    _mix_tasks[key] = task
    task.add_done_callback(lambda t, key=key: _mix_tasks.pop(key, None) if _mix_tasks.get(key) is t else None)


# Le relais direct de l'adresse de YouTube est refusé pour ce clip : pendant ce délai, on passe tout de suite
# par le fichier téléchargé au lieu de refaire deux extractions pour rien.
DIRECT_RETRY = 30 * 60
_direct_broken: dict[str, float] = {}
_downloads: dict[str, asyncio.Task] = {}


async def _downloaded(deps: ApiDeps, video_id: str, kind: str, height: int) -> Path | None:
    """Le fichier du clip, téléchargé s'il ne l'est pas encore (un seul téléchargement par fichier, même demandé
    par plusieurs requêtes `Range` à la fois ; il continue si l'une d'elles est abandonnée)."""
    directory = deps.settings.clips_cache_dir
    stem = clips.file_stem(video_id, kind, height)
    found = clips.cached_file(directory, stem)
    if found is None:
        task = _downloads.get(stem)
        if task is None:
            task = asyncio.create_task(clips.download_clip_file(video_id, kind, height, directory, deps.settings.youtube_cookies_file))
            _downloads[stem] = task
            task.add_done_callback(lambda _t, stem=stem: _downloads.pop(stem, None))
        found = await asyncio.shield(task)
        if found is not None:
            stream.prune_cache(directory, deps.settings.clips_cache_max_mb * 1024 * 1024, keep=found)
    if found is not None:
        stream._touch(str(found))
    return found


def _file_response(path: Path, kind: str) -> FileResponse:
    if kind == "video":
        media = "video/mp4" if path.suffix == ".mp4" else f"video/{path.suffix.lstrip('.')}"
    else:
        media = "audio/mp4" if path.suffix in (".m4a", ".mp4") else f"audio/{path.suffix.lstrip('.')}"
    return FileResponse(path, media_type=media, headers={"X-Content-Type-Options": "nosniff"})


def _keys(source: str, source_id: str, video_id: str, height: int) -> dict[str, tuple]:
    return {"video": (source, source_id, video_id, f"v{height}"), "audio": (source, source_id, video_id, f"a{height}")}


async def _direct(deps: ApiDeps, source: str, source_id: str, video_id: str, height: int, kind: str) -> live_stream.LiveSource | None:
    """L'adresse directe de l'image ou du son chez YouTube (une seule extraction pour les deux, mémorisée)."""
    keys = _keys(source, source_id, video_id, height)
    known, direct = _streams.get(keys[kind])
    if not known:
        async with _streams.lock((source, source_id, video_id, f"x{height}")):
            known, direct = _streams.get(keys[kind])
            if not known:
                video, audio = await clips.resolve_clip(video_id, deps.settings.youtube_cookies_file, height)
                _streams.put(keys["video"], video)
                _streams.put(keys["audio"], audio)
                direct = video if kind == "video" else audio
    return direct


# Préparation en avance : la recherche du clip se fait quand le titre démarre ; l'extraction (plusieurs secondes) ou le
# téléchargement de repli (des dizaines) se font tout de suite après, pas au moment où l'image est demandée.
_warming: dict[tuple[str, int], asyncio.Task] = {}


def _prepare(deps: ApiDeps, source: str, source_id: str, video_id: str, height: int) -> None:
    key = (video_id, height)
    if key in _warming:
        return
    keys = _keys(source, source_id, video_id, height)
    if _direct_broken.get(video_id, 0) <= time.monotonic() and _streams.get(keys["video"])[0]:
        return  # adresses déjà connues

    async def warm() -> None:
        try:
            if _direct_broken.get(video_id, 0) > time.monotonic():
                await _downloaded(deps, video_id, "audio", height)
                await _downloaded(deps, video_id, "video", height)
            else:
                await _direct(deps, source, source_id, video_id, height, "video")
        except Exception as exc:  # préparation facultative : la vraie demande réessaiera et dira l'erreur
            logger.info("Préparation du clip %s : %s", video_id, exc)

    task = asyncio.create_task(warm())
    _warming[key] = task
    task.add_done_callback(lambda _t, key=key: _warming.pop(key, None))


async def _relay(request: Request, deps: ApiDeps, source: str, source_id: str, kind: str, height: int) -> object:
    """Image (`kind` « video ») ou son (« audio ») du clip du morceau. D'abord relayés depuis l'adresse de YouTube
    (démarrage immédiat ; image et son sortent d'une seule extraction). Si YouTube refuse ce relais, le clip est
    téléchargé par `yt-dlp` et servi depuis le disque, comme l'audio des titres."""
    row = await deps.repo.clip_get(source, source_id) if source in clips.CATALOG_SOURCES else None
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de clip pour ce titre.")
    video_id = row["video_id"]
    keys = _keys(source, source_id, video_id, height)
    if _direct_broken.get(video_id, 0) <= time.monotonic():
        for attempt in (1, 2):
            direct = await _direct(deps, source, source_id, video_id, height, kind)
            if direct is None:
                break
            try:
                return await stream._proxy(request, direct)
            except stream._LiveFailed as exc:
                logger.info("Relais du clip %s interrompu (%s)%s", video_id, exc, ", nouvelle adresse" if attempt == 1 else "")
                for key in keys.values():
                    _streams.drop(key)
        _direct_broken[video_id] = time.monotonic() + DIRECT_RETRY
        logger.info("Relais direct du clip %s impossible : téléchargement", video_id)
    path = await _downloaded(deps, video_id, kind, height)
    if path is None:
        raise HTTPException(
            status.HTTP_502_BAD_GATEWAY, f"Le clip n'a pas pu être récupéré chez YouTube ({'image' if kind == 'video' else 'son'}).",
        )
    return _file_response(path, kind)


def _height(h: int) -> int:
    if h not in clips.HEIGHTS:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, f"Hauteur inconnue : {', '.join(map(str, clips.HEIGHTS))}.")
    return h


@router.get("/stream/{source}/{source_id}/clip.mp4")
async def stream_clip(
    request: Request,
    source: str,
    source_id: str,
    h: int = Query(clips.DEFAULT_HEIGHT, description="Hauteur maximale de l'image"),
    deps: ApiDeps = Depends(require_token),
):
    """L'image du clip, sans son (le son vient de `clip-audio`)."""
    return await _relay(request, deps, source, source_id, "video", _height(h))


@router.get("/stream/{source}/{source_id}/clip-audio")
async def stream_clip_audio(
    request: Request,
    source: str,
    source_id: str,
    h: int = Query(clips.DEFAULT_HEIGHT, description="La hauteur demandée pour l'image : le son sort de la même extraction"),
    q: str = Query("best"),
    deps: ApiDeps = Depends(require_token),
):
    """Le son du clip, à sa meilleure qualité. Quelqu'un regarde ce clip : c'est le moment de préparer son mélange avec le son
    de Sona (pas avant : ça télécharge le son du clip et le morceau)."""
    row = await deps.repo.clip_get(source, source_id) if source in clips.CATALOG_SOURCES else None
    if row is not None:
        _start_mix(deps, source, source_id, row["video_id"], _quality(q, deps))
    return await _relay(request, deps, source, source_id, "audio", _height(h))


@router.get("/stream/{source}/{source_id}/clip-mix")
async def stream_clip_mix(source: str, source_id: str, q: str = Query("best"), deps: ApiDeps = Depends(require_token)):
    """Le son du clip avec le son de Sona à la place du morceau (quand il est prêt : `mix: "ready"` dans la fiche du clip)."""
    mix = _known_mix((source, source_id, _quality(q, deps)))
    if mix is None or mix["state"] != "ready":
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de son mélangé pour ce clip.")
    stream._touch(mix["path"])
    return _file_response(Path(mix["path"]), "audio")


class ClipUrl(BaseModel):
    url: str = Field(max_length=300)


@router.post("/tracks/{source}/{source_id}/clip/url")
async def set_clip_url(source: str, source_id: str, payload: ClipUrl, deps: ApiDeps = Depends(require_owner)) -> dict:
    """« Ce n'est pas le bon clip » : le clip de ce titre devient la vidéo YouTube dont la personne donne le lien (watch,
    youtu.be, shorts, music.youtube.com… ou l'identifiant seul). Remplace le clip retenu, sans rien chercher."""
    if source not in clips.CATALOG_SOURCES:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de clip pour ce type de titre.")
    video_id = clips.video_id_from_url(payload.url)
    if video_id is None:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "Ce lien n'est pas celui d'une vidéo YouTube.")
    found = await clips.describe_video(video_id, deps.settings.youtube_cookies_file)
    await deps.repo.clip_set(source, source_id, found.video_id, found.title, found.channel, found.kind, found.duration_seconds)
    logger.info("Clip choisi à la main pour %s:%s : %s (%s)", source, source_id, found.video_id, found.title)
    _misses.pop((source, source_id), None)
    _why.pop((source, source_id), None)
    for stale in [k for k in _streams._entries if k[:2] == (source, source_id)]:
        _streams.drop(stale)
    row = await deps.repo.clip_get(source, source_id)
    _prepare(deps, source, source_id, row["video_id"], clips.DEFAULT_HEIGHT)
    return _info(source, source_id, row)


@router.post("/tracks/{source}/{source_id}/clip/wrong")
async def wrong_clip(source: str, source_id: str, deps: ApiDeps = Depends(require_owner)) -> dict:
    """« Mauvais clip ? » : ce clip n'est plus jamais proposé pour ce morceau
    et on en cherche un autre (ou aucun)."""
    row = await deps.repo.clip_get(source, source_id)
    if row is not None:
        await deps.repo.clip_reject(source, source_id, row["video_id"])
        logger.info("Clip %s écarté pour %s:%s (mauvais clip signalé)", row["video_id"], source, source_id)
    for stale_mix in [k for k in _mixes if k[:2] == (source, source_id)]:
        _mixes.pop(stale_mix)
    _misses.pop((source, source_id), None)
    _why.pop((source, source_id), None)
    for stale in [k for k in _streams._entries if k[:2] == (source, source_id)]:
        _streams.drop(stale)
    return _info(source, source_id, await _ensure_clip(deps, source, source_id))


# ── Vitrine des clips : la page Clips et la section d'un album ────────────────────────────────────
# On montre tout de suite les clips déjà connus ; les autres sont cherchés en arrière-plan, deux à la fois, et l'app
# redemande tant que `pending` n'est pas à zéro.
HUNTS_AT_ONCE = 2
HUNT_MAX = 40   # recherches en attente au plus, tous comptes confondus
FRESH_TTL = 30 * 60
_hunts: dict[tuple[str, str], asyncio.Task] = {}
_hunt_slots: dict[asyncio.AbstractEventLoop, asyncio.Semaphore] = {}
_fresh: dict[int, tuple[float, list[TrackInfo]]] = {}   # nouvelles sorties de chaque personne (appels Deezer)


async def _hunt(deps: ApiDeps, source: str, source_id: str, info: TrackInfo | None) -> None:
    slots = _hunt_slots.setdefault(asyncio.get_running_loop(), asyncio.Semaphore(HUNTS_AT_ONCE))
    async with slots:
        try:
            await _ensure_clip(deps, source, source_id, info, limited=False)
        except Exception as exc:  # une recherche ratée ne doit pas tourner en boucle
            _misses[(source, source_id)] = time.monotonic() + SEARCH_RETRY
            logger.info("Clip de %s:%s introuvable : %s", source, source_id, exc)


def _seek(deps: ApiDeps, source: str, source_id: str, info: TrackInfo | None = None) -> bool:
    """Lance la recherche en tâche de fond ; faux s'il n'y a rien à attendre. `info` seulement s'il vient de la source."""
    key = (source, source_id)
    if _misses.get(key, 0) > time.monotonic():
        return False
    if key not in _hunts:
        if len(_hunts) >= HUNT_MAX:
            return False
        task = asyncio.create_task(_hunt(deps, source, source_id, info))
        _hunts[key] = task
        task.add_done_callback(lambda _t, key=key: _hunts.pop(key, None))
    return True


async def _gallery(deps: ApiDeps, tracks: list[TrackInfo], trusted: bool = True) -> tuple[list[dict], int]:
    """(les titres qui ont un clip, dans l'ordre reçu et sans doublon de vidéo ; recherches encore en cours)."""
    items, pending, seen, videos = [], 0, set(), set()
    for info in tracks:
        key = (info.source, info.source_id)
        if key in seen or info.source not in clips.CATALOG_SOURCES:
            continue
        seen.add(key)
        row = await deps.repo.clip_get(*key)
        if row is not None:
            if row["video_id"] not in videos:
                videos.add(row["video_id"])
                items.append({"track": Track.from_info(info).model_dump(), "video_id": row["video_id"]})
            continue
        pending += _seek(deps, *key, info if trusted else None)
    return items, pending


def _played(row: dict) -> TrackInfo:
    """La fiche d'un titre tel que les écoutes le connaissent (assez pour chercher son clip et le jouer)."""
    return TrackInfo(
        source=row["source"], source_id=row["source_id"], title=row["title"], artist=row["artist"], album=row["album"],
        year=None, duration_seconds=row["duration_seconds"], cover_url=row["cover_url"],
        artist_source_id=row["artist_source_id"], album_source_id=row["album_source_id"],
    )


async def _album_tracks(deps: ApiDeps, source: str, source_id: str) -> list[TrackInfo]:
    album = await lookup.get_album(deps, source, source_id)
    return [
        replace(t, cover_url=t.cover_url or album.cover_url, album=t.album or album.title,
                album_source_id=t.album_source_id or album.source_id)
        for t in album.tracks or []
    ]


async def _fresh_tracks(deps: ApiDeps) -> list[TrackInfo]:
    """Les premiers titres des sorties récentes de tes artistes."""
    known = _fresh.get(deps.user_id)
    if known and known[0] > time.monotonic():
        return known[1]
    found: list[TrackInfo] = []
    try:
        for release in (await releases.recent_releases(deps, deps.user_id))[:8]:
            found += (await _album_tracks(deps, release["source"], release["source_id"]))[:2]
    except Exception as exc:  # Deezer indisponible : la page garde ses autres rubriques
        logger.info("Nouvelles sorties en clip indisponibles : %s", exc)
    _fresh[deps.user_id] = (time.monotonic() + FRESH_TTL, found)
    return found


@router.get("/clips/album/{source}/{source_id}")
async def album_clips(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Les clips des titres d'un album ou d'un single."""
    limits.check(deps, "clip-browse", 120, 600)
    if source not in clips.CATALOG_SOURCES:
        return {"items": [], "pending": 0}
    try:
        tracks = await _album_tracks(deps, source, source_id)
    except (lookup.UnknownSourceError, *lookup.ProviderErrors) as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, str(exc)) from exc
    items, pending = await _gallery(deps, tracks)
    return {"items": items, "pending": pending}


@router.get("/clips/home")
async def clips_home(deps: ApiDeps = Depends(require_token)) -> dict:
    """La page Clips : tes titres, ce qui tourne sur Sona en ce moment, les nouvelles sorties de tes artistes."""
    limits.check(deps, "clip-browse", 120, 600)
    now = datetime.now(timezone.utc)
    mine = [
        asdict(p) for p in await deps.repo.plays_between(deps.user_id, stats_service.to_utc_iso(now - timedelta(days=90)), None)
        if p.source in clips.CATALOG_SOURCES and p.source_id
    ]
    latest = {(p["source"], p["source_id"]): p for p in mine}
    most = Counter((p["source"], p["source_id"]) for p in mine).most_common(24)
    trending = await deps.repo.plays_trending(stats_service.to_utc_iso(now - timedelta(days=14)), 24)
    sections, pending = [], 0
    for key, title, tracks, trusted in (
        ("trending", "En ce moment sur Sona", [_played(r) for r in trending], False),
        ("yours", "Tes titres en clip", [_played(latest[k]) for k, _ in most], False),
        ("new", "Nouvelles sorties", await _fresh_tracks(deps), True),
    ):
        items, waiting = await _gallery(deps, tracks, trusted)
        pending += waiting
        sections.append({"id": key, "title": title, "items": items})
    return {"sections": sections, "pending": pending}


@router.get("/clips/artist/{source}/{source_id}")
async def artist_clips(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Les clips des titres les plus écoutés d'un artiste."""
    limits.check(deps, "clip-browse", 120, 600)
    if source not in clips.CATALOG_SOURCES:
        return {"items": [], "pending": 0}
    try:
        tracks = await lookup.get_artist_top_tracks(deps, source, source_id)
    except (lookup.UnknownSourceError, *lookup.ProviderErrors) as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, str(exc)) from exc
    items, pending = await _gallery(deps, tracks[:20])
    return {"items": items, "pending": pending}


class ClipKey(BaseModel):
    source: str = Field(max_length=20)
    source_id: str = Field(max_length=100)


class WhichIn(BaseModel):
    items: list[ClipKey] = Field(max_length=60)
    hunt: bool = False   # chercher ceux qu'on ne connaît pas encore (suite d'une file de clips)


@router.post("/clips/which")
async def which_clips(payload: WhichIn, deps: ApiDeps = Depends(require_token)) -> dict:
    """Parmi ces titres, ceux qui ont un clip (`ids` : « source:identifiant »)."""
    limits.check(deps, "clip-which", 300, 600)
    ids, pending = [], 0
    for item in payload.items:
        if item.source not in clips.CATALOG_SOURCES:
            continue
        if await deps.repo.clip_get(item.source, item.source_id) is not None:
            ids.append(f"{item.source}:{item.source_id}")
        elif payload.hunt:
            pending += _seek(deps, item.source, item.source_id)
    return {"ids": ids, "pending": pending}

