"""Préférences du compte partagées entre ses appareils (épinglés…) : une valeur JSON par clé, dernière écriture gagnée."""

from __future__ import annotations

import json
import time
from typing import Any

from fastapi import APIRouter, Depends, HTTPException, status
from pydantic import BaseModel

from app.api.auth import require_token
from app.api.state import ApiDeps

router = APIRouter(prefix="/prefs", tags=["prefs"])

# Clés acceptées (une clé inconnue est refusée : la table ne sert pas de fourre-tout) et taille maximale d'une valeur.
# pins : épinglés · searches : recherches récentes · news_seen : dernière annonce vue · lyr_offsets : décalage des paroles par titre.
KEYS = {"pins", "searches", "news_seen", "lyr_offsets"}
MAX_BYTES = 64 * 1024


class PrefIn(BaseModel):
    value: Any


@router.get("")
async def read(deps: ApiDeps = Depends(require_token)) -> dict:
    return {"prefs": await deps.repo.prefs_get(deps.user_id)}


@router.put("/{key}")
async def write(key: str, payload: PrefIn, deps: ApiDeps = Depends(require_token)) -> dict:
    if key not in KEYS:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Préférence inconnue.")
    if len(json.dumps(payload.value, ensure_ascii=False)) > MAX_BYTES:
        raise HTTPException(status.HTTP_413_REQUEST_ENTITY_TOO_LARGE, "Valeur trop grande.")
    at = await deps.repo.prefs_set(deps.user_id, key, payload.value, int(time.time() * 1000))
    return {"value": payload.value, "updated_at": at}
