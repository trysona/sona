//! Modèles partagés par les routes (`app/providers/base.py`, `app/api/schemas.py`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `TrackInfo` : la fiche relue depuis la base (JSON écrit par `asdict`).
/// `deny_unknown_fields` : comme `TrackInfo(**data)` côté Python, une fiche
/// qui ne colle pas est ignorée plutôt que mal lue.
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct TrackInfo {
    /// Date de sortie (AAAA-MM-JJ) : un titre d'un album annoncé n'est pas encore sorti.
    #[serde(default)]
    pub release_date: Option<String>,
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

fn released() -> bool {
    true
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
    /// Faux : pas encore sorti (album annoncé), l'app le grise.
    #[serde(default = "released")]
    pub released: bool,
    #[serde(default)]
    pub release_date: Option<String>,
}

impl From<TrackInfo> for Track {
    fn from(t: TrackInfo) -> Self {
        Track {
            released: true,
            release_date: t.release_date,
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
        TrackInfo {
            release_date: t.release_date,
            popularity: None,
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
    /// Les artistes d'un album en commun (Gazo et Tiakola) ; vide pour l'album d'un seul artiste.
    pub artists: Vec<serde_json::Value>,
}

/// « Gazo & Tiakola », « Werenoi, Damso & Ninho ».
pub fn joined_names(artists: &[serde_json::Value]) -> Option<String> {
    let names: Vec<&str> = artists.iter().filter_map(|a| a["name"].as_str()).collect();
    let (last, first) = names.split_last()?;
    Some(if first.is_empty() { (*last).to_owned() } else { format!("{} & {last}", first.join(", ")) })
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
    /// Album en commun : ses artistes, le nom de chacun mène à sa page.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    artists: Vec<Value>,
    artist_source_id: Option<String>,
    year: Option<String>,
    cover_url: Option<String>,
    track_count: Option<i64>,
    duration_seconds: Option<i64>,
    tracks: Vec<Track>,
    release_date: Option<String>,
    /// Album annoncé, et son instant de sortie (minuit à Paris) pour le compte à rebours de l'app.
    upcoming: bool,
    release_at: Option<String>,
}

/// Une sortie est effective à minuit (heure de Paris) le jour de sa date ; `None` quand la date manque ou n'a pas de sens.
pub fn release_moment(date: Option<&str>) -> Option<chrono::DateTime<chrono_tz::Tz>> {
    let day = chrono::NaiveDate::parse_from_str(date?.get(..10)?, "%Y-%m-%d").ok().filter(|d| chrono::Datelike::year(d) >= 1900)?;
    day.and_hms_opt(0, 0, 0)?.and_local_timezone(chrono_tz::Europe::Paris).earliest()
}

impl From<AlbumInfo> for Album {
    fn from(a: AlbumInfo) -> Self {
        let now = chrono::Utc::now();
        let moment = release_moment(a.release_date.as_deref()).filter(|m| *m > now);
        let album_date = a.release_date.clone();
        let tracks = a
            .tracks
            .into_iter()
            .map(|t| {
                // Un titre est sorti quand sa date (à défaut celle de l'album) est passée.
                let out = moment.is_none() || release_moment(t.release_date.as_deref().or(album_date.as_deref())).is_none_or(|m| m <= now);
                let mut track = Track::from(t);
                track.released = out;
                track
            })
            .collect();
        Album {
            source: a.source,
            source_id: a.source_id,
            title: a.title,
            artist: joined_names(&a.artists).unwrap_or(a.artist),
            artists: a.artists,
            artist_source_id: a.artist_source_id,
            year: a.year,
            cover_url: a.cover_url,
            track_count: a.track_count,
            duration_seconds: a.duration_seconds,
            tracks,
            release_date: a.release_date,
            upcoming: moment.is_some(),
            release_at: moment.map(|m| m.to_rfc3339()),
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

#[cfg(test)]
mod tests_sorties {
    use super::*;

    #[test]
    fn album_annonce() {
        let info: AlbumInfo = AlbumInfo { source: "deezer".into(), source_id: "1".into(), title: "A".into(), artist: "B".into(), artist_source_id: None, year: None, cover_url: None, track_count: None, duration_seconds: None, record_type: None, release_date: Some("2999-01-01".into()), tracks: vec![], artists: vec![] };
        let album = Album::from(info.clone());
        assert_eq!((album.upcoming, album.release_at.as_deref()), (true, Some("2999-01-01T00:00:00+01:00")));
        let past = Album::from(AlbumInfo { release_date: Some("2000-06-01".into()), ..info });
        assert_eq!((past.upcoming, past.release_at), (false, None));
    }
}
