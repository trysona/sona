from __future__ import annotations

from datetime import datetime, timezone

from pydantic import BaseModel, Field

from app.db.repository import HistoryItem, ImportItem, LibraryItem, Playlist, PlaylistEntry, UserSettings
from app.providers.base import AlbumInfo, ArtistInfo, TrackInfo
from app.services.upcoming import release_moment, track_released


class Track(BaseModel):
    source: str
    source_id: str
    title: str
    artist: str
    # Facultatifs : l'app omet les champs vides quand elle renvoie un titre
    # (ajout à une playlist) — sans valeur par défaut, « Field required ».
    album: str | None = None
    year: str | None = None
    duration_seconds: int | None = None
    cover_url: str | None = None
    artist_source_id: str | None = None
    album_source_id: str | None = None
    bpm: float | None = None
    disc_number: int | None = None
    track_number: int | None = None
    artists: list[dict] = []
    # Pas encore sorti (album annoncé) : l'app le grise. `release_date` : le jour
    # où il sort (AAAA-MM-JJ), quand on le sait.
    released: bool = True
    release_date: str | None = None

    @classmethod
    def from_info(cls, t: TrackInfo) -> "Track":
        return cls(
            source=t.source,
            source_id=t.source_id,
            title=t.title,
            artist=t.artist,
            album=t.album,
            year=t.year,
            duration_seconds=t.duration_seconds,
            cover_url=t.cover_url,
            artist_source_id=t.artist_source_id,
            album_source_id=t.album_source_id,
            bpm=t.bpm,
            disc_number=t.disc_number,
            track_number=t.track_number,
            artists=t.artists,
            release_date=t.release_date,
        )

    def to_info(self) -> TrackInfo:
        return TrackInfo(
            source=self.source,
            source_id=self.source_id,
            title=self.title,
            artist=self.artist,
            album=self.album,
            year=self.year,
            duration_seconds=self.duration_seconds,
            cover_url=self.cover_url,
            artist_source_id=self.artist_source_id,
            album_source_id=self.album_source_id,
            disc_number=self.disc_number,
            track_number=self.track_number,
            artists=self.artists,
            release_date=self.release_date,
        )


def joined_names(artists: list[dict]) -> str:
    """« Gazo & Tiakola », « Werenoi, Damso & Ninho »."""
    names = [a["name"] for a in artists]
    return " & ".join(filter(None, [", ".join(names[:-1]), names[-1]])) if names else ""


class Album(BaseModel):
    source: str
    source_id: str
    title: str
    artist: str
    artist_source_id: str | None
    year: str | None
    cover_url: str | None
    track_count: int | None
    duration_seconds: int | None
    tracks: list[Track] = []
    release_date: str | None = None
    # Album annoncé : `upcoming`, et `release_at` (instant de sortie, ISO 8601
    # avec fuseau) pour le compte à rebours de l'app.
    upcoming: bool = False
    release_at: str | None = None
    # Album en commun : ses artistes, le nom de chacun mène à sa page.
    artists: list[dict] = []

    @classmethod
    def from_info(cls, a: AlbumInfo) -> "Album":
        now = datetime.now(timezone.utc)
        moment = release_moment(a.release_date)
        upcoming = moment is not None and moment > now
        tracks = [Track.from_info(t) for t in a.tracks]
        if upcoming:
            for source, track in zip(a.tracks, tracks):
                track.released = track_released(source, a.release_date, now)
        return cls(
            source=a.source,
            source_id=a.source_id,
            title=a.title,
            artist=joined_names(a.artists) or a.artist,
            artists=a.artists,
            artist_source_id=a.artist_source_id,
            year=a.year,
            cover_url=a.cover_url,
            track_count=a.track_count,
            duration_seconds=a.duration_seconds,
            tracks=tracks,
            release_date=a.release_date,
            upcoming=upcoming,
            release_at=moment.isoformat() if upcoming and moment else None,
        )


class Artist(BaseModel):
    source: str
    source_id: str
    name: str
    picture_url: str | None
    fans: int | None = None

    @classmethod
    def from_info(cls, a: ArtistInfo) -> "Artist":
        return cls(
            source=a.source, source_id=a.source_id, name=a.name, picture_url=a.picture_url, fans=a.fans,
        )


class RadioStation(BaseModel):
    id: str
    title: str
    picture_url: str | None


