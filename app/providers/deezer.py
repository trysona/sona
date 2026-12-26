from __future__ import annotations

import asyncio
import logging
import time
import unicodedata
from collections import deque

import httpx

from app.providers.base import AlbumInfo, ArtistInfo, ExternalPlaylist, TrackInfo

logger = logging.getLogger(__name__)

API_BASE = "https://api.deezer.com"
# Morceaux ramenés d'un coup pour une recherche chez un artiste : le lot est
# filtré par artiste puis paginé. 100 est le maximum par requête chez Deezer.
ARTIST_SEARCH_POOL = 100
# Les titres imbriqués dans /album/<id> ne portent ni numéro de disque ni
# artistes en featuring : on relit chaque fiche titre. Deezer limite à
# 50 requêtes / 5 s : lecture étalée, plafonnée en nombre de titres et en temps.
ALBUM_DETAIL_MAX_TRACKS = 100
ALBUM_DETAIL_CONCURRENCY = 4
ALBUM_DETAIL_PAUSE = 0.3
ALBUM_DETAIL_BUDGET = 12.0
# Quota de Deezer : 50 requêtes / 5 s par adresse. Une recherche en lance une quinzaine
# (titres, artistes, albums, featurings) : deux recherches rapprochées le dépassaient, Deezer
# répondait « Quota limit exceeded » et Sona retombait en silence sur Apple Music (sans le
# titre célèbre cherché). On reste sous 40 / 5 s et on retente les échecs passagers.
RATE_MAX = 40
RATE_WINDOW = 5.0
RETRY_DELAYS = (0.7, 1.6)


def _artist_key(name: str) -> str:
    """Nom d'artiste comparable, sans casse, accents, espaces ni ponctuation :
    « Céline Dion » = « celine dion », « AC/DC » = « ACDC »."""
    decomposed = unicodedata.normalize("NFKD", name.casefold())
    return "".join(ch for ch in decomposed if ch.isalnum() and not unicodedata.combining(ch))


class DeezerError(Exception):
    pass


class _Transient(DeezerError):
    """Échec qui mérite un nouvel essai : quota dépassé, panne passagère de Deezer."""


def _error_message(error) -> str:
    """`{"type": "…", "message": "Missing parameters: q", "code": 501}` →
    « Deezer : Missing parameters: q (code 501) ». Le dict brut remontait
    tel quel jusqu'à l'écran de l'app."""
    if isinstance(error, dict):
        message = error.get("message") or error.get("type") or "erreur inconnue"
        code = error.get("code")
        return f"Deezer : {message}" + (f" (code {code})" if code is not None else "")
    return f"Deezer : {error}"


def _year_from_date(date_str: str | None) -> str | None:
    if not date_str or len(date_str) < 4:
        return None
    return date_str[:4]


def _largest_image(d: dict, prefix: str) -> str | None:
    """Plus grande version disponible (`_xl` = 1000 px). La 250 px (`_medium`)
    était pixelisée une fois affichée en grand dans Telegram."""
    url = d.get(f"{prefix}_xl") or d.get(f"{prefix}_big") or d.get(f"{prefix}_medium")
    # Album annoncé sans pochette : Deezer donne une adresse au hash vide
    # (`/images/cover//1000x1000…`), qui n'affiche rien.
    return None if url and f"/{prefix}//" in url else url


def _contributors(d: dict) -> list[dict]:
    """`contributors` d'une fiche titre Deezer (rôle « Main » ou
    « Featured ») → artistes crédités, sans doublon."""
    out: list[dict] = []
    seen: set[str] = set()
    for c in d.get("contributors") or []:
        name = (c.get("name") or "").strip()
        key = _artist_key(name)
        if not name or key in seen:
            continue
        seen.add(key)
        role = "featured" if str(c.get("role") or "").lower().startswith("feat") else "main"
        out.append({"name": name, "source_id": str(c["id"]) if c.get("id") else None, "role": role})
    return out


