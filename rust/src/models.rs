//! Modèles partagés par les routes (`app/providers/base.py`, `app/api/schemas.py`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `TrackInfo` : la fiche relue depuis la base (JSON écrit par `asdict`).
/// `deny_unknown_fields` : comme `TrackInfo(**data)` côté Python, une fiche
/// qui ne colle pas est ignorée plutôt que mal lue.
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct TrackInfo {
    /// Écoutes chez Deezer (`rank`) : départage la recherche, jamais envoyé à l'app.
    #[serde(default, skip_serializing)]
    pub popularity: Option<i64>,
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<String>,
    pub duration_seconds: Option<i64>,
    pub cover_url: Option<String>,
    pub artist_source_id: Option<String>,
    pub album_source_id: Option<String>,
    pub preview_url: Option<String>,
    pub isrc: Option<String>,
    pub bpm: Option<f64>,
    pub disc_number: Option<i64>,
    pub track_number: Option<i64>,
    #[serde(default)]
    pub artists: Vec<Value>,
}

/// `Track` : ce que l'API renvoie (ordre des champs = celui de pydantic).
#[derive(Serialize, Deserialize)]
pub struct Track {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<String>,
    pub duration_seconds: Option<i64>,
    pub cover_url: Option<String>,
    pub artist_source_id: Option<String>,
    pub album_source_id: Option<String>,
    pub bpm: Option<f64>,
    pub disc_number: Option<i64>,
    pub track_number: Option<i64>,
    #[serde(default)]
    pub artists: Vec<Value>,
}

impl From<TrackInfo> for Track {
    fn from(t: TrackInfo) -> Self {
        Track {
            source: t.source,
            source_id: t.source_id,
            title: t.title,
            artist: t.artist,
            album: t.album,
            year: t.year,
            duration_seconds: t.duration_seconds,
            cover_url: t.cover_url,
            artist_source_id: t.artist_source_id,
            album_source_id: t.album_source_id,
            bpm: t.bpm,
            disc_number: t.disc_number,
            track_number: t.track_number,
            artists: t.artists,
        }
    }
}

impl From<Track> for TrackInfo {
    /// Un titre de l'API (playlist, corps de requête) : sans extrait officiel ni ISRC.
    fn from(t: Track) -> Self {
        TrackInfo { popularity: None,
            source: t.source,
            source_id: t.source_id,
            title: t.title,
            artist: t.artist,
            album: t.album,
            year: t.year,
            duration_seconds: t.duration_seconds,
            cover_url: t.cover_url,
            artist_source_id: t.artist_source_id,
            album_source_id: t.album_source_id,
            preview_url: None,
            isrc: None,
            bpm: t.bpm,
            disc_number: t.disc_number,
            track_number: t.track_number,
            artists: t.artists,
        }
    }
}

/// `AlbumInfo` (champs internes compris : date et type servent à classer).
#[derive(Clone)]
pub struct AlbumInfo {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub artist_source_id: Option<String>,
    pub year: Option<String>,
    pub cover_url: Option<String>,
    pub track_count: Option<i64>,
    pub duration_seconds: Option<i64>,
    pub tracks: Vec<TrackInfo>,
    pub record_type: Option<String>,
    /// Date de sortie complète (AAAA-MM-JJ), quand la source la donne.
    pub release_date: Option<String>,
}

#[derive(Clone)]
pub struct ArtistInfo {
    pub source: String,
    pub source_id: String,
    pub name: String,
    pub picture_url: Option<String>,
    pub fans: Option<i64>,
}

/// `Album` de l'API (ordre des champs = celui de pydantic).
#[derive(Serialize)]
pub struct Album {
    source: String,
    source_id: String,
    title: String,
    artist: String,
    artist_source_id: Option<String>,
    year: Option<String>,
    cover_url: Option<String>,
    track_count: Option<i64>,
    duration_seconds: Option<i64>,
    tracks: Vec<Track>,
}

impl From<AlbumInfo> for Album {
    fn from(a: AlbumInfo) -> Self {
        Album {
            source: a.source,
            source_id: a.source_id,
            title: a.title,
            artist: a.artist,
            artist_source_id: a.artist_source_id,
            year: a.year,
            cover_url: a.cover_url,
            track_count: a.track_count,
            duration_seconds: a.duration_seconds,
            tracks: a.tracks.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct Artist {
    source: String,
    source_id: String,
    name: String,
    picture_url: Option<String>,
    fans: Option<i64>,
}

impl From<ArtistInfo> for Artist {
    fn from(a: ArtistInfo) -> Self {
        Artist { source: a.source, source_id: a.source_id, name: a.name, picture_url: a.picture_url, fans: a.fans }
    }
}
