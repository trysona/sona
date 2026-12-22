from __future__ import annotations

from typing import Literal

from fastapi import APIRouter, Depends, HTTPException, Query, Request, status
from fastapi.responses import FileResponse

from app.api.auth import require_token
from app.api.schemas import Album, Artist, Track
from app.api.routers.exclusives import track_for as exclusive_track
from app.api.state import ApiDeps
from app.services import lookup
from app.providers.base import AlbumInfo, TrackInfo
from app.providers.deezer import DeezerError
from app.services import album_versions, apple_motion, artist_bio, artist_search, credits, djradio, exclusives, upcoming

router = APIRouter(tags=["catalog"])


async def _handle(coro):
    try:
        return await coro
    except lookup.UnknownSourceError as exc:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, f"Source inconnue : {exc}") from exc
    except lookup.ProviderErrors as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, str(exc)) from exc


@router.get("/tracks/{source}/{source_id}", response_model=Track)
async def get_track(request: Request, source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> Track:
    if source == "exclusive":
        row = await deps.repo.exclusive_get(source_id)
        if row is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "Exclu inconnu.")
        return exclusive_track(request, row)
    track = await _handle(lookup.get_track(deps, source, source_id))
    await deps.repo.history_add(deps.user_id, track)
    # Titre de la bibliothèque ajouté avant qu'on garde les fiches : complété
    # une fois pour toutes, la bibliothèque n'aura plus à le redemander.
    await deps.repo.library_fill_track(deps.user_id, track)
    return Track.from_info(track)


@router.get("/tracks/{source}/{source_id}/credits")
async def get_track_credits(
    source: str,
    source_id: str,
    details: bool = Query(True, description="Label, genres, compositeurs, producteurs… (plus lent)"),
    deps: ApiDeps = Depends(require_token),
) -> dict:
    """Crédits d'un titre (artistes, label, compositeurs…). Contrairement à
    `/tracks/...`, ne touche pas à l'historique : l'app l'appelle à chaque
    changement de titre."""
    if source == "exclusive":
        row = await deps.repo.exclusive_get(source_id)
        if row is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "Exclu inconnu.")
        return {
            "artists": [{"name": row["artist"], "source_id": row["artist_source_id"], "role": "main"}],
            "credits": [], "album": None, "label": None, "release_date": row["year"], "genres": [],
            "isrc": None, "disc_number": None, "track_number": None, "duration_seconds": row["duration_seconds"],
        }
    return await _handle(credits.build(deps, source, source_id, details))