def _track_from_json(d: dict) -> TrackInfo:
    album = d.get("album") or {}
    artist = d.get("artist") or {}
    return TrackInfo(
        source="deezer",
        source_id=str(d["id"]),
        title=d.get("title") or d.get("title_short") or "Titre inconnu",
        artist=artist.get("name") or "Artiste inconnu",
        album=album.get("title"),
        year=_year_from_date(album.get("release_date") or d.get("release_date")),
        duration_seconds=d.get("duration"),
        cover_url=_largest_image(album, "cover"),
        artist_source_id=str(artist["id"]) if artist.get("id") else None,
        album_source_id=str(album["id"]) if album.get("id") else None,
        preview_url=d.get("preview") or None,
        isrc=d.get("isrc") or None,
        bpm=float(d["bpm"]) if isinstance(d.get("bpm"), (int, float)) and d["bpm"] > 0 else None,
        disc_number=d.get("disk_number") or None,
        track_number=d.get("track_position") or None,
        artists=_contributors(d),
        release_date=d.get("release_date") or album.get("release_date") or None,
        popularity=d["rank"] if isinstance(d.get("rank"), int) and d["rank"] > 0 else None,
    )


def _shared_artists(d: dict) -> list[dict]:
    """Les artistes d'un album en commun, le principal en tête ; vide quand il n'y en a qu'un (les invités ne comptent pas)."""
    first = _artist_key((d.get("artist") or {}).get("name") or "")
    mains = [a for a in _contributors(d) if a["role"] == "main"]
    if len(mains) < 2 or not any(_artist_key(a["name"]) == first for a in mains):
        return []
    return sorted(mains, key=lambda a: _artist_key(a["name"]) != first)


def _album_from_json(d: dict, tracks: list[TrackInfo] | None = None) -> AlbumInfo:
    artist = d.get("artist") or {}
    return AlbumInfo(
        source="deezer",
        source_id=str(d["id"]),
        title=d.get("title") or "Album inconnu",
        artist=artist.get("name") or "Artiste inconnu",
        artist_source_id=str(artist["id"]) if artist.get("id") else None,
        year=_year_from_date(d.get("release_date")),
        cover_url=_largest_image(d, "cover"),
        track_count=d.get("nb_tracks"),
        duration_seconds=d.get("duration"),
        tracks=tracks or [],
        release_date=d.get("release_date"),
        record_type=d.get("record_type"),
        artists=_shared_artists(d),
    )


def _artist_from_json(d: dict) -> ArtistInfo:
    return ArtistInfo(
        source="deezer",
        source_id=str(d["id"]),
        name=d.get("name") or "Artiste inconnu",
        picture_url=_largest_image(d, "picture"),
        fans=d.get("nb_fan"),
    )


