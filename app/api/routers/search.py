from __future__ import annotations

import asyncio
import logging
import time
from typing import Literal

from fastapi import APIRouter, Depends, HTTPException, Query, status
from pydantic import BaseModel

from app.api.auth import require_token
from app.api.schemas import Album, Artist, ResolvedLink, ResolveRequest, SearchResponse, Track
from app.api.state import ApiDeps
from app.services import lookup
from app.providers.deezer import DeezerError
from app.providers.link_detect import resolve_link
from app.services import query_cache
from app.services.resolver import search_artists_youtube
from app.services.search import SearchError, _fold as fold, search_tracks, tidy_results
from app.services.search_rank import ARTIST_POOL, lead_artist, rank_albums, rank_tracks, tidy_artists

logger = logging.getLogger(__name__)
router = APIRouter(tags=["search"])


async def _without_archives(deps: ApiDeps, tracks: list) -> list:
    """Les artistes à identités (FEMTOGO…) ne sont qu'une archive : rien de leur côté Deezer dans la recherche."""
    ids, names = await deps.repo.archive_artists()
    if not ids and not names:
        return tracks
    folded = {fold(n) for n in names}
    return [
        t for t in tracks
        if t.source == "exclusive"
        or not ((t.source, t.artist_source_id or "") in ids
                or any(fold(part) in folded for part in (t.artist or "").split(",")))
    ]


def _require_text(q: str) -> str:
    text = q.strip()
    if not text:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "Paramètre `q` vide.")
    return text


# Les résultats de recherche Deezer n'ont pas les artistes en featuring : on
# les lit sur la fiche des premiers titres (en cache 6 h), au mieux et vite.
FEATS_LOOKUP_MAX = 12
FEATS_LOOKUP_BUDGET = 0.7


async def _add_artists(items: list, load) -> None:
    """Complète `artists` sur les premiers résultats Deezer (`load(source_id)` les lit), au mieux et vite."""
    todo = [t for t in items if t.source == "deezer" and not t.artists][:FEATS_LOOKUP_MAX]
    if not todo:
        return
    gate = asyncio.Semaphore(6)

    async def one(item) -> None:
        async with gate:
            try:
                item.artists = await load(item.source_id)
            except Exception:  # noqa: BLE001 — au mieux : la recherche ne doit jamais échouer pour ça
                return

    tasks = [asyncio.create_task(one(t)) for t in todo]
    _, pending = await asyncio.wait(tasks, timeout=FEATS_LOOKUP_BUDGET)
    for task in pending:
        task.cancel()


async def _add_feats(deps: ApiDeps, tracks: list) -> None:
    async def load(source_id: str) -> list:
        return (await lookup.get_track(deps, "deezer", source_id)).artists

    await _add_artists(tracks, load)


LEAD_BUDGET = 1.5


async def _known_artists(deps: ApiDeps, text: str) -> list:
    """Les artistes de la saisie, triés, pour classer titres et albums. Au mieux : lente ou en panne, la recherche s'en passe."""
    try:
        found = await asyncio.wait_for(deps.deezer.search_artists(text, limit=ARTIST_POOL), LEAD_BUDGET)
    except Exception:  # noqa: BLE001 — au mieux
        return []
    return tidy_artists(text, found)


@router.get("/search/artists", response_model=list[Artist])
async def search_artists(
    q: str = Query(..., description="Nom d'artiste, même approximatif"),
    limit: int = Query(10, ge=1, le=50),
    deps: ApiDeps = Depends(require_token),
) -> list[Artist]:
    text = _require_text(q)
    try:
        artists = await deps.deezer.search_artists(text, limit=max(ARTIST_POOL, limit))
    except DeezerError as exc:
        logger.warning("Recherche d'artistes Deezer indisponible pour %r: %s", text, exc)
        artists = []
    if not artists:
        artists = await search_artists_youtube(text, limit=limit)
    ids, names = await deps.repo.archive_artists()
    folded = {fold(n) for n in names}
    artists = [a for a in artists if (a.source, a.source_id) not in ids and fold(a.name) not in folded]
    return [Artist.from_info(a) for a in tidy_artists(text, artists)[:limit]]


@router.get("/search/albums", response_model=list[Album])
async def search_albums(
    q: str = Query(...),
    limit: int = Query(10, ge=1, le=50),
    deps: ApiDeps = Depends(require_token),
) -> list[Album]:
    text = _require_text(q)
    known = asyncio.create_task(_known_artists(deps, text))
    try:
        albums = await deps.deezer.search_albums(text, limit=limit)
    except DeezerError as exc:
        logger.warning("Recherche d'albums Deezer indisponible pour %r: %s", text, exc)
        albums = []
    albums = rank_albums(text, lead_artist(text, await known), albums)
    _, names = await deps.repo.archive_artists()
    folded = {fold(n) for n in names}
    albums = [a for a in albums if fold(a.artist) not in folded]
    # « Gazo & Tiakola » dès la liste : la recherche Deezer ne donne que le premier artiste d'un album en commun.
    await _add_artists(albums, deps.deezer.album_artists)
    return [Album.from_info(a) for a in albums]


