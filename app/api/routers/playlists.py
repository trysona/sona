"""Playlists de l'utilisateur : création, ajout / retrait / réordonnancement
de morceaux, et import depuis Deezer, Spotify, Apple Music, YouTube (Music)
ou SoundCloud — avec son rapport titre par titre, ses corrections et sa
resynchronisation.

Préfixe `/me/playlists` : `/playlists/{source}/{id}` (catalogue) désigne
déjà les playlists publiques des plateformes.
"""

from __future__ import annotations

import logging

from fastapi import APIRouter, Depends, HTTPException, Query, Request, Response, status

from app.api import limits
from app.api.auth import get_deps, require_token, is_owner
from app.api.routers import stream
from app.api.routers.exclusives import track_for as exclusive_track
from app.api.schemas import (
    ExclusiveTrack,
    ImportFixIn,
    ImportItemOut,
    ImportReportOut,
    PlaylistAddTracks,
    PlaylistCreate,
    PlaylistDetailOut,
    PlaylistEntryOut,
    PlaylistImportRequest,
    PlaylistImportTracksRequest,
    PlaylistOut,
    PlaylistReorder,
    PlaylistUpdate,
    Track,
)
from app.api.state import ApiDeps
from app.db.repository import PLAYLIST_VISIBILITIES, Playlist
from app.providers.base import TrackInfo
from app.services import exclusives, playlist_covers, playlist_import, social
from app.services.discord_storage import StorageError
from app.services.resolver import ResolutionError, source_from_url

logger = logging.getLogger(__name__)
router = APIRouter(prefix="/me/playlists", tags=["playlists"])

KNOWN_SOURCES = {"deezer", "apple", "spotify", "youtube", "soundcloud", "upload", "exclusive"}


async def _owned(deps: ApiDeps, playlist_id: int) -> Playlist:
    """Playlist du compte appelant (renommer, supprimer, partager...)."""
    playlist = await deps.repo.playlist_get(deps.user_id, playlist_id)
    if playlist is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Playlist introuvable.")
    return playlist


async def _accessible(deps: ApiDeps, playlist_id: int, *, edit: bool = False) -> Playlist:
    """Playlist lisible (à soi, ou partagée par un ami), ou modifiable (à
    soi, ou « à plusieurs » d'un ami) quand `edit`."""
    playlist = await deps.repo.playlist_by_id(playlist_id)
    if playlist is None:
        # Import raté, playlist retirée : l'app qui la suivait apprend pourquoi.
        raise HTTPException(status.HTTP_404_NOT_FOUND, playlist_import.given_up(playlist_id) or "Playlist introuvable.")
    if playlist.user_id == deps.user_id:
        return playlist
    allowed = ("collaborative",) if edit else ("friends", "collaborative")
    if playlist.visibility not in allowed or playlist.user_id not in await social.playlist_owners(deps):
        # Même réponse qu'une playlist inexistante : rien ne fuit.
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Playlist introuvable.")
    return playlist


async def _owner_name(deps: ApiDeps, playlist: Playlist) -> str | None:
    if playlist.user_id == deps.user_id:
        return None
    owner = await deps.repo.account_by_user_id(playlist.user_id)
    return (owner.display_name or owner.lastfm_username) if owner else None


async def _out(deps: ApiDeps, playlist: Playlist) -> PlaylistOut:
    return PlaylistOut.from_playlist(playlist, deps.user_id, await _owner_name(deps, playlist))


def _check_tracks(tracks: list[Track]) -> None:
    unknown = {t.source for t in tracks} - KNOWN_SOURCES
    if unknown:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, f"Source inconnue : {', '.join(sorted(unknown))}")


async def _check_own_files(deps: ApiDeps, tracks: list[Track]) -> None:
    """On ne met dans une playlist que SES fichiers (les autres ne pourraient pas les écouter). Les exclus, eux,
    s'écoutent par tous les comptes : il suffit qu'ils existent."""
    for track in tracks:
        if track.source == exclusives.SOURCE and await deps.repo.exclusive_get(track.source_id) is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "Exclu inconnu.")
        if track.source == "upload" and await deps.repo.upload_get(deps.user_id, track.source_id) is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "Fichier introuvable.")