class RadioGroup(BaseModel):
    title: str
    radios: list[RadioStation]


class LyricsWordOut(BaseModel):
    time: float
    text: str
    # Fin du mot (secondes) quand la source la donne ; sinon le mot suivant.
    end: float | None = None


class LyricsLineOut(BaseModel):
    time: float | None
    text: str
    words: list[LyricsWordOut] | None = None
    end: float | None = None


class LyricsOut(BaseModel):
    synced: bool
    instrumental: bool
    lines: list[LyricsLineOut]
    # « word » (mot par mot), « line » (ligne par ligne) ou « none » (texte brut).
    sync: str = "none"
    # D'où viennent les paroles : « lrclib », « netease », « musixmatch ».
    source: str | None = None
    # Langue des paroles (code ISO 639-1), quand on la reconnaît.
    language: str | None = None
    # Horodatage d'une autre version du morceau (durée proche) : la synchro
    # peut être décalée, l'app laisse la régler.
    approximate: bool = False


class SearchResponse(BaseModel):
    query_id: str
    provider: str | None
    total: int
    tracks: list[Track]


class ResolvedLink(BaseModel):
    kind: str  # "track" | "album" | "artist" | "playlist"
    track: Track | None = None
    album: Album | None = None
    artist: Artist | None = None


class ResolveRequest(BaseModel):
    text: str


class LibraryItemOut(BaseModel):
    kind: str
    source: str
    source_id: str
    title: str
    subtitle: str | None
    cover_url: str | None
    added_at: str
    # Fiche complète (titres) : l'app n'a plus à la redemander.
    track: "Track | None" = None

    @classmethod
    def from_item(cls, i: LibraryItem) -> "LibraryItemOut":
        return cls(
            kind=i.kind, source=i.source, source_id=i.source_id, title=i.title,
            subtitle=i.subtitle, cover_url=i.cover_url, added_at=i.added_at,
            track=Track.from_info(i.track) if i.track else None,
        )


class LibraryAddRequest(BaseModel):
    source: str
    source_id: str


class HistoryItemOut(BaseModel):
    source: str
    source_id: str
    title: str
    subtitle: str | None
    cover_url: str | None
    viewed_at: str

    @classmethod
    def from_item(cls, i: HistoryItem) -> "HistoryItemOut":
        return cls(
            source=i.source, source_id=i.source_id, title=i.title,
            subtitle=i.subtitle, cover_url=i.cover_url, viewed_at=i.viewed_at,
        )


class UserSettingsOut(BaseModel):
    quality: str
    format: str
    autoplay: bool
    sosie_enabled: bool = False
    sosie_show_location: bool = False

    @classmethod
    def from_settings(cls, s: UserSettings) -> "UserSettingsOut":
        return cls(quality=s.quality, format=s.format, autoplay=s.autoplay,
                   sosie_enabled=s.sosie_enabled, sosie_show_location=s.sosie_show_location)


class UserSettingsUpdate(BaseModel):
    quality: str | None = None
    format: str | None = None
    autoplay: bool | None = None
    sosie_enabled: bool | None = None
    sosie_show_location: bool | None = None


class PlaylistOut(BaseModel):
    id: int
    name: str
    description: str | None
    cover_url: str | None
    covers: list[str]
    origin: str | None
    track_count: int
    duration_seconds: int
    import_status: str
    import_total: int | None
    import_done: int
    import_missing: int
    import_error: str | None
    updated_at: str
    visibility: str = "private"
    # Faux pour une playlist d'un ami (partagée ou à plusieurs).
    is_owner: bool = True
    owner_name: str | None = None
    # Peut ajouter, retirer, déplacer des titres (propriétaire, ou playlist à plusieurs).
    can_edit: bool = True
    # Rapport d'import : titres retenus mais à vérifier ; ajoutés par la
    # dernière resynchronisation ; date de celle-ci ; lien d'origine.
    import_uncertain: int = 0
    import_added: int = 0
    synced_at: str | None = None
    origin_url: str | None = None
    # L'image a été choisie par la personne (elle peut la retirer).
    custom_cover: bool = False

    @classmethod
    def from_playlist(cls, p: Playlist, viewer_id: int | None = None, owner_name: str | None = None) -> "PlaylistOut":
        is_owner = viewer_id is None or p.user_id == viewer_id
        return cls(
            id=p.id, name=p.name, description=p.description, cover_url=p.cover_url, covers=p.covers,
            origin=p.origin, track_count=p.track_count, duration_seconds=p.duration_seconds,
            import_status=p.import_status, import_total=p.import_total, import_done=p.import_done,
            import_missing=p.import_missing, import_error=p.import_error, updated_at=p.updated_at,
            visibility=p.visibility, is_owner=is_owner, owner_name=None if is_owner else owner_name,
            can_edit=is_owner or p.visibility == "collaborative",
            import_uncertain=p.import_uncertain, import_added=p.import_added, synced_at=p.synced_at,
            origin_url=p.origin_url if is_owner else None,
            custom_cover=bool(p.custom_cover),
        )


