"""Annonces affichées à l'ouverture de Sona. Tout le monde les lit, le propriétaire seul les publie et les retire.

Qui a déjà vu quoi est retenu par chaque appareil (numéro de la dernière annonce montrée)."""

from __future__ import annotations

from typing import Annotated, Literal

from fastapi import APIRouter, Depends, HTTPException, status
from pydantic import BaseModel, StringConstraints

from app.api.auth import require_owner, require_token
from app.api.state import ApiDeps

router = APIRouter(prefix="/announcements", tags=["announcements"])


class AnnouncementIn(BaseModel):
    title: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=80)]
    body: Annotated[str, StringConstraints(strip_whitespace=True, max_length=1500)] = ""
    style: Literal["simple", "sonadump", "changelog"] = "simple"
    # Page de l'app que le bouton ouvre ; jamais une adresse extérieure.
    link: Literal["", "#/stats", "#/exclusives", "#/friends", "#/library", "#/settings"] = ""


class Announcement(AnnouncementIn):
    id: int
    created_at: str


@router.get("", response_model=list[Announcement])
async def list_announcements(deps: ApiDeps = Depends(require_token)) -> list[dict]:
    return await deps.repo.announcements()


@router.post("", response_model=Announcement, status_code=status.HTTP_201_CREATED)
async def publish(payload: AnnouncementIn, deps: ApiDeps = Depends(require_owner)) -> dict:
    return await deps.repo.add_announcement(**payload.model_dump())


@router.delete("/{announcement_id}", status_code=status.HTTP_204_NO_CONTENT, response_model=None)
async def withdraw(announcement_id: int, deps: ApiDeps = Depends(require_owner)) -> None:
    if not await deps.repo.delete_announcement(announcement_id):
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Annonce déjà retirée.")