class DeezerClient:
    def __init__(self, client: httpx.AsyncClient | None = None) -> None:
        self._client = client or httpx.AsyncClient(timeout=10)
        self._owns_client = client is None
        self._sent: deque[float] = deque()
        self._gate = asyncio.Lock()

    async def _throttle(self) -> None:
        """Attend, au besoin, pour rester sous RATE_MAX requêtes par RATE_WINDOW secondes."""
        async with self._gate:
            while True:
                now = time.monotonic()
                while self._sent and now - self._sent[0] >= RATE_WINDOW:
                    self._sent.popleft()
                if len(self._sent) < RATE_MAX:
                    self._sent.append(now)
                    return
                await asyncio.sleep(RATE_WINDOW - (now - self._sent[0]) + 0.01)

    async def aclose(self) -> None:
        if self._owns_client:
            await self._client.aclose()

    async def _get(self, path: str, params: dict | None = None) -> dict:
        for attempt, delay in enumerate((*RETRY_DELAYS, None)):
            try:
                return await self._get_once(path, params)
            except _Transient as exc:
                if delay is None:
                    raise DeezerError(str(exc)) from exc
                logger.info("Deezer %s : %s, nouvel essai dans %.1f s (%d)", path, exc, delay, attempt + 1)
                await asyncio.sleep(delay)
        raise DeezerError("Deezer injoignable.")  # inatteignable : la dernière boucle lève

    async def _get_once(self, path: str, params: dict | None = None) -> dict:
        await self._throttle()
        try:
            resp = await self._client.get(f"{API_BASE}{path}", params=params)
            resp.raise_for_status()
        except httpx.HTTPStatusError as exc:
            status = exc.response.status_code
            raise (_Transient if status == 429 or status >= 500 else DeezerError)(str(exc)) from exc
        except httpx.TransportError as exc:  # délai dépassé, connexion coupée
            raise _Transient(str(exc) or type(exc).__name__) from exc
        except (httpx.HTTPError, httpx.InvalidURL) as exc:
            raise DeezerError(str(exc)) from exc
        try:
            data = resp.json()
        except ValueError as exc:  # page d'erreur en HTML
            raise _Transient("réponse illisible") from exc
        if isinstance(data, dict) and data.get("error"):
            error = data["error"]
            code = error.get("code") if isinstance(error, dict) else None
            # 4 = quota dépassé, 700 = service indisponible : passagers ; le reste (introuvable, paramètre) non.
            raise (_Transient if code in (4, 700) else DeezerError)(_error_message(error))
        return data

    async def search_tracks(
        self, query: str, index: int = 0, limit: int = 25, order: str | None = None
    ) -> tuple[list[TrackInfo], int]:
        """`order="RANKING"` : les titres les plus écoutés d'abord (recherche
        de l'app) ; par défaut, l'ordre de pertinence de Deezer."""
        params = {"q": query, "index": index, "limit": limit}
        if order:
            params["order"] = order
        data = await self._get("/search/track", params)
        items = [_track_from_json(d) for d in data.get("data", [])]
        total = data.get("total", len(items))
        return items, total

    async def search_tracks_by_artist(
        self, artist_name: str, query: str, index: int = 0, limit: int = 25, order: str | None = None
    ) -> tuple[list[TrackInfo], int]:
        """Morceaux de `artist_name` correspondant à `query`.

        Deezer ne répond plus à sa syntaxe avancée `artist:"…"` (zéro résultat,
        ou des morceaux d'autres artistes, en septembre 2026). On fait donc une
        recherche simple « artiste requête » et on ne garde que les morceaux
        dont l'artiste principal est bien celui demandé. Le `total` de Deezer
        ne vaut plus une fois le lot filtré : la pagination se fait dans le lot.
        """
        params = {"q": f"{artist_name} {query}".strip(), "limit": ARTIST_SEARCH_POOL}
        if order:
            params["order"] = order
        data = await self._get("/search/track", params)
        wanted = _artist_key(artist_name)
        tracks = [_track_from_json(d) for d in data.get("data", [])]
        mine = [t for t in tracks if wanted and _artist_key(t.artist) == wanted]
        return mine[index : index + limit], len(mine)

    async def get_track(self, track_id: str) -> TrackInfo:
        data = await self._get(f"/track/{track_id}")
        return _track_from_json(data)

    async def album_artists(self, album_id: str) -> list[dict]:
        """Les artistes d'un album en commun (voir `_shared_artists`), sans charger ses titres un par un."""
        return _shared_artists(await self._get(f"/album/{album_id}"))

    async def get_album(self, album_id: str) -> AlbumInfo:
        data = await self._get(f"/album/{album_id}")
        embedded = (data.get("tracks") or {}).get("data", [])
        # /album/<id> n'imbrique que 25 titres : au-delà, la liste complète est ailleurs.
        if len(embedded) < (data.get("nb_tracks") or 0):
            try:
                embedded = (await self._get(f"/album/{album_id}/tracks", {"limit": 500})).get("data") or embedded
            except DeezerError:
                pass
        tracks = []
        for t in embedded:
            # Les morceaux imbriqués dans /album/<id> n'ont pas d'objet album complet.
            merged = dict(t)
            merged["album"] = {
                "id": data.get("id"),
                "title": data.get("title"),
                "cover_medium": data.get("cover_medium"),
                "cover_big": data.get("cover_big"),
                "cover_xl": data.get("cover_xl"),
                "release_date": data.get("release_date"),
            }
            tracks.append(_track_from_json(merged))
        await self._add_track_details(tracks)
        return _album_from_json(data, tracks)

    async def get_album_meta(self, album_id: str) -> dict:
        """Label, date de sortie et genres d'un album, pour les crédits."""
        data = await self._get(f"/album/{album_id}")
        genres = [g.get("name") for g in (data.get("genres") or {}).get("data", []) if g.get("name")]
        return {
            "label": data.get("label") or None,
            "release_date": data.get("release_date") or None,
            "genres": genres,
            "upc": data.get("upc") or None,
        }

    async def _add_track_details(self, tracks: list[TrackInfo]) -> None:
        """Complète les titres d'un album avec disque, position et artistes
        crédités (feats), lus sur leur fiche. Au mieux : un titre dont la
        fiche ne répond pas reste tel quel."""
        if not tracks or len(tracks) > ALBUM_DETAIL_MAX_TRACKS:
            return
        gate = asyncio.Semaphore(ALBUM_DETAIL_CONCURRENCY)

        async def one(track: TrackInfo) -> None:
            async with gate:
                try:
                    full = _track_from_json(await self._get(f"/track/{track.source_id}"))
                except (DeezerError, ValueError, KeyError):
                    return
                finally:
                    await asyncio.sleep(ALBUM_DETAIL_PAUSE)
            track.disc_number = full.disc_number
            track.track_number = full.track_number
            track.artists = full.artists
            track.isrc = track.isrc or full.isrc
            track.bpm = track.bpm or full.bpm
            # Un titre sorti avant son album (single) garde sa propre date.
            track.release_date = full.release_date or track.release_date

        try:
            await asyncio.wait_for(asyncio.gather(*(one(t) for t in tracks)), ALBUM_DETAIL_BUDGET)
        except asyncio.TimeoutError:
            logger.info("Album Deezer : fiches des titres lues en partie seulement")
        # Titres sans fiche : ils suivent le disque du précédent (Deezer
        # liste les titres disque après disque).
        disc = None
        for track in tracks:
            if track.disc_number:
                disc = track.disc_number
            elif disc:
                track.disc_number = disc

    async def get_playlist(self, playlist_id: str) -> AlbumInfo:
        """Playlist Deezer, présentée comme un album.

        Une playlist n'a pas d'artiste : c'est son créateur qui tient ce rôle
        à l'écran. Ses morceaux, eux, portent chacun leur propre album — ils
        sont donc lus tels quels, sans recoller la pochette de la playlist.
        """
        data = await self._get(f"/playlist/{playlist_id}")
        tracks = [_track_from_json(t) for t in (data.get("tracks") or {}).get("data", [])]
        creator = (data.get("creator") or {}).get("name") or "Playlist"
        return AlbumInfo(
            source="deezer",
            source_id=str(data["id"]),
            title=data.get("title") or "Playlist",
            artist=creator,
            artist_source_id=None,
            year=None,
            cover_url=_largest_image(data, "picture"),
            track_count=data.get("nb_tracks") or len(tracks),
            duration_seconds=data.get("duration"),
            tracks=tracks,
        )

    async def get_playlist_for_import(self, playlist_id: str, max_tracks: int = 1000) -> ExternalPlaylist:
        """Playlist complète (au-delà des ~400 titres de `/playlist/{id}`),
        page par page."""
        data = await self._get(f"/playlist/{playlist_id}")
        tracks: list[TrackInfo] = []
        index = 0
        while len(tracks) < max_tracks:
            page = await self._get(f"/playlist/{playlist_id}/tracks", {"index": index, "limit": 100})
            items = page.get("data") or []
            tracks += [_track_from_json(t) for t in items if t.get("id")]
            if not items or not page.get("next"):
                break
            index += len(items)
        return ExternalPlaylist(
            name=data.get("title") or "Playlist Deezer",
            description=data.get("description") or None,
            cover_url=_largest_image(data, "picture"),
            tracks=tracks[:max_tracks],
        )

    async def get_artist(self, artist_id: str) -> ArtistInfo:
        data = await self._get(f"/artist/{artist_id}")
        return _artist_from_json(data)

    async def get_artist_top_tracks(
        self, artist_id: str, limit: int = 25
    ) -> list[TrackInfo]:
        data = await self._get(f"/artist/{artist_id}/top", {"limit": limit})
        # L'ordre de Deezer bouge d'un appel à l'autre : tri par popularité
        # (`rank`, stable), et un seul exemplaire par titre (single + album).
        items = sorted(data.get("data", []), key=lambda d: -(d.get("rank") or 0))
        tracks: list[TrackInfo] = []
        seen: set[str] = set()
        for d in items:
            key = _artist_key(d.get("title_short") or d.get("title") or "")
            if key in seen:
                continue
            seen.add(key)
            tracks.append(_track_from_json(d))
        return tracks

    async def get_artist_albums(
        self, artist_id: str, artist_name: str | None = None
    ) -> tuple[list[AlbumInfo], list[AlbumInfo]]:
        """Retourne (albums, singles_et_eps).

        `/artist/{id}/albums` ne dit pas de qui sont les albums : sans ça,
        chacun s'affichait « Artiste inconnu ». L'artiste (nom donné par
        l'appelant, sinon demandé à Deezer) est reporté sur chaque album."""
        data = await self._get(f"/artist/{artist_id}/albums", {"limit": 100})
        entries = data.get("data", [])
        if artist_name is None and any(not (d.get("artist") or {}).get("name") for d in entries):
            try:
                artist_name = (await self.get_artist(artist_id)).name
            except DeezerError:
                artist_name = None
        albums: list[AlbumInfo] = []
        singles: list[AlbumInfo] = []
        for d in entries:
            if not (d.get("artist") or {}).get("name") and artist_name:
                d = {**d, "artist": {"id": artist_id, "name": artist_name}}
            info = _album_from_json(d)
            if (d.get("record_type") or "").lower() == "album":
                albums.append(info)
            else:
                singles.append(info)
        return albums, singles

    async def search_artists(self, query: str, limit: int = 10) -> list[ArtistInfo]:
        """Recherche d'artistes — tolérante aux fautes côté Deezer
        (« eiak » → Ziak), contrairement à la recherche de morceaux."""
        data = await self._get("/search/artist", {"q": query, "limit": limit})
        return [_artist_from_json(d) for d in data.get("data", [])]

    async def search_albums(self, query: str, limit: int = 10) -> list[AlbumInfo]:
        data = await self._get("/search/album", {"q": query, "limit": limit})
        return [_album_from_json(d) for d in data.get("data", [])]

    async def get_related_artists(self, artist_id: str, limit: int = 20) -> list[ArtistInfo]:
        data = await self._get(f"/artist/{artist_id}/related", {"limit": limit})
        return [_artist_from_json(d) for d in data.get("data", [])]

    async def get_artist_radio(self, artist_id: str, limit: int = 25) -> list[TrackInfo]:
        """« Mix » de l'artiste : ses titres et ceux d'artistes proches. Deezer
        en renvoie un nouveau tirage à chaque appel — de quoi alimenter une
        station sans fin."""
        data = await self._get(f"/artist/{artist_id}/radio", {"limit": limit})
        return [_track_from_json(d) for d in data.get("data", [])]

    async def get_chart_tracks(self, limit: int = 50) -> list[TrackInfo]:
        """Titres du moment (classement Deezer)."""
        data = await self._get("/chart/0/tracks", {"limit": limit})
        return [_track_from_json(d) for d in data.get("data", [])]

    async def get_radio_tracks(self, radio_id: str, limit: int = 25) -> list[TrackInfo]:
        data = await self._get(f"/radio/{radio_id}/tracks", {"limit": limit})
        return [_track_from_json(d) for d in data.get("data", [])]

    async def get_track_by_isrc(self, isrc: str) -> TrackInfo | None:
        """Morceau portant ce code ISRC, ou None s'il n'est pas au catalogue.

        L'ISRC identifie l'enregistrement, pas le titre : c'est le seul moyen
        sûr de retrouver sur Deezer exactement le morceau ouvert ailleurs.
        """
        try:
            data = await self._get(f"/track/isrc:{isrc}")
        except DeezerError as exc:
            # Deezer répond « no data » quand l'ISRC est absent du catalogue :
            # ce n'est pas une panne, c'est une réponse.
            logger.info("Aucun morceau Deezer pour l'ISRC %s : %s", isrc, exc)
            return None
        return _track_from_json(data) if data.get("id") else None

    async def get_track_by_isrc_hint(self, title: str, artist: str) -> TrackInfo | None:
        items, _ = await self.search_tracks(f'"{title}" "{artist}"', limit=1)
        return items[0] if items else None
