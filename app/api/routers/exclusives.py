"""Exclus : titres inédits ajoutés à la main par l'admin, stockés sur Discord.

Lecture pour tout compte accepté ; ajout, modification et suppression
réservés aux administrateurs. Le fichier est servi par `/stream/exclusive/{id}`
(voir stream.py), la pochette par `/exclusives/cover/{id}`.
"""

from __future__ import annotations

import hashlib
import sqlite3
from uuid import UUID

from fastapi import APIRouter, Depends, HTTPException, Query, Request, Response, status
from pydantic import BaseModel, Field

from app.api.auth import get_deps, require_admin, require_owner, require_token
from app.api.state import ApiDeps
from app.providers.base import TrackInfo
from app.services import exclusives
from app.services.discord_storage import StorageError

router = APIRouter(tags=["exclusives"])


def _storage(deps: ApiDeps):
    storage = deps.exclusive_storage
    if storage is None or not storage.enabled:
        raise HTTPException(
            status.HTTP_503_SERVICE_UNAVAILABLE,
            "Exclus non configurés : renseigne DISCORD_STORAGE_WEBHOOK (webhook du salon de stockage).",
        )
    return storage


def cover_url(request: Request, row: dict) -> str:
    """Adresse de la pochette, versionnée : l'image est mise en cache longtemps par l'app et le
    navigateur ; sans `?v=`, une pochette remplacée n'apparaîtrait que le lendemain. La version
    change avec la pochette (elle est tirée de ses morceaux sur Discord)."""
    base = str(request.url_for("exclusive_cover", exclusive_id=row["id"]))
    chunks = row.get("cover_chunks")
    version = hashlib.sha1(chunks.encode()).hexdigest()[:8] if chunks else "0"
    return f"{base}?v={version}"


def track_for(request: Request, row: dict, extras: list[dict] | None = None) -> dict:
    return exclusives.track_dict(row, cover_url(request, row), extras)


def info_for(request: Request, row: dict) -> TrackInfo:
    """La fiche d'un exclu telle que la bibliothèque la garde."""
    t = track_for(request, row)
    return TrackInfo(**{k: t[k] for k in (
        "source", "source_id", "title", "artist", "album", "year", "duration_seconds", "cover_url", "artist_source_id", "track_number")})


async def _tracks(request: Request, deps: ApiDeps, rows: list[dict]) -> list[dict]:
    extras = await deps.repo.exclusive_versions()
    return [track_for(request, r, extras.get(r["id"])) for r in rows]


def _listed(rows: list[dict]) -> list[dict]:
    """Un « titre d'album » ne se montre que dans son album, jamais parmi les exclus."""
    return [r for r in rows if r["kind"] != exclusives.ALBUM_TRACK]


async def _track(request: Request, deps: ApiDeps, exclusive_id: str) -> dict:
    row = await _row(deps, exclusive_id)
    return track_for(request, row, (await deps.repo.exclusive_versions(exclusive_id)).get(exclusive_id))


async def _row(deps: ApiDeps, exclusive_id: str) -> dict:
    row = await deps.repo.exclusive_get(exclusive_id)
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Exclu inconnu.")
    return row


@router.get("/exclusives/status")
async def exclusives_status(deps: ApiDeps = Depends(require_token)) -> dict:
    enabled = bool(deps.exclusive_storage and deps.exclusive_storage.enabled)
    return {"enabled": enabled, "can_add": deps.is_admin and enabled}


@router.get("/exclusives")
async def list_exclusives(request: Request, deps: ApiDeps = Depends(require_token)) -> dict:
    # `album_tracks` : les titres normaux rangés dans un album. Pas des exclus (ni recherche, ni accueil), mais leur
    # artiste a sa place sur la page des exclus.
    rows = await deps.repo.exclusive_list()
    return {"tracks": await _tracks(request, deps, _listed(rows)),
            "album_tracks": await _tracks(request, deps, [r for r in rows if r["kind"] == exclusives.ALBUM_TRACK])}


# -- Artistes privés (voir app/api/privacy.py) ---------------------------------

@router.get("/exclusives/privacy")
async def list_privacy(deps: ApiDeps = Depends(require_owner)) -> dict:
    """Pour le propriétaire : quels artistes sont privés, et pour qui."""
    access = await deps.repo.artist_access()
    return {"artists": [
        {"source": a["source"], "source_id": a["source_id"], "private": True,
         "accounts": [{"uid": x["uid"], "name": x["name"]} for x in access if (x["source"], x["source_id"]) == (a["source"], a["source_id"])]}
        for a in await deps.repo.private_artists()
    ]}