async def _entries(request: Request, deps: ApiDeps, playlist_id: int) -> list[PlaylistEntryOut]:
    """Un exclu garde sa fiche complète (étiquette, qualité, identité, pochette du jour) ; les autres titres, ce que
    la playlist a noté."""
    entries = await deps.repo.playlist_tracks(playlist_id)
    wanted = {e.track.source_id for e in entries if e.track.source == exclusives.SOURCE}
    known: dict[str, ExclusiveTrack] = {}
    if wanted:
        extras = await deps.repo.exclusive_versions()
        known = {r["id"]: ExclusiveTrack(**exclusive_track(request, r, extras.get(r["id"])))
                 for r in await deps.repo.exclusive_list() if r["id"] in wanted}
    return [
        PlaylistEntryOut(entry_id=e.entry_id, track=known[e.track.source_id])
        if e.track.source == exclusives.SOURCE and e.track.source_id in known else PlaylistEntryOut.from_entry(e)
        for e in entries
    ]


async def _detail(request: Request, deps: ApiDeps, playlist_id: int) -> PlaylistDetailOut:
    playlist = await _accessible(deps, playlist_id)
    return PlaylistDetailOut(**(await _out(deps, playlist)).model_dump(), entries=await _entries(request, deps, playlist_id))


@router.get("", response_model=list[PlaylistOut])
async def list_playlists(deps: ApiDeps = Depends(require_token)) -> list[PlaylistOut]:
    playlists = await deps.repo.playlist_list(deps.user_id, include_collaborative=True)
    if any(p.user_id != deps.user_id for p in playlists):  # « à plusieurs » : entre amis seulement
        friends = await social.playlist_owners(deps)
        playlists = [p for p in playlists if p.user_id == deps.user_id or p.user_id in friends]
    return [await _out(deps, p) for p in playlists]


@router.post("", response_model=PlaylistDetailOut, status_code=status.HTTP_201_CREATED)
async def create_playlist(request: Request, payload: PlaylistCreate, deps: ApiDeps = Depends(require_token)) -> PlaylistDetailOut:
    _check_tracks(payload.tracks)
    await _check_own_files(deps, payload.tracks)
    playlist_id = await deps.repo.playlist_create(
        deps.user_id, payload.name.strip() or "Nouvelle playlist", payload.description
    )
    await deps.repo.playlist_add_tracks(playlist_id, [t.to_info() for t in payload.tracks])
    return await _detail(request, deps, playlist_id)


@router.post("/import", response_model=PlaylistOut, status_code=status.HTTP_202_ACCEPTED)
async def import_playlist(payload: PlaylistImportRequest, deps: ApiDeps = Depends(limits.heavy("import", 6))) -> PlaylistOut:
    """Lance l'import en tâche de fond ; l'app suit ensuite la playlist
    (`import_status`, `import_done` / `import_total`) jusqu'à « done »."""
    try:
        playlist_id = await playlist_import.start_import(deps, deps.user_id, payload.url, payload.name, payload.playlist_id)
    except playlist_import.PlaylistImportError as exc:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, str(exc)) from exc
    return await _out(deps, await _owned(deps, playlist_id))


@router.post("/{playlist_id}/reimport", response_model=PlaylistOut, status_code=status.HTTP_202_ACCEPTED)
@router.post("/{playlist_id}/sync", response_model=PlaylistOut, status_code=status.HTTP_202_ACCEPTED)
async def reimport_playlist(playlist_id: int, deps: ApiDeps = Depends(limits.heavy("import", 6))) -> PlaylistOut:
    """Resynchronise une playlist importée : relit la playlist d'origine et
    ajoute les titres apparus depuis (les corrections et l'ordre sont
    gardés). Se fait aussi tout seul, une fois par jour."""
    playlist = await _owned(deps, playlist_id)
    try:
        await playlist_import.start_reimport(deps, playlist)
    except playlist_import.PlaylistImportError as exc:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, str(exc)) from exc
    return await _out(deps, await _owned(deps, playlist_id))


@router.get("/{playlist_id}/import", response_model=ImportReportOut)
async def import_report(
    playlist_id: int,
    status_filter: str | None = Query(None, alias="status", description="found, uncertain ou missing"),
    deps: ApiDeps = Depends(require_token),
) -> ImportReportOut:
    """Rapport d'import titre par titre : trouvés, à vérifier, introuvables."""
    playlist = await _owned(deps, playlist_id)
    counts = await deps.repo.import_counts(playlist_id)
    items = await deps.repo.import_items(playlist_id, status_filter)
    return ImportReportOut(
        playlist=await _out(deps, playlist),
        counts={key: counts.get(key, 0) for key in ("found", "uncertain", "missing")},
        items=[ImportItemOut.from_item(i) for i in items],
    )


