"""Sona Connect : reprendre la lecture d'un appareil à l'autre, piloter un
appareil depuis un autre (voir services/connect.py)."""

from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Request, status
from pydantic import BaseModel, Field

from app.api.auth import require_token
from app.api.clientip import client_ip
from app.api.routers.device_login import login_requests
from app.api.schemas import Track
from app.api.state import ApiDeps
from app.services import connect, device_login

router = APIRouter(prefix="/connect", tags=["sona connect"])
MAX_QUEUE = 150


class PlaybackIn(BaseModel):
    queue: list[Track] = Field(min_length=1, max_length=500)
    index: int = Field(0, ge=0)
    position: float = Field(0, ge=0)
    paused: bool = False
    volume: float | None = Field(None, ge=0, le=1)
    name: str | None = Field(None, max_length=200)
    # Options de lecture, montrées et pilotées par la télécommande.
    shuffle: bool | None = None
    repeat: str | None = Field(None, pattern="^(off|all|one)$")
    liked: bool | None = None
    # Hauteur d'image du clip quand c'est lui qui joue : la position est alors celle du clip.
    clip: int | None = Field(None, ge=1, le=4320)
    # Titre en chargement : le son ne sort pas encore.
    buffering: bool = False


class SyncIn(BaseModel):
    device_id: str = Field(min_length=6, max_length=64)
    name: str = Field(min_length=1, max_length=60)
    # `desktop` : Sona pour Windows (l'app d'ordinateur, voir desktop/).
    # `quest` : Sona pour Meta Quest (voir quest/).
    # `tv` : Sona pour Android TV (voir tv/).
    kind: str = Field("web", pattern="^(iphone|web|desktop|quest|tv)$")
    state: PlaybackIn | None = None
    # Lecture lancée à la main sur cet appareil : les autres se mettent en pause.
    claim: bool = False
    # Secondes d'attente d'une nouveauté (commande, lecture qui change
    # ailleurs) avant de répondre : réactions quasi instantanées.
    wait: float = Field(0, ge=0, le=30)
    # La page qui jouait se ferme.
    bye: bool = False


class SaveIn(BaseModel):
    device_id: str = Field(min_length=6, max_length=64)


class RenameIn(BaseModel):
    # Vide : l'appareil reprend son propre nom.
    name: str = Field("", max_length=40)


class CommandIn(BaseModel):
    device_id: str = Field(min_length=6, max_length=64)
    target: str = Field(min_length=6, max_length=64)
    action: str
    position: float | None = Field(None, ge=0)
    volume: float | None = Field(None, ge=0, le=1)
    index: int | None = Field(None, ge=0, le=500)
    # `play_tracks` : les titres à lancer sur l'appareil, et le nom de la liste.
    queue: list[Track] | None = Field(None, min_length=1, max_length=MAX_QUEUE)
    name: str | None = Field(None, max_length=200)
    # `clip` : lancer (true) ou quitter (false) le clip du titre en cours.
    on: bool | None = None


@router.post("/sync")
async def sync(payload: SyncIn, request: Request, deps: ApiDeps = Depends(require_token)) -> dict:
    if payload.bye:
        connect.bye(deps.user_id, payload.device_id)
        return {}
    # Sona pour Windows, le casque Quest et la TV s'inscrivent tout seuls dans « Appareils »
    # (sauf s'ils y ont été oubliés) : rien à ajouter à la main pour les piloter du
    # téléphone. Une seule écriture en base par appareil, pas une à chaque relevé.
    autosave = (deps.user_id, payload.device_id, payload.name)
    if payload.kind in ("desktop", "quest", "tv") and autosave not in connect.autosaved:
        await deps.repo.connect_autosave(deps.user_id, payload.device_id, payload.name, payload.kind)
        connect.autosaved.add(autosave)
    state = None
    if payload.state is not None:
        state = payload.state.model_dump()
        state["queue"] = [t.model_dump() for t in payload.state.queue]
    # Un appareil du compte est ici, sur ce réseau : s'il arrive une demande de
    # connexion (casque, TV…) de ce réseau, on la lui propose (`login_requests`).
    if deps.account is not None:
        device_login.seen(device_login.network_key(client_ip(request)), deps.user_id)
    result = await connect.sync_wait(
        deps.user_id, payload.device_id, payload.name, payload.kind, state, payload.claim, payload.wait, request.is_disconnected
    )
    return result | {"login_requests": login_requests(deps, request)}