class AllowedAccount(BaseModel):
    uid: UUID
    name: str = Field("", max_length=60)


class PrivacyBody(BaseModel):
    private: bool
    accounts: list[AllowedAccount] = Field(default_factory=list, max_length=200)


@router.put("/exclusives/privacy/{source}/{source_id}")
async def set_privacy(source: str, source_id: str, body: PrivacyBody, deps: ApiDeps = Depends(require_owner)) -> dict:
    """Rend un artiste privé (visible de son propriétaire et des comptes donnés, personne d'autre) ou public."""
    if not any((r["artist_source"], r["artist_source_id"]) == (source, source_id) for r in await deps.repo.exclusive_list(source, source_id, "")):
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Cet artiste n'a pas d'exclu.")
    await deps.repo.artist_privacy_set(source, source_id, body.private, [(str(a.uid).lower(), a.name) for a in body.accounts])
    return {"private": body.private, "accounts": len(body.accounts)}


@router.get("/artists/{source}/{source_id}/exclusives")
async def artist_exclusives(
    request: Request,
    source: str,
    source_id: str,
    name: str = Query("", description="Nom de l'artiste : rattache aussi les exclus saisis sans fiche"),
    deps: ApiDeps = Depends(require_token),
) -> dict:
    rows = await deps.repo.exclusive_list(source, source_id, name)
    return {"tracks": await _tracks(request, deps, _listed(rows)),
            "album_tracks": await _tracks(request, deps, [r for r in rows if r["kind"] == exclusives.ALBUM_TRACK])}


@router.get("/artists/{source}/{source_id}/personas")
async def artist_personas(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Les identités d'un artiste (vide : sa page est la page habituelle)."""
    listed = await deps.repo.persona_list(source, source_id)
    return {"personas": exclusives.known_personas(listed, await deps.repo.exclusive_list(source, source_id, ""))}


class PersonasBody(BaseModel):
    names: list[str]


@router.put("/artists/{source}/{source_id}/personas")
async def set_artist_personas(source: str, source_id: str, body: PersonasBody, deps: ApiDeps = Depends(require_admin)) -> dict:
    """Fixe les identités d'un artiste, dans l'ordre de la page ; liste vide : retour à la page habituelle."""
    names, seen = [], set()
    for raw in body.names:
        name = raw.strip()
        if name and name.casefold() not in seen:
            seen.add(name.casefold())
            names.append(name[:100])
    await deps.repo.persona_set(source, source_id, names)
    return {"personas": names}


@router.get("/artists/{source}/{source_id}/discography")
async def artist_discography(
    request: Request, source: str, source_id: str, deps: ApiDeps = Depends(require_token)
) -> dict:
    """La discographie d'un artiste à identités : ses sorties (albums et singles), par identité."""
    rows = await deps.repo.exclusive_list(source, source_id, "")
    personas = exclusives.known_personas(await deps.repo.persona_list(source, source_id), rows)
    tracks = await _tracks(request, deps, rows)
    return {"personas": personas, "releases": exclusives.build_releases(personas, tracks, rows)}


@router.get("/exclusives/cover/{exclusive_id}", name="exclusive_cover")
async def exclusive_cover(exclusive_id: str, deps: ApiDeps = Depends(get_deps)) -> Response:
    """Pochette. Sans jeton (une balise <img> n'en envoie pas) ; l'identifiant
    est aléatoire. Sans pochette, une vignette neutre."""
    row = await deps.repo.exclusive_get(exclusive_id)
    if row is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Exclu inconnu.")
    cover = None
    if deps.exclusive_storage and deps.exclusive_storage.enabled:
        try:
            cover = await exclusives.read_cover(deps.exclusive_storage, row)
        except StorageError:
            cover = None
    if cover is not None:
        return Response(cover[0], media_type=cover[1], headers={"Cache-Control": "public, max-age=86400"})
    initial = (row["title"][:1] or "?").upper().replace("&", "").replace("<", "")
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 300"><rect width="300" height="300" fill="#16141c"/>'
        f'<text x="150" y="190" font-family="sans-serif" font-size="140" font-weight="700" text-anchor="middle" fill="#7c6cf0">{initial}</text></svg>'
    )
    return Response(svg, media_type="image/svg+xml", headers={"Cache-Control": "public, max-age=3600"})


