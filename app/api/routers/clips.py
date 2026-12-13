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
from collections import defaultdict
from pathlib import Path

from fastapi import APIRouter, Depends, HTTPException, Query, Request, status
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field

from app.api import limits
from app.api.auth import require_owner, require_token
from app.api.routers import stream
from app.api.state import ApiDeps
from app.db.repository import QUALITY_CHOICES
from app.services import audio_match, clip_mix, clips, live_stream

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


def _quality(q: str, deps: ApiDeps) -> str:
    """La qualité d'écoute demandée par l'appli (celle du mode Sona) ; une valeur inconnue vaut « meilleure »."""
    # Seul l'administrateur peut écouter les fichiers locaux. Son mélange doit rester séparé, même sur disque.
    if q == "lossless" and deps.is_admin and deps.settings.local_music_dir is not None:
        return "local"
    return q if q in QUALITY_CHOICES else "best"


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


async def _ensure_clip(deps: ApiDeps, source: str, source_id: str) -> dict | None:
    """La ligne du clip retenu pour ce morceau ; le cherche s'il n'y en a pas encore."""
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
