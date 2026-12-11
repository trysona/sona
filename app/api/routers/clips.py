"""Clips vidéo : le clip officiel d'un morceau, relayé à l'app (voir services/clips.py).

Quand on choisit le clip, l'app joue SON image et SON son : `GET /tracks/{source}/{id}/clip`
dit s'il existe, `GET /stream/{source}/{id}/clip.mp4` en relaie l'image et
`GET /stream/{source}/{id}/clip-audio` le son (requêtes `Range` comprises,
jeton dans l'adresse comme pour l'audio)."""

from __future__ import annotations

import asyncio
import logging
import time
from collections import defaultdict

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


def reset() -> None:
    _misses.clear()
    _why.clear()
    _locks.clear()
    _streams.clear()


def _info(source: str, source_id: str, row: dict | None) -> dict:
    if row is None:
        return {"available": False, **_why.get((source, source_id), {})}
    base = f"/stream/{source}/{source_id}"
    return {
        "available": True,
        "video_id": row["video_id"],
        "title": row["title"],
        "channel": row["channel"],
        "kind": row["kind"],
        "duration_seconds": row["duration_seconds"],
        "video_path": f"{base}/clip.mp4",
        "audio_path": f"{base}/clip-audio",
    }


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
    """Le clip du morceau (adresses de son image et de son son), ou `available: false`
    avec la raison (`reason`, `notes`) quand il n'y en a pas."""
    if source not in clips.CATALOG_SOURCES:
        return {"available": False}
    return _info(source, source_id, await _ensure_clip(deps, source, source_id))


async def _relay(request: Request, deps: ApiDeps, source: str, source_id: str, kind: str, resolve) -> object:
    """Relaie l'image (`kind` « v ») ou le son (« a ») du clip du morceau. Deux essais,
    comme l'audio : une adresse expirée (403) se remplace par une neuve."""
    row = await deps.repo.clip_get(source, source_id) if source in clips.CATALOG_SOURCES else None
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de clip pour ce titre.")
    key = (source, source_id, row["video_id"], kind)
    for attempt in (1, 2):
        known, direct = _streams.get(key)
        if not known:
            async with _streams.lock(key):
                known, direct = _streams.get(key)
                if not known:
                    direct = await resolve(row["video_id"])
                    _streams.put(key, direct)
        if direct is None:
            raise HTTPException(status.HTTP_502_BAD_GATEWAY, "Le flux du clip est introuvable.")
        try:
            return await stream._proxy(request, direct)
        except stream._LiveFailed as exc:
            logger.info("Relais du clip %s interrompu (%s)%s", row["video_id"], exc, ", nouvelle adresse" if attempt == 1 else "")
            _streams.drop(key)
    raise HTTPException(status.HTTP_502_BAD_GATEWAY, "Le flux du clip est interrompu.")


@router.get("/stream/{source}/{source_id}/clip.mp4")
async def stream_clip(
    request: Request,
    source: str,
    source_id: str,
    h: int = Query(clips.DEFAULT_HEIGHT, description="Hauteur maximale de l'image"),
    deps: ApiDeps = Depends(require_token),
):
    """L'image du clip, sans son (le son vient de `clip-audio`)."""
    if h not in clips.HEIGHTS:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, f"Hauteur inconnue : {', '.join(map(str, clips.HEIGHTS))}.")
    return await _relay(
        request, deps, source, source_id, f"v{h}", lambda video_id: clips.resolve_stream(video_id, deps.settings.youtube_cookies_file, h)
    )


@router.get("/stream/{source}/{source_id}/clip-audio")
async def stream_clip_audio(request: Request, source: str, source_id: str, deps: ApiDeps = Depends(require_token)):
    """Le son du clip, à sa meilleure qualité."""
    return await _relay(
        request, deps, source, source_id, "a", lambda video_id: clips.resolve_audio(video_id, deps.settings.youtube_cookies_file)
    )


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