class ImportItemOut(BaseModel):
    """Un titre du rapport d'import : lu à la source, retenu (ou pas), et pourquoi."""

    id: int
    position: int
    status: str  # « found » | « uncertain » | « missing »
    reason: str | None
    original: Track
    matched: Track | None
    entry_id: int | None
    fixed: bool

    @classmethod
    def from_item(cls, item: ImportItem) -> "ImportItemOut":
        return cls(
            id=item.id, position=item.position, status=item.status, reason=item.reason,
            original=Track.from_info(item.original),
            matched=Track.from_info(item.matched) if item.matched else None,
            entry_id=item.entry_id, fixed=item.fixed,
        )


class ImportReportOut(BaseModel):
    playlist: PlaylistOut
    counts: dict[str, int]
    items: list[ImportItemOut]


class ImportFixIn(BaseModel):
    """Correction d'un titre importé : « accept » (c'est le bon), « remove »
    (le retirer), « replace » (`track`, choisi dans la recherche) ou « link »
    (`url` : lien YouTube ou SoundCloud)."""

    action: str
    track: Track | None = None
    url: str | None = Field(default=None, max_length=500)


class ExclusiveTrack(Track):
    """Un exclu : la fiche habituelle et ce qui lui est propre (étiquette, identité, qualité du fichier)."""

    artist_source: str | None = None
    tag: str | None = None
    persona: str | None = None
    exclusive: bool = True
    quality: str | None = None
    lossless: bool = False
    versions: int = 1


class PlaylistEntryOut(BaseModel):
    entry_id: int
    track: ExclusiveTrack | Track

    @classmethod
    def from_entry(cls, e: PlaylistEntry) -> "PlaylistEntryOut":
        return cls(entry_id=e.entry_id, track=Track.from_info(e.track))


class PlaylistDetailOut(PlaylistOut):
    entries: list[PlaylistEntryOut] = []


class PlaylistCreate(BaseModel):
    name: str = Field(min_length=1, max_length=200)
    description: str | None = Field(default=None, max_length=1000)
    tracks: list[Track] = Field(default_factory=list, max_length=1000)


class PlaylistUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=200)
    description: str | None = Field(default=None, max_length=1000)
    visibility: str | None = None


class PlaylistAddTracks(BaseModel):
    tracks: list[Track] = Field(min_length=1, max_length=1000)


class PlaylistReorder(BaseModel):
    entry_ids: list[int]


class DeviceTrackIn(BaseModel):
    """Titre lu dans la bibliothèque Musique de l'iPhone."""

    title: str = Field(min_length=1)
    artist: str = Field(min_length=1)
    album: str | None = None
    duration_seconds: int | None = None
    # Identifiant du catalogue Apple Music (`playbackStoreID`), s'il y en a un.
    apple_id: str | None = None


class PlaylistImportTracksRequest(BaseModel):
    name: str = Field(min_length=1, max_length=200)
    tracks: list[DeviceTrackIn] = Field(min_length=1, max_length=3000)
    # Resynchroniser cette playlist au lieu d'en créer une.
    playlist_id: int | None = None
    # Identifiant public Apple Music (`pl.…`), pour la pochette.
    apple_playlist_id: str | None = Field(default=None, max_length=200)


class PlaylistImportRequest(BaseModel):
    # Large : le contenu d'un fichier Exportify, ou des liens de titres collés.
    url: str = Field(min_length=1, max_length=3_000_000)
    # Nom à donner (celui du fichier) quand la source n'en a pas.
    name: str | None = Field(default=None, max_length=300)
    # Fichier Exportify complet d'une playlist Spotify déjà importée par son lien : la compléter.
    playlist_id: int | None = None