@router.post("/{playlist_id}/import/{item_id}", response_model=ImportItemOut)
async def fix_import_item(
    playlist_id: int, item_id: int, payload: ImportFixIn, deps: ApiDeps = Depends(require_token)
) -> ImportItemOut:
    """Corrige un titre importé : le valider, le retirer, en choisir un autre
    dans la recherche, ou coller un lien YouTube / SoundCloud."""
    playlist = await _owned(deps, playlist_id)
    try:
        if payload.action == "replace":
            if payload.track is None:
                raise playlist_import.PlaylistImportError("Choisis le titre à mettre à la place.")
            _check_tracks([payload.track])
            await _check_own_files(deps, [payload.track])
            item = await playlist_import.fix_item(deps, playlist, item_id, "replace", payload.track.to_info())
        elif payload.action == "link":
            item = await _fix_with_link(deps, playlist, item_id, (payload.url or "").strip())
        elif payload.action in ("accept", "remove"):
            item = await playlist_import.fix_item(deps, playlist, item_id, payload.action)
        else:
            raise playlist_import.PlaylistImportError("Correction inconnue (accept, remove, replace ou link).")
    except playlist_import.PlaylistImportError as exc:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, str(exc)) from exc
    return ImportItemOut.from_item(item)


async def _fix_with_link(deps: ApiDeps, playlist: Playlist, item_id: int, url: str):
    """Lien YouTube / SoundCloud collé pour un titre importé. Pour le propriétaire,
    sur un titre du catalogue : le lien devient la source audio du titre
    (comme « Choisir la source » du diagnostic), pour tout le monde — la
    fiche, les paroles et la radio restent. Sinon : le titre du lien prend
    sa place dans la playlist."""
    item = await deps.repo.import_item(playlist.id, item_id)
    if item is None:
        raise playlist_import.PlaylistImportError("Ce titre n'est pas dans le rapport d'import.")
    matched = item.matched
    if is_owner(deps) and matched is not None and matched.source not in ("youtube", "soundcloud"):
        try:
            video_id = await source_from_url(url)
        except ResolutionError as exc:
            raise playlist_import.PlaylistImportError(str(exc)) from exc
        await deps.repo.unreject_source(matched.source, matched.source_id, video_id)
        await deps.repo.stream_source_set(matched.source, matched.source_id, video_id)
        stream.forget_track_failures(matched.source, matched.source_id)
        stream.allow_source(matched.source, matched.source_id, video_id)
        logger.info("Source %s choisie à l'import pour %s", video_id, matched.uid)
        return await playlist_import.fix_item(deps, playlist, item_id, "accept")
    track = await playlist_import.track_from_link(url)
    return await playlist_import.fix_item(deps, playlist, item_id, "replace", track)


@router.post("/import-tracks", response_model=PlaylistOut, status_code=status.HTTP_202_ACCEPTED)
async def import_tracks(payload: PlaylistImportTracksRequest, deps: ApiDeps = Depends(limits.heavy("import", 6))) -> PlaylistOut:
    """Playlist lue par l'app dans la bibliothèque Musique de l'iPhone — la
    liste complète, là où la page publique d'Apple Music s'arrête à 300."""
    tracks = [
        TrackInfo(
            source="apple", source_id=(t.apple_id or "").strip() if (t.apple_id or "").strip().isdigit() else "",
            title=t.title, artist=t.artist, album=t.album, year=None,
            duration_seconds=t.duration_seconds, cover_url=None,
        )
        for t in payload.tracks
    ]
    try:
        playlist_id = await playlist_import.start_import_from_tracks(
            deps, deps.user_id, payload.name.strip(), tracks,
            playlist_id=payload.playlist_id, apple_playlist_id=payload.apple_playlist_id,
        )
    except playlist_import.PlaylistImportError as exc:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, str(exc)) from exc
    return await _out(deps, await _owned(deps, playlist_id))


@router.get("/{playlist_id}", response_model=PlaylistDetailOut)
async def get_playlist(request: Request, playlist_id: int, deps: ApiDeps = Depends(require_token)) -> PlaylistDetailOut:
    return await _detail(request, deps, playlist_id)


@router.patch("/{playlist_id}", response_model=PlaylistOut)
async def update_playlist(
    playlist_id: int, payload: PlaylistUpdate, deps: ApiDeps = Depends(require_token)
) -> PlaylistOut:
    await _owned(deps, playlist_id)
    fields = payload.model_dump(exclude_unset=True)
    if "name" in fields:
        fields["name"] = (fields["name"] or "").strip() or "Nouvelle playlist"
    if "visibility" in fields and fields["visibility"] not in PLAYLIST_VISIBILITIES:
        raise HTTPException(
            status.HTTP_400_BAD_REQUEST, f"Visibilité inconnue (attendu : {', '.join(PLAYLIST_VISIBILITIES)})"
        )
    fields = {k: v for k, v in fields.items() if v is not None or k == "description"}
    if fields:
        await deps.repo.playlist_update(playlist_id, **fields)
    return await _out(deps, await _owned(deps, playlist_id))