@router.post("/command", status_code=status.HTTP_204_NO_CONTENT, response_model=None)
async def send_command(payload: CommandIn, deps: ApiDeps = Depends(require_token)) -> None:
    extra = {k: v for k, v in (("position", payload.position), ("volume", payload.volume), ("index", payload.index),
                               ("name", payload.name), ("on", payload.on)) if v is not None}
    if payload.action == "play_tracks":
        if not payload.queue:
            raise HTTPException(status.HTTP_422_UNPROCESSABLE_ENTITY, "Aucun titre à lancer.")
        extra["queue"] = [t.model_dump() for t in payload.queue]
        extra["index"] = min(payload.index or 0, len(payload.queue) - 1)
    try:
        sent = connect.command(deps.user_id, payload.device_id, payload.target, payload.action, extra)
    except ValueError:
        raise HTTPException(status.HTTP_422_UNPROCESSABLE_ENTITY, "Commande inconnue.")
    except connect.NothingToPlay:
        raise HTTPException(status.HTTP_409_CONFLICT, "Lance d'abord un titre : il n'y a rien à envoyer.")
    if not sent:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Cet appareil n'est plus connecté.")


MAX_SAVED = 20


def _saved_item(user_id: int, row: dict) -> dict:
    """Un appareil enregistré, avec sa lecture s'il est allumé."""
    live = connect.device_info(user_id, row["device_id"]) or {}
    return {
        "id": row["device_id"], "name": row.get("label") or live.get("name") or row["name"],
        "kind": live.get("kind") or row["kind"], "renamed": bool(row.get("label")),
        "saved_at": row["saved_at"], "online": bool(live.get("online")), "playing": bool(live.get("playing")),
        "track": live.get("track"), "volume": live.get("volume"), "position": live.get("position", 0),
        "seen_seconds": live.get("seen_seconds"), "shuffle": live.get("shuffle"), "repeat": live.get("repeat"),
        "liked": live.get("liked"),
    }


@router.get("/saved")
async def saved_devices(deps: ApiDeps = Depends(require_token)) -> list[dict]:
    """« Appareils » : les appareils enregistrés (PC…), allumés ou non."""
    return [_saved_item(deps.user_id, row) for row in await deps.repo.connect_saved(deps.user_id)]


@router.post("/saved")
async def save_device(payload: SaveIn, deps: ApiDeps = Depends(require_token)) -> dict:
    """Enregistre un appareil du compte (vu récemment) : il reste dans la
    liste même éteint, et un appui le pilote dès qu'il est allumé."""
    live = connect.device_info(deps.user_id, payload.device_id)
    if live is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Appareil introuvable : ouvre Sona dessus, avec ce compte.")
    rows = await deps.repo.connect_saved(deps.user_id)
    if len(rows) >= MAX_SAVED and all(r["device_id"] != payload.device_id for r in rows):
        raise HTTPException(status.HTTP_409_CONFLICT, f"{MAX_SAVED} appareils au plus : oublies-en un d'abord.")
    await deps.repo.connect_save(deps.user_id, payload.device_id, live["name"], live["kind"])
    row = next(r for r in await deps.repo.connect_saved(deps.user_id) if r["device_id"] == payload.device_id)
    return _saved_item(deps.user_id, row)


@router.delete("/saved/{device_id}", status_code=status.HTTP_204_NO_CONTENT, response_model=None)
async def forget_device(device_id: str, deps: ApiDeps = Depends(require_token)) -> None:
    await deps.repo.connect_forget(deps.user_id, device_id)


@router.patch("/saved/{device_id}")
async def rename_device(device_id: str, payload: RenameIn, deps: ApiDeps = Depends(require_token)) -> dict:
    """Renomme un appareil enregistré (nom vide : son propre nom)."""
    label = payload.name.strip() or None
    if not await deps.repo.connect_rename(deps.user_id, device_id, label):
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Appareil inconnu.")
    row = next(r for r in await deps.repo.connect_saved(deps.user_id) if r["device_id"] == device_id)
    return _saved_item(deps.user_id, row)


@router.get("/devices/{device_id}/queue")
async def device_queue(device_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """« À suivre » sur un autre appareil : sa file, pour y choisir un titre."""
    queue = connect.device_queue(deps.user_id, device_id)
    if queue is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Cet appareil n'est plus connecté.")
    return queue