@router.get("/albums/{source}/{source_id}", response_model=None)
async def get_album(request: Request, source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    album = await _handle(lookup.get_album(deps, source, source_id))
    # Pochette (et titres, pour un album annoncé) qui manquent : Apple Music.
    await upcoming.enrich_albums([album])
    await deps.repo.history_add(deps.user_id, album)
    out = Album.from_info(album).model_dump()
    if out["artist_source_id"]:
        rows = await deps.repo.exclusive_list(source, out["artist_source_id"], "")
        exclusives.add_to_album(out, rows, lambda row: exclusive_track(request, row))
    return out


@router.get("/albums/{source}/{source_id}/motion")
async def get_album_motion(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Pochette animée d'Apple Music (flux HLS muet) ; 404 s'il n'y en a pas."""
    album = await _handle(lookup.get_album(deps, source, source_id))
    motion = await apple_motion.album_motion(album.title, album.artist)
    if motion is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de pochette animée pour cet album.")
    return motion


@router.get("/albums/{source}/{source_id}/motion/{kind}.mp4")
async def get_album_motion_file(
    source: str, source_id: str, kind: Literal["tall", "square"], deps: ApiDeps = Depends(require_token)
) -> FileResponse:
    """La pochette animée en MP4 (3:4 ou 1:1), pour l'écran verrouillé d'iOS 26."""
    album = await _handle(lookup.get_album(deps, source, source_id))
    motion = await apple_motion.album_motion(album.title, album.artist)
    video = (motion or {}).get(kind)
    if not video:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de pochette animée pour cet album.")
    path = await apple_motion.mp4_for(video, deps.settings.downloads_dir.parent / "motion", deps.settings.ffmpeg_path)
    if path is None:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, "Conversion de la pochette animée impossible.")
    return FileResponse(path, media_type="video/mp4")


@router.get("/playlists/{source}/{source_id}", response_model=Album)
async def get_playlist(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> Album:
    playlist = await _handle(lookup.get_playlist(deps, source, source_id))
    return Album.from_info(playlist)


@router.get("/artists/{source}/{source_id}", response_model=Artist)
async def get_artist(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> Artist:
    artist = await _handle(lookup.get_artist(deps, source, source_id))
    return Artist.from_info(artist)


@router.get("/artists/{source}/{source_id}/top-tracks", response_model=list[Track])
async def get_artist_top_tracks(
    source: str, source_id: str, deps: ApiDeps = Depends(require_token)
) -> list[Track]:
    tracks = await _handle(lookup.get_artist_top_tracks(deps, source, source_id))
    return [Track.from_info(t) for t in tracks]


@router.get("/artists/{source}/{source_id}/bio")
async def get_artist_bio(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Biographie (Wikipédia) ; 404 quand aucune page de musicien n'est trouvée."""
    artist = await _handle(lookup.get_artist(deps, source, source_id))
    bio = await artist_bio.get_bio(artist.name)
    if bio is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Pas de biographie pour cet artiste.")
    return bio


@router.get("/artists/{source}/{source_id}/motion")
async def get_artist_motion(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> dict:
    """Portrait animé d'Apple Music (flux HLS muet) ; 404 s'il n'y en a pas."""
    artist = await _handle(lookup.get_artist(deps, source, source_id))
    motion = await apple_motion.artist_motion(artist.name)
    if motion is None:
        raise HTTPException(status.HTTP_404_NOT_FOUND, "Ni vidéo ni logo pour cet artiste.")
    return motion


@router.get("/artists/{source}/{source_id}/related", response_model=list[Artist])
async def get_related_artists(
    source: str, source_id: str, deps: ApiDeps = Depends(require_token)
) -> list[Artist]:
    artists = await _handle(lookup.get_related_artists(deps, source, source_id))
    return [Artist.from_info(a) for a in artists]


@router.get("/artists/{source}/{source_id}/radio", response_model=list[Track])
async def get_artist_radio(
    source: str, source_id: str, deps: ApiDeps = Depends(require_token)
) -> list[Track]:
    tracks = await _handle(lookup.get_artist_radio(deps, source, source_id))
    return [Track.from_info(t) for t in tracks]


async def _discography(deps: ApiDeps, source: str, source_id: str) -> tuple[list[AlbumInfo], list[AlbumInfo]]:
    """Albums et singles d'un artiste. YouTube Music n'en a pas d'exploitables :
    sa fiche « Grand Theft Auto VI » restait vide alors que Deezer, sous le même
    nom, a l'album. On y prend alors la discographie de l'homonyme exact."""
    albums, singles = await lookup.get_artist_albums(deps, source, source_id)
    if source != "youtube" or albums or singles:
        return albums, singles
    try:
        name = (await lookup.get_artist(deps, source, source_id)).name
        twin = artist_search.exact_homonym(name, await deps.deezer.search_artists(name, limit=5))
        if twin is not None:
            return await lookup.get_artist_albums(deps, twin.source, twin.source_id)
    except (lookup.ProviderErrors, DeezerError):
        pass
    return albums, singles


@router.get("/artists/{source}/{source_id}/albums")
async def get_artist_albums(
    source: str, source_id: str, deps: ApiDeps = Depends(require_token)
) -> dict[str, list[Album]]:
    """Albums et singles, du plus récent au plus ancien, une seule édition de
    chaque ; les éditions écartées (deluxe, remasterisé…) vont dans
    `other_versions`. Les sorties annoncées (pas encore parues) restent dans ces
    listes (une app plus ancienne ne connaît pas la clé `upcoming` : elle les
    perdrait) et sont en plus rappelées dans `upcoming`, de la plus proche à la
    plus lointaine — l'app récente les montre à part, avec leur compte à rebours."""
    albums, singles = await _handle(_discography(deps, source, source_id))
    ahead, _ = upcoming.split_upcoming(albums + singles)
    # Pochettes manquantes (annoncé, ou jamais fournie) : Apple Music en secours.
    bare = [a for a in albums + singles if not a.cover_url and all(a is not x for x in ahead)]
    await upcoming.enrich_albums(ahead + bare[:upcoming.MAX_COVER_LOOKUPS])
    main_albums, other_albums = album_versions.split_versions(albums)
    main_singles, other_singles = album_versions.split_versions(singles)
    return {
        "upcoming": [Album.from_info(a) for a in ahead],
        "albums": [Album.from_info(a) for a in main_albums],
        "singles": [Album.from_info(a) for a in main_singles],
        "other_versions": [Album.from_info(a) for a in album_versions.newest_first(other_albums + other_singles)],
    }


@router.get("/albums/{source}/{source_id}/versions", response_model=list[Album])
async def get_album_versions(source: str, source_id: str, deps: ApiDeps = Depends(require_token)) -> list[Album]:
    """Autres éditions d'un album (« Autres versions » en bas de sa page)."""
    album = await _handle(lookup.get_album(deps, source, source_id))
    if not album.artist_source_id:
        return []
    albums, singles = await _handle(lookup.get_artist_albums(deps, source, album.artist_source_id))
    return [Album.from_info(a) for a in album_versions.siblings(album, albums + singles)]


@router.get("/djradio/{source}/{source_id}", response_model=list[Track])
async def dj_radio(
    source: str,
    source_id: str,
    title: str = Query(..., min_length=1),
    artist: str = Query(..., min_length=1),
    exclude: str = Query("", description="Identifiants déjà joués, séparés par des virgules"),
    deps: ApiDeps = Depends(require_token),
) -> list[Track]:
    """Radio DJ (voir services/djradio.py) : la suite de la station à partir
    du dernier titre en file."""
    seed = TrackInfo(source, source_id, title, artist, None, None, None, None)
    excluded = {x for x in exclude.split(",") if x}
    tracks = await djradio.build(deps, seed, excluded)
    return [Track.from_info(t) for t in tracks]