@router.post("/exclusives", status_code=status.HTTP_201_CREATED)
async def add_exclusive(
    request: Request,
    title: str = Query(..., min_length=1, max_length=200),
    artist: str = Query(..., min_length=1, max_length=200),
    artist_source: str | None = Query(None, max_length=40),
    artist_source_id: str | None = Query(None, max_length=120),
    year: str | None = Query(None, max_length=4),
    kind: str = Query("exclu"),
    filename: str = Query("", max_length=300),
    persona: str | None = Query(None, max_length=100, description="Identité de l'artiste (page discographie)"),
    album: str | None = Query(None, max_length=200),
    album_kind: str | None = Query(None, description="album, ep ou single"),
    track_number: int | None = Query(None, ge=1, le=999),
    release_order: int | None = Query(None, ge=0, le=9999, description="Rang de la sortie dans la discographie"),
    deps: ApiDeps = Depends(require_admin),
) -> dict:
    """Ajoute un exclu : le corps de la requête EST le fichier audio (envoyé
    tel quel, jamais lu en entier en mémoire)."""
    storage = _storage(deps)
    suffix = exclusives.audio_suffix(filename, request.headers.get("content-type"))
    if not suffix:
        raise HTTPException(status.HTTP_415_UNSUPPORTED_MEDIA_TYPE, "Format audio non reconnu (MP3, FLAC, M4A, WAV…).")
    try:
        path, size = await exclusives.spool(request.stream(), suffix, exclusives.MAX_AUDIO_BYTES)
    except ValueError as exc:
        raise HTTPException(status.HTTP_413_REQUEST_ENTITY_TOO_LARGE, str(exc)) from exc
    try:
        if size == 0:
            raise HTTPException(status.HTTP_400_BAD_REQUEST, "Fichier vide.")
        row = await exclusives.add(
            storage, deps.repo, path, size, filename, request.headers.get("content-type"),
            title=title.strip(), artist=artist.strip(), artist_source=artist_source, artist_source_id=artist_source_id,
            year=year, kind=kind, persona=(persona or "").strip() or None, album=(album or "").strip() or None,
            album_kind=album_kind, track_number=track_number, release_order=release_order,
        )
    except sqlite3.IntegrityError as exc:
        # Un titre n'existe qu'une fois par identité et par album : le fichier envoyé n'est pas gardé.
        raise HTTPException(status.HTTP_409_CONFLICT, "Ce titre existe déjà dans cette sortie.") from exc
    except StorageError as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, f"Stockage Discord : {exc}") from exc
    finally:
        path.unlink(missing_ok=True)
    return track_for(request, row)


@router.get("/exclusives/{exclusive_id}/versions")
async def list_versions(exclusive_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Les fichiers d'un exclu et leur qualité (le menu « Qualité » du lecteur)."""
    row = await _row(deps, exclusive_id)
    found = exclusives.versions_of(row, (await deps.repo.exclusive_versions(exclusive_id)).get(exclusive_id))
    return {"versions": [
        {"id": v["version_id"], "label": v["label"], "lossless": bool(v.get("lossless")), "size": v["size"],
         "main": v["version_id"] == exclusives.MAIN} for v in found
    ]}


@router.post("/exclusives/{exclusive_id}/versions", status_code=status.HTTP_201_CREATED)
async def add_version(
    request: Request, exclusive_id: str, filename: str = Query("", max_length=300), deps: ApiDeps = Depends(require_admin)
) -> dict:
    """Ajoute une autre version du titre (ex. le FLAC d'un exclu en MP3) : le corps est le fichier."""
    storage = _storage(deps)
    await _row(deps, exclusive_id)
    suffix = exclusives.audio_suffix(filename, request.headers.get("content-type"))
    if not suffix:
        raise HTTPException(status.HTTP_415_UNSUPPORTED_MEDIA_TYPE, "Format audio non reconnu (MP3, FLAC, M4A, WAV…).")
    try:
        path, size = await exclusives.spool(request.stream(), suffix, exclusives.MAX_AUDIO_BYTES)
    except ValueError as exc:
        raise HTTPException(status.HTTP_413_REQUEST_ENTITY_TOO_LARGE, str(exc)) from exc
    try:
        if size == 0:
            raise HTTPException(status.HTTP_400_BAD_REQUEST, "Fichier vide.")
        await exclusives.add_version(storage, deps.repo, exclusive_id, path, size, filename, request.headers.get("content-type"))
    except StorageError as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, f"Stockage Discord : {exc}") from exc
    finally:
        path.unlink(missing_ok=True)
    return await _track(request, deps, exclusive_id)