@router.get("/search", response_model=SearchResponse)
async def search(
    q: str | None = Query(None, description="Texte recherché (requis sans query_id)"),
    query_id: str | None = Query(None, description="Identifiant renvoyé par une recherche précédente, pour paginer"),
    offset: int = Query(0, ge=0),
    limit: int = Query(20, ge=1, le=50),
    deps: ApiDeps = Depends(require_token),
) -> SearchResponse:
    if query_id:
        cached = query_cache.get(query_id)
        if cached is None:
            raise HTTPException(status.HTTP_404_NOT_FOUND, "Recherche expirée, relance-la avec `q`.")
    elif q and q.strip():
        cached = query_cache.CachedQuery(text=q.strip())
        query_id = query_cache.put(cached)
    else:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "Paramètre `q` ou `query_id` requis.")

    # Première page : l'artiste visé se cherche en même temps, il décide de l'ordre.
    known = asyncio.create_task(_known_artists(deps, cached.text)) if offset == 0 else None
    try:
        tracks, total = await search_tracks(deps, cached, index=offset, limit=limit)
    except SearchError as exc:
        if known:
            known.cancel()
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, str(exc)) from exc

    # Pas de ré-ordonnancement d'une page suivante : l'ordre de la source fait foi.
    tracks = tidy_results(cached.text, tracks) if offset == 0 else tidy_results("", tracks)
    if known:
        tracks = rank_tracks(cached.text, lead_artist(cached.text, await known), tracks)
    tracks = await _without_archives(deps, tracks)
    await _add_feats(deps, tracks)
    return SearchResponse(
        query_id=query_id,
        provider=cached.provider,
        total=total,
        tracks=[Track.from_info(t) for t in tracks],
    )


@router.post("/resolve", response_model=ResolvedLink)
async def resolve(payload: ResolveRequest, deps: ApiDeps = Depends(require_token)) -> ResolvedLink:
    """Résout un lien Deezer/Spotify/Apple Music/YouTube collé dans l'app
    (équivalent de coller un lien dans la conversation Telegram)."""
    detected = await resolve_link(payload.text)
    if detected is None:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, "Aucun lien reconnu dans ce texte.")

    try:
        if detected.kind == "track":
            track = await lookup.get_track(deps, detected.source, detected.ref)
            return ResolvedLink(kind="track", track=Track.from_info(track))
        if detected.kind == "album":
            album = await lookup.get_album(deps, detected.source, detected.ref)
            return ResolvedLink(kind="album", album=Album.from_info(album))
        if detected.kind == "playlist":
            playlist = await lookup.get_playlist(deps, detected.source, detected.ref)
            return ResolvedLink(kind="playlist", album=Album.from_info(playlist))
        if detected.kind == "artist":
            artist = await lookup.get_artist(deps, detected.source, detected.ref)
            return ResolvedLink(kind="artist", artist=Artist.from_info(artist))
    except lookup.UnknownSourceError as exc:
        raise HTTPException(status.HTTP_400_BAD_REQUEST, f"Type de contenu non supporté pour {detected.source}.") from exc
    except lookup.ProviderErrors as exc:
        raise HTTPException(status.HTTP_502_BAD_GATEWAY, str(exc)) from exc

    raise HTTPException(status.HTTP_400_BAD_REQUEST, "Lien non supporté.")


# -- Suggestions pendant la frappe ------------------------------------------

class Suggestion(BaseModel):
    kind: Literal["artist", "track"]
    text: str
    subtitle: str | None = None
    picture_url: str | None = None
    source: str
    source_id: str
    artist_source_id: str | None = None


SUGGEST_TTL = 60.0
SUGGEST_BUDGET = 2.0
SUGGEST_ARTISTS = 3
_suggest_cache: dict[str, tuple[float, list[Suggestion]]] = {}


@router.get("/search/suggest", response_model=list[Suggestion])
async def suggest(
    q: str = Query(..., description="Début de saisie"),
    limit: int = Query(8, ge=1, le=12),
    deps: ApiDeps = Depends(require_token),
) -> list[Suggestion]:
    """Quelques artistes puis quelques titres pour la saisie en cours (liste
    sous la barre de recherche). Au mieux : lent ou en panne, la liste est
    simplement vide — la recherche, elle, ne dépend pas de ça. Gardé 1 min."""
    text = q.strip()
    if len(text) < 2:
        return []
    key = text.casefold()
    hit = _suggest_cache.get(key)
    if hit and time.monotonic() - hit[0] < SUGGEST_TTL:
        return hit[1][:limit]

    async def titles():
        try:
            found, _ = await asyncio.wait_for(deps.deezer.search_tracks(text, limit=6, order="RANKING"), SUGGEST_BUDGET)
        except Exception:  # noqa: BLE001 — au mieux
            return []
        return tidy_results(text, found)

    found_artists, found_tracks = await asyncio.gather(_known_artists(deps, text), titles())
    found_tracks = rank_tracks(text, lead_artist(text, found_artists), found_tracks)
    ids, names = await deps.repo.archive_artists()
    folded = {fold(n) for n in names}
    found_artists = [a for a in found_artists if (a.source, a.source_id) not in ids and fold(a.name) not in folded][:SUGGEST_ARTISTS]
    found_tracks = await _without_archives(deps, found_tracks)
    out = [
        Suggestion(kind="artist", text=a.name, subtitle="Artiste", picture_url=a.picture_url, source=a.source, source_id=a.source_id)
        for a in found_artists
    ] + [
        Suggestion(
            kind="track", text=t.title, subtitle=t.artist, picture_url=t.cover_url, source=t.source,
            source_id=t.source_id, artist_source_id=getattr(t, "artist_source_id", None),
        )
        for t in found_tracks
    ]
    if out:
        if len(_suggest_cache) > 300:
            _suggest_cache.clear()
        _suggest_cache[key] = (time.monotonic(), out)
    return out[:limit]
