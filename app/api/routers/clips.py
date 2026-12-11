"""Clips vidéo : le clip officiel d'un morceau, relayé à l'app (voir services/clips.py).

L'app joue l'audio de la personne et affiche ce clip en muet, calé dessus :
`GET /tracks/{source}/{id}/clip` dit s'il existe et de combien le décaler,
`GET /stream/{source}/{id}/clip.mp4` en relaie la vidéo (requêtes `Range`
comprises, jeton dans l'adresse comme pour l'audio)."""

from __future__ import annotations

import asyncio
import logging
import time
from collections import defaultdict
from pathlib import Path

from fastapi import APIRouter, Depends, HTTPException, Query, Request, status

from app.api import limits
from app.api.auth import require_owner, require_token
from app.api.routers import stream
from app.api.state import ApiDeps
from app.services import clips, live_stream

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
# Calages en cours (un seul par morceau) ; références gardées jusqu'à la fin.
_syncing: dict[tuple[str, str], asyncio.Task] = {}
# Calage raté pour une raison passagère : on ne réessaie pas avant ce délai.
SYNC_RETRY = 300
_sync_retry_at: dict[tuple[str, str], float] = {}


def reset() -> None:
    _misses.clear()
    _why.clear()
    _locks.clear()
    _streams.clear()
    _syncing.clear()
    _sync_retry_at.clear()


def _info(source: str, source_id: str, row: dict | None) -> dict:
    if row is None:
        return {"available": False, **_why.get((source, source_id), {})}
    return {
        "available": True,
        "video_id": row["video_id"],
        "title": row["title"],
        "channel": row["channel"],
        "kind": row["kind"],
        "duration_seconds": row["duration_seconds"],
        "sync": row["sync_state"],
        "offset": row["offset_seconds"],
        "path": f"/stream/{source}/{source_id}/clip.mp4",
    }


async def _track_audio(deps: ApiDeps, source: str, source_id: str) -> Path | None:
    """Le fichier audio vérifié du morceau, s'il est déjà sur le disque : c'est
    contre lui que le clip est calé."""
    for path in await deps.repo.stream_cache_paths(source, source_id):
        if Path(path).is_file():
            return Path(path)
    return None


def _start_sync(deps: ApiDeps, source: str, source_id: str, video_id: str, audio: Path) -> None:
    key = (source, source_id)
    if key in _syncing or _sync_retry_at.get(key, 0) > time.monotonic():
        return

    async def run() -> None:
        try:
            offset = await clips.sync_clip(video_id, audio, deps.settings.ffmpeg_path, deps.settings.youtube_cookies_file)
            await deps.repo.clip_sync_set(
                source, source_id, video_id, offset.seconds if offset else None, offset.error if offset else None
            )
        except clips.SyncFailed as exc:
            # Rien n'est conclu : le calage reste « en attente » et sera retenté dans quelques minutes.
            logger.info("Calage du clip %s de %s:%s impossible pour l'instant : %s", video_id, source, source_id, exc)
            _sync_retry_at[key] = time.monotonic() + SYNC_RETRY
        except Exception:
            logger.exception("Calage du clip %s de %s:%s", video_id, source, source_id)
            _sync_retry_at[key] = time.monotonic() + SYNC_RETRY
        finally:
            _syncing.pop(key, None)

    _syncing[key] = asyncio.create_task(run())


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
async def get_clip(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Le clip du morceau et son calage. `sync` : `ready` (décalage `offset`
    connu), `pending` (en cours, ou en attente que le fichier audio soit
    prêt — l'app redemande), `unknown` (calage automatique impossible : l'app
    laisse régler à la main)."""
    if source not in clips.CATALOG_SOURCES:
        return {"available": False}
    row = await _ensure_clip(deps, source, source_id)
    if row is not None and row["sync_state"] == "pending":
        audio = await _track_audio(deps, source, source_id)
        if audio is not None:
            _start_sync(deps, source, source_id, row["video_id"], audio)
    return _info(source, source_id, row)


@router.get("/stream/{source}/{source_id}/clip.mp4")
async def stream_clip(
    request: Request,
    source: str,
    source_id: str,
    h: int = Query(clips.DEFAULT_HEIGHT, description="Hauteur maximale de l'image"),
    deps: ApiDeps = Depends(require_token),
):
    if h not in clips.HEIGHTS:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, f"Hauteur inconnue : {', '.join(map(str, clips.HEIGHTS))}.")
    row = await deps.repo.clip_get(source, source_id) if source in clips.CATALOG_SOURCES else None
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de clip pour ce titre.")
    key = (source, source_id, row["video_id"], h)
    # Deux essais, comme l'audio : une adresse expirée (403) se remplace par une neuve.
    for attempt in (1, 2):
        known, direct = _streams.get(key)
        if not known:
            async with _streams.lock(key):
                known, direct = _streams.get(key)
                if not known:
                    direct = await clips.resolve_stream(row["video_id"], deps.settings.youtube_cookies_file, h)
                    _streams.put(key, direct)
        if direct is None:
            raise HTTPException(status.HTTP_502_BAD_GATEWAY, "Le flux vidéo du clip est introuvable.")
        try:
            return await stream._proxy(request, direct)
        except stream._LiveFailed as exc:
            logger.info("Relais du clip %s interrompu (%s)%s", row["video_id"], exc, ", nouvelle adresse" if attempt == 1 else "")
            _streams.drop(key)
    raise HTTPException(status.HTTP_502_BAD_GATEWAY, "Le flux vidéo du clip est interrompu.")


@router.post("/tracks/{source}/{source_id}/clip/wrong")
async def wrong_clip(source: str, source_id: str, deps: ApiDeps = Depends(require_owner)) -> dict:
    """« Mauvais clip ? » : ce clip n'est plus jamais proposé pour ce morceau
    et on en cherche un autre (ou aucun)."""
    row = await deps.repo.clip_get(source, source_id)
    if row is not None:
        await deps.repo.clip_reject(source, source_id, row["video_id"])
        logger.info("Clip %s écarté pour %s:%s (mauvais clip signalé)", row["video_id"], source, source_id)
    _misses.pop((source, source_id), None)
    _why.pop((source, source_id), None)
    for stale in [k for k in _streams._entries if k[:2] == (source, source_id)]:
        _streams.drop(stale)
    return _info(source, source_id, await _ensure_clip(deps, source, source_id))