@router.delete("/{playlist_id}", status_code=status.HTTP_204_NO_CONTENT, response_model=None)
async def delete_playlist(playlist_id: int, deps: ApiDeps = Depends(require_token)) -> None:
    playlist = await _owned(deps, playlist_id)
    await deps.repo.playlist_delete(deps.user_id, playlist_id)
    await playlist_covers.remove(deps, playlist.custom_cover)


@router.put("/{playlist_id}/cover", response_model=PlaylistOut)
async def set_cover(
    playlist_id: int, request: Request, deps: ApiDeps = Depends(limits.heavy("cover", 30))
) -> PlaylistOut:
    """Le corps de la requête est l'image elle-même."""
    playlist = await _owned(deps, playlist_id)
    if playlist_covers.storage_of(deps) is None:
        raise HTTPException(status.HTTP_503_SERVICE_UNAVAILABLE, "Drivecord n'est pas configuré sur le serveur.")
    data = bytearray()
    async for chunk in request.stream():
        data += chunk
        if len(data) > playlist_covers.MAX_BYTES:
            raise HTTPException(status.HTTP_413_REQUEST_ENTITY_TOO_LARGE, "Image trop lourde (8 Mo maximum).")
    try:
        token, record = await playlist_covers.save(deps, bytes(data))
    except playlist_covers.CoverError as exc:
        raise HTTPException(status.HTTP_415_UNSUPPORTED_MEDIA_TYPE, str(exc)) from exc
    except StorageError as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, "Drivecord n'a pas pris l'image : réessaie.") from exc
    url = f"{str(request.base_url).rstrip('/')}/me/playlists/cover/{playlist_id}?k={token}"
    await deps.repo.playlist_update(playlist_id, cover_url=url, custom_cover=record)
    await playlist_covers.remove(deps, playlist.custom_cover)
    return await _out(deps, await _owned(deps, playlist_id))


@router.delete("/{playlist_id}/cover", response_model=PlaylistOut)
async def remove_cover(playlist_id: int, deps: ApiDeps = Depends(require_token)) -> PlaylistOut:
    playlist = await _owned(deps, playlist_id)
    if playlist.custom_cover:
        await deps.repo.playlist_update(playlist_id, cover_url=None, custom_cover=None)
        await playlist_covers.remove(deps, playlist.custom_cover)
    return await _out(deps, await _owned(deps, playlist_id))


@router.get("/cover/{playlist_id}")
async def get_cover(playlist_id: int, k: str = Query(..., max_length=64), deps: ApiDeps = Depends(get_deps)) -> Response:
    """Sans jeton (une balise <img> n'en envoie pas) : le secret `k` en tient lieu."""
    playlist = await deps.repo.playlist_by_id(playlist_id)
    data = None
    if playlist is not None and playlist.custom_cover:
        try:
            data = await playlist_covers.read(deps, playlist.custom_cover, k)
        except StorageError:
            data = None
    if data is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Image introuvable.")
    return Response(data, media_type="image/jpeg", headers={
        "Cache-Control": "public, max-age=31536000, immutable", "X-Content-Type-Options": "nosniff",
    })


@router.post("/{playlist_id}/tracks", response_model=PlaylistDetailOut)
async def add_tracks(
    request: Request, playlist_id: int, payload: PlaylistAddTracks, deps: ApiDeps = Depends(require_token)
) -> PlaylistDetailOut:
    await _accessible(deps, playlist_id, edit=True)
    _check_tracks(payload.tracks)
    await _check_own_files(deps, payload.tracks)
    await deps.repo.playlist_add_tracks(playlist_id, [t.to_info() for t in payload.tracks])
    return await _detail(request, deps, playlist_id)


@router.delete("/{playlist_id}/tracks/{entry_id}", response_model=PlaylistDetailOut)
async def remove_track(
    request: Request, playlist_id: int, entry_id: int, deps: ApiDeps = Depends(require_token)
) -> PlaylistDetailOut:
    await _accessible(deps, playlist_id, edit=True)
    await deps.repo.playlist_remove_entry(playlist_id, entry_id)
    return await _detail(request, deps, playlist_id)


@router.put("/{playlist_id}/order", response_model=PlaylistDetailOut)
async def reorder_tracks(
    request: Request, playlist_id: int, payload: PlaylistReorder, deps: ApiDeps = Depends(require_token)
) -> PlaylistDetailOut:
    await _accessible(deps, playlist_id, edit=True)
    await deps.repo.playlist_reorder(playlist_id, payload.entry_ids)
    return await _detail(request, deps, playlist_id)