@router.delete("/exclusives/{exclusive_id}/versions/{version_id}")
async def delete_version(request: Request, exclusive_id: str, version_id: str, deps: ApiDeps = Depends(require_admin)) -> dict:
    """Retire une version ajoutée (le fichier d'origine ne se supprime qu'avec l'exclu)."""
    await _row(deps, exclusive_id)
    extras = (await deps.repo.exclusive_versions(exclusive_id)).get(exclusive_id, [])
    target = next((e for e in extras if e["id"] == version_id), None)
    if target is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Version inconnue (le fichier d'origine ne se retire pas).")
    await deps.repo.exclusive_version_delete(exclusive_id, version_id)
    if deps.exclusive_storage is not None:
        await deps.exclusive_storage.delete(exclusives.chunks_of(target["chunks"]))
    for leftover in deps.settings.exclusives_cache_dir.glob(f"{exclusive_id}_{version_id}*"):
        leftover.unlink(missing_ok=True)
    return await _track(request, deps, exclusive_id)


@router.post("/exclusives/{exclusive_id}/cover")
async def set_cover(request: Request, exclusive_id: str, deps: ApiDeps = Depends(require_admin)) -> dict:
    """Remplace la pochette (le corps est l'image)."""
    storage = _storage(deps)
    row = await _row(deps, exclusive_id)
    mime = (request.headers.get("content-type") or "").split(";")[0].strip()
    if mime not in ("image/jpeg", "image/png", "image/webp"):
        raise HTTPException(status.HTTP_415_UNSUPPORTED_MEDIA_TYPE, "Pochette : JPEG, PNG ou WebP.")
    data = await request.body()
    if not data or len(data) > exclusives.MAX_COVER_BYTES:
        raise HTTPException(status.HTTP_413_REQUEST_ENTITY_TOO_LARGE, "Pochette vide ou supérieure à 8 Mo.")
    try:
        chunks, cover_mime = await exclusives.store_cover(storage, data, mime)
    except StorageError as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, f"Stockage Discord : {exc}") from exc
    await deps.repo.exclusive_update(exclusive_id, {"cover_chunks": chunks, "cover_mime": cover_mime})
    await storage.delete(exclusives.chunks_of(row.get("cover_chunks")))
    return await _track(request, deps, exclusive_id)


class ExclusivePatch(BaseModel):
    title: str | None = None
    artist: str | None = None
    artist_source: str | None = None
    artist_source_id: str | None = None
    year: str | None = None
    kind: str | None = None
    persona: str | None = None
    album: str | None = None
    album_kind: str | None = None
    track_number: int | None = None
    release_order: int | None = None


@router.patch("/exclusives/{exclusive_id}")
async def edit_exclusive(
    request: Request, exclusive_id: str, body: ExclusivePatch, deps: ApiDeps = Depends(require_admin)
) -> dict:
    await _row(deps, exclusive_id)
    fields = body.model_dump(exclude_unset=True)
    if "year" in fields:
        fields["year"] = exclusives.clean_year(fields["year"])
    if fields.get("kind") not in (None, *exclusives.KINDS):
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "Type inconnu (exclu, inedit ou titre).")
    for key in ("title", "artist"):
        if key in fields and not (fields[key] or "").strip():
            raise HTTPException(status.HTTP_400_BAD_REQUEST, "Titre et artiste ne peuvent pas être vides.")
    # Titre, artiste et type ne s'effacent pas ; la fiche artiste et l'année, si.
    keep = {k: v for k, v in fields.items() if v is not None or k in (
        "artist_source", "artist_source_id", "year", "persona", "album", "album_kind", "track_number", "release_order")}
    try:
        await deps.repo.exclusive_update(exclusive_id, keep)
    except sqlite3.IntegrityError as exc:
        raise HTTPException(status.HTTP_409_CONFLICT, "Ce titre existe déjà dans cette sortie.") from exc
    return await _track(request, deps, exclusive_id)


@router.delete("/exclusives/{exclusive_id}", status_code=status.HTTP_204_NO_CONTENT)
async def delete_exclusive(exclusive_id: str, deps: ApiDeps = Depends(require_admin)) -> Response:
    row = await _row(deps, exclusive_id)
    storage = deps.exclusive_storage
    if storage is None:
        raise HTTPException(status.HTTP_503_SERVICE_UNAVAILABLE, "Stockage indisponible.")
    await exclusives.remove(storage, deps.repo, deps.settings.exclusives_cache_dir, row)
    return Response(status_code=status.HTTP_204_NO_CONTENT)
