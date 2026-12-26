//! Fiches de titres YouTube (`providers/youtube.py::get_video_info`, via yt-dlp) et SoundCloud
//! (`providers/soundcloud.py::get_track`, API publique avec le `client_id` du site) : ce que `lookup.get_track`
//! lit pour un titre qui n'existe que là.

#![allow(dead_code)] // branché par le groupe lecture (étape 3b-3)

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::{import_playlist::ExternalPlaylist, models::TrackInfo, ytdlp::Ytdlp};

/// Au-delà, l'import est partiel (et le dit).
const SC_MAX_TRACKS: usize = 1000;
/// Titres complétés par requête (`/tracks?ids=`), limite de l'API.
const SC_BATCH: usize = 50;

const API_BASE: &str = "https://api-v2.soundcloud.com";
const SITE: &str = "https://soundcloud.com";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

static SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<script[^>]+src="(https://a-v2\.sndcdn\.com/assets/[^"]+\.js)""#).unwrap());
static CLIENT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"client_id\s*:\s*"([0-9a-zA-Z]{32})""#).unwrap());
/// Mentions de téléchargement gratuit, très courantes dans les titres SoundCloud : « (FREE DL) », « [BUY = FREE DOWNLOAD] »…
static TITLE_NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*[\(\[][^\)\]]*\b(?:free\s*(?:dl|download)|buy\s*(?:=|for)?\s*free|out\s+now)\b[^\)\]]*[\)\]]").unwrap()
});

#[derive(Debug)]
pub struct MediaError(pub String);

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|x| !x.is_empty()).map(str::to_owned)
}

/// `_track_from_entry` : métadonnées yt-dlp d'une vidéo.
pub fn track_from_entry(entry: &Value) -> TrackInfo {
    let cover = entry.get("thumbnails").and_then(Value::as_array).and_then(|t| t.last()).and_then(|t| t.get("url")).and_then(Value::as_str).map(str::to_owned);
    let year = entry.get("release_year").filter(|y| !y.is_null() && **y != 0).map(|y| y.as_str().map_or_else(|| y.to_string(), str::to_owned));
    TrackInfo { release_date: None, popularity: None,
        source: "youtube".into(),
        source_id: s(entry, "id").unwrap_or_default(),
        title: s(entry, "track").or_else(|| s(entry, "title")).unwrap_or_else(|| "Titre inconnu".into()),
        artist: s(entry, "artist").or_else(|| s(entry, "channel")).or_else(|| s(entry, "uploader")).unwrap_or_else(|| "Chaîne inconnue".into()),
        album: entry.get("album").and_then(Value::as_str).map(str::to_owned),
        year,
        duration_seconds: entry.get("duration").and_then(Value::as_f64).filter(|d| *d != 0.0).map(|d| d as i64),
        cover_url: cover.or_else(|| s(entry, "thumbnail")),
        artist_source_id: None,
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    }
}

/// Playlist YouTube à importer : YouTube Music d'abord (titre, artistes et album propres), sinon yt-dlp.
pub async fn youtube_playlist_for_import(ytmusic: &crate::ytmusic::YtMusic, ytdlp: Option<&Ytdlp>, id: &str) -> Result<ExternalPlaylist, MediaError> {
    const MAX: usize = 1000;
    match ytmusic.playlist(id, MAX).await {
        Ok(p) if !p.tracks.is_empty() => return Ok(p),
        Ok(_) => {}
        Err(e) => tracing::info!("Playlist {id} illisible via YouTube Music ({e}) : essai avec yt-dlp"),
    }
    let empty = || MediaError("Playlist YouTube vide, privée ou introuvable.".into());
    let album = youtube_playlist_info(ytdlp.ok_or_else(empty)?, id).await?;
    let tracks: Vec<TrackInfo> = album
        .tracks
        .into_iter()
        .take(MAX)
        .filter(|t| !t.source_id.is_empty())
        .map(|mut t| {
            (t.title, t.artist) = split_video_title(&t.title, &t.artist);
            t
        })
        .collect();
    if tracks.is_empty() {
        return Err(empty());
    }
    Ok(ExternalPlaylist { name: album.title, description: None, cover_url: album.cover_url, tracks, note: None })
}

/// Résultat de la recherche YouTube brute (`_search_tracks_ytdlp_sync`) : métadonnées plus pauvres que YouTube Music.
pub fn track_from_search(entry: &Value) -> Option<TrackInfo> {
    let text = |k: &str| entry[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    Some(TrackInfo { release_date: None, popularity: None,
        source: "youtube".into(),
        source_id: text("id")?,
        title: text("title").unwrap_or_else(|| "Titre inconnu".into()),
        artist: text("channel").or_else(|| text("uploader")).unwrap_or_else(|| "Chaîne inconnue".into()),
        album: None,
        year: None,
        duration_seconds: entry["duration"].as_f64().filter(|d| *d != 0.0).map(|d| d as i64),
        cover_url: entry["thumbnails"].as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(str::to_owned),
        artist_source_id: text("channel_id").or_else(|| text("uploader_id")),
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    })
}

/// « Artiste - Titre (Clip officiel) » publié par « ArtisteVEVO » → (« Titre », « Artiste ») : ce qu'il faut pour retrouver le morceau.
pub fn split_video_title(title: &str, channel: &str) -> (String, String) {
    static NOISE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\s*[\(\[][^\)\]]*\b(?:official|officiel(?:le)?|clip|video|vidéo|lyrics?|paroles|audio|visuali[sz]er|hd|4k|mv)\b[^\)\]]*[\)\]]").unwrap()
    });
    let clean = NOISE.replace_all(title, "").trim().to_owned();
    let title = match (clean.is_empty(), title.is_empty()) {
        (false, _) => clean,
        (true, false) => title.to_owned(),
        (true, true) => "Titre inconnu".to_owned(),
    };
    if let Some((left, right)) = title.split_once(" - ") {
        let (left, right) = (left.trim(), right.trim());
        if !left.is_empty() && !right.is_empty() {
            return (right.to_owned(), left.to_owned());
        }
    }
    let channel = channel.trim();
    let artist = match channel.strip_suffix("Topic").map(str::trim_end).and_then(|c| c.strip_suffix('-')) {
        Some(c) => c.trim_end(),
        None => channel,
    };
    let artist = artist.strip_suffix("VEVO").unwrap_or(artist).trim();
    (title, if artist.is_empty() { "Artiste inconnu".to_owned() } else { artist.to_owned() })
}

pub async fn youtube_video_info(ytdlp: &Ytdlp, video_id: &str) -> Result<TrackInfo, MediaError> {
    let entry = ytdlp.info(&format!("https://www.youtube.com/watch?v={video_id}")).await.map_err(|_| MediaError("Vidéo YouTube indisponible.".into()))?;
    Ok(track_from_entry(&entry))
}

/// Playlist YouTube comme un album (`youtube.get_playlist_info`) : les titres de la page, sans nettoyage.
pub async fn youtube_playlist_info(ytdlp: &Ytdlp, playlist_id: &str) -> Result<crate::models::AlbumInfo, MediaError> {
    let entry = ytdlp.playlist_flat(playlist_id).await.map_err(|_| MediaError("Playlist YouTube indisponible.".into()))?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let tracks: Vec<TrackInfo> = entry
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|i| i.is_object())
        .map(|item| TrackInfo { release_date: None, popularity: None,
            source: "youtube".into(),
            source_id: text(item, "id").unwrap_or_default(),
            title: text(item, "title").unwrap_or_else(|| "Titre inconnu".into()),
            artist: text(item, "uploader").or_else(|| text(item, "channel")).unwrap_or_else(|| "Chaîne inconnue".into()),
            album: None,
            year: None,
            duration_seconds: item.get("duration").and_then(Value::as_f64).filter(|d| *d != 0.0).map(|d| d as i64),
            cover_url: item.get("thumbnails").and_then(Value::as_array).filter(|t| !t.is_empty()).and_then(|t| t.last()).and_then(|t| t.get("url")).and_then(Value::as_str).map(str::to_owned),
            artist_source_id: None,
            album_source_id: None,
            preview_url: None,
            isrc: None,
            bpm: None,
            disc_number: None,
            track_number: None,
            artists: Vec::new(),
        })
        .collect();
    let total: i64 = tracks.iter().map(|t| t.duration_seconds.unwrap_or(0)).sum();
    Ok(crate::models::AlbumInfo {
        artists: Vec::new(),
        source: "youtube".into(),
        source_id: playlist_id.to_owned(),
        title: text(&entry, "title").unwrap_or_else(|| "Playlist YouTube".into()),
        artist: text(&entry, "uploader").or_else(|| text(&entry, "channel")).unwrap_or_else(|| "YouTube".into()),
        artist_source_id: None,
        year: None,
        cover_url: tracks.first().and_then(|t| t.cover_url.clone()),
        track_count: Some(tracks.len() as i64),
        duration_seconds: (total != 0).then_some(total),
        tracks,
        record_type: None,
        release_date: None,
    })
}

/// `track_from_api` : titre de l'API SoundCloud. L'artiste vient des métadonnées de l'éditeur, sinon d'un
/// « Artiste - Titre » dans le titre, sinon du compte qui l'a publié.
pub fn soundcloud_track(data: &Value) -> TrackInfo {
    let raw_title = data.get("title").and_then(Value::as_str).unwrap_or("");
    let cleaned = TITLE_NOISE.replace_all(raw_title, "").trim().to_owned();
    let mut title = if cleaned.is_empty() { "Titre inconnu".to_owned() } else { cleaned };
    let meta = data.get("publisher_metadata").filter(|m| m.is_object()).unwrap_or(&Value::Null);
    let user = data.get("user").filter(|m| m.is_object()).unwrap_or(&Value::Null);
    let mut artist = s(meta, "artist").map(|a| a.trim().to_owned()).unwrap_or_default();
    if artist.is_empty() {
        if let Some((a, t)) = title.split_once(" - ") {
            artist = a.trim().to_owned();
            title = t.trim().to_owned();
        }
    }
    if artist.is_empty() {
        artist = s(user, "username").unwrap_or_else(|| "Artiste inconnu".into());
    }
    let artwork = s(data, "artwork_url").or_else(|| s(user, "avatar_url")).map(|a| a.replace("-large.", "-t500x500."));
    let created = s(data, "release_date").or_else(|| s(data, "created_at")).unwrap_or_default();
    let year: String = created.chars().take(4).collect();
    TrackInfo { release_date: None, popularity: None,
        source: "soundcloud".into(),
        source_id: data.get("id").filter(|i| !i.is_null() && **i != 0).map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned)).unwrap_or_default(),
        title,
        artist,
        album: s(meta, "album_title"),
        year: (year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit())).then_some(year),
        // `round` de Python : au pair le plus proche.
        duration_seconds: data.get("duration").and_then(Value::as_f64).filter(|d| *d != 0.0).map(|d| (d / 1000.0).round_ties_even() as i64),
        cover_url: artwork,
        artist_source_id: None,
        album_source_id: None,
        preview_url: None,
        isrc: s(meta, "isrc"),
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    }
}

/// Client SoundCloud : le `client_id` est celui que le site utilise lui-même (lu dans ses scripts, comme yt-dlp),
/// gardé, et relu si SoundCloud le refuse (il change de temps en temps).
pub struct Soundcloud {
    http: reqwest::Client,
    client_id: Mutex<Option<String>>,
    api_base: String,
    site: String,
}

impl Soundcloud {
    pub fn new() -> Self {
        Self::with_bases(API_BASE, SITE)
    }

    pub fn with_bases(api_base: &str, site: &str) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent(USER_AGENT).build().expect("client SoundCloud");
        Soundcloud { http, client_id: Mutex::new(None), api_base: api_base.trim_end_matches('/').to_owned(), site: site.trim_end_matches('/').to_owned() }
    }

    async fn find_client_id(&self) -> Result<String, MediaError> {
        let unreachable = |e: reqwest::Error| MediaError(format!("SoundCloud injoignable : {}", e.without_url()));
        let home = self.http.get(format!("{}/", self.site)).send().await.map_err(unreachable)?.text().await.map_err(unreachable)?;
        for script in SCRIPT.captures_iter(&home).map(|c| c[1].to_owned()).collect::<Vec<_>>().into_iter().rev() {
            let body = self.http.get(&script).send().await.map_err(unreachable)?.text().await.map_err(unreachable)?;
            if let Some(m) = CLIENT_ID.captures(&body) {
                return Ok(m[1].to_owned());
            }
        }
        Err(MediaError("SoundCloud a changé : identifiant d'application introuvable.".into()))
    }

    async fn api(&self, path: &str) -> Result<Value, MediaError> {
        self.api_q(path, &[]).await
    }

    /// `path` : chemin de l'API, ou adresse complète (`next_href` d'une page de résultats).
    async fn api_q(&self, path: &str, params: &[(&str, String)]) -> Result<Value, MediaError> {
        for attempt in 1..=2 {
            let id = {
                let mut known = self.client_id.lock().await;
                if known.is_none() {
                    *known = Some(self.find_client_id().await?);
                }
                known.clone().unwrap_or_default()
            };
            let url = if path.starts_with("http") { path.to_owned() } else { format!("{}{path}", self.api_base) };
            let resp = self.http.get(url).query(params).query(&[("client_id", id.as_str())]).send().await.map_err(|e| MediaError(format!("SoundCloud injoignable : {}", e.without_url())))?;
            match resp.status().as_u16() {
                401 | 403 if attempt == 1 => {
                    *self.client_id.lock().await = None; // identifiant périmé : on le relit
                    continue;
                }
                404 => return Err(MediaError("Introuvable sur SoundCloud (privé ou supprimé ?).".into())),
                200 => return resp.json().await.map_err(|e| MediaError(e.to_string())),
                other => return Err(MediaError(format!("SoundCloud a répondu {other}"))),
            }
        }
        Err(MediaError("SoundCloud refuse l'accès.".into()))
    }

    pub async fn track(&self, track_id: &str) -> Result<TrackInfo, MediaError> {
        Ok(soundcloud_track(&self.api(&format!("/tracks/{track_id}")).await?))
    }

    pub async fn track_by_url(&self, url: &str) -> Result<TrackInfo, MediaError> {
        let data = self.resolve(url).await?;
        if data.get("kind").and_then(Value::as_str) != Some("track") {
            return Err(MediaError("Ce lien SoundCloud n'est pas un titre.".into()));
        }
        Ok(soundcloud_track(&data))
    }

    async fn resolve(&self, url: &str) -> Result<Value, MediaError> {
        self.api_q("/resolve", &[("url", url.to_owned())]).await
    }

    /// Les playlists ne donnent le détail que des premiers titres : les autres (identifiant seul) sont complétés par lots.
    async fn complete(&self, partial: &[Value]) -> Result<Vec<Value>, MediaError> {
        let has_title = |t: &Value| t.get("title").is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
        let id_of = |t: &Value| t.get("id").filter(|i| !i.is_null() && **i != 0).map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned));
        let missing: Vec<String> = partial.iter().filter(|t| !has_title(t)).filter_map(id_of).collect();
        let mut full: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
        for batch in missing.chunks(SC_BATCH) {
            let found = self.api_q("/tracks", &[("ids", batch.join(","))]).await?;
            for item in found.as_array().into_iter().flatten() {
                if let Some(id) = item.get("id").map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned)) {
                    full.insert(id, item.clone());
                }
            }
        }
        Ok(partial
            .iter()
            .filter_map(|t| match id_of(t).and_then(|id| full.get(&id)) {
                Some(f) => Some(f.clone()),
                None => has_title(t).then(|| t.clone()),
            })
            .collect())
    }

    /// Playlist (« set ») SoundCloud pour l'import.
    pub async fn playlist(&self, url: &str) -> Result<ExternalPlaylist, MediaError> {
        let data = self.resolve(url).await?;
        if !matches!(data.get("kind").and_then(Value::as_str), Some("playlist" | "system-playlist")) {
            return Err(MediaError("Ce lien SoundCloud n'est pas une playlist.".into()));
        }
        let raw: Vec<Value> = data.get("tracks").and_then(Value::as_array).map(|t| t.iter().take(SC_MAX_TRACKS).cloned().collect()).unwrap_or_default();
        let tracks: Vec<TrackInfo> = self.complete(&raw).await?.iter().map(soundcloud_track).collect();
        let count = data.get("track_count").and_then(Value::as_i64).filter(|c| *c != 0).unwrap_or(tracks.len() as i64);
        let artwork = s(&data, "artwork_url").unwrap_or_default().replace("-large.", "-t500x500.");
        Ok(ExternalPlaylist {
            name: s(&data, "title").unwrap_or_else(|| "Playlist SoundCloud".into()),
            description: s(&data, "description"),
            cover_url: if artwork.is_empty() { tracks.first().and_then(|t| t.cover_url.clone()) } else { Some(artwork) },
            note: (count > SC_MAX_TRACKS as i64).then(|| format!("Import partiel : les {SC_MAX_TRACKS} premiers titres sur {count}.")),
            tracks,
        })
    }

    /// Titres aimés (publics) d'un compte, du plus récent au plus ancien.
    pub async fn likes(&self, url: &str) -> Result<ExternalPlaylist, MediaError> {
        let trimmed = url.split('?').next().unwrap_or("").trim_end_matches('/');
        let profile = trimmed.strip_suffix("/likes").unwrap_or(trimmed);
        let user = self.resolve(profile).await?;
        if user.get("kind").and_then(Value::as_str) != Some("user") {
            return Err(MediaError("Compte SoundCloud introuvable.".into()));
        }
        let user_id = user.get("id").map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned)).unwrap_or_default();
        let mut tracks: Vec<TrackInfo> = Vec::new();
        let mut page = Some(self.api_q(&format!("/users/{user_id}/likes"), &[("limit", "200".into())]).await?);
        let mut truncated = false;
        while let Some(p) = page {
            for like in p.get("collection").and_then(Value::as_array).into_iter().flatten() {
                if let Some(t) = like.get("track").filter(|t| !t.is_null() && !t.as_object().is_some_and(|o| o.is_empty())) {
                    tracks.push(soundcloud_track(t));
                }
            }
            let next = p.get("next_href").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned);
            if tracks.len() >= SC_MAX_TRACKS {
                truncated = next.is_some() || tracks.len() > SC_MAX_TRACKS;
                tracks.truncate(SC_MAX_TRACKS);
                break;
            }
            page = match next {
                Some(n) => Some(self.api_q(&n, &[]).await?),
                None => None,
            };
        }
        let avatar = s(&user, "avatar_url").unwrap_or_default().replace("-large.", "-t500x500.");
        Ok(ExternalPlaylist {
            name: format!("Likes de {}", s(&user, "username").unwrap_or_else(|| "SoundCloud".into())),
            description: None,
            cover_url: (!avatar.is_empty()).then_some(avatar),
            note: truncated.then(|| format!("Import partiel : les {SC_MAX_TRACKS} likes les plus récents.")),
            tracks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn youtube_comme_python() {
        // Valeurs lues dans `_track_from_entry` de Python.
        let t = track_from_entry(&json!({"id": "abc", "title": "T", "uploader": "U", "duration": 213.7, "release_year": 2019, "thumbnails": [{"url": "a"}, {"url": "b"}]}));
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.year.as_deref(), t.duration_seconds, t.cover_url.as_deref()), ("T", "U", Some("2019"), Some(213), Some("b")));
        let t = track_from_entry(&json!({"id": "x", "track": "Vrai titre", "title": "Clip", "artist": "Art", "channel": "Chaîne", "album": "Alb", "thumbnail": "u"}));
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_deref(), t.cover_url.as_deref(), t.year), ("Vrai titre", "Art", Some("Alb"), Some("u"), None));
        assert_eq!(track_from_entry(&json!({})).title, "Titre inconnu");
    }

    #[test]
    fn soundcloud_comme_python() {
        let t = soundcloud_track(&json!({"id": 12, "title": "Artiste - Mon titre (FREE DL)", "duration": 2500, "created_at": "2021-03-04T10:00:00Z",
            "artwork_url": "http://i/x-large.jpg", "user": {"username": "compte"}, "publisher_metadata": {"isrc": "FR1"}}));
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.year.as_deref(), t.duration_seconds, t.cover_url.as_deref(), t.isrc.as_deref()), ("Mon titre", "Artiste", Some("2021"), Some(2), Some("http://i/x-t500x500.jpg"), Some("FR1")));
        let t = soundcloud_track(&json!({"id": 1, "title": "Sans tiret", "duration": 3500, "user": {"username": "compte", "avatar_url": "http://a-large.png"}, "publisher_metadata": {"artist": " Éditeur ", "album_title": "Alb"}}));
        assert_eq!((t.artist.as_str(), t.album.as_deref(), t.duration_seconds, t.cover_url.as_deref(), t.year), ("Éditeur", Some("Alb"), Some(4), Some("http://a-t500x500.png"), None));
    }
}

#[cfg(test)]
mod title_tests {
    use super::split_video_title as split;

    #[test]
    fn titres_de_videos_comme_python() {
        let s = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(split("Stromae - Papaoutai (Clip officiel)", "StromaeVEVO"), s("Papaoutai", "Stromae"));
        assert_eq!(split("Layla [Official Video]", "PNL - Topic"), s("Layla", "PNL"));
        assert_eq!(split("(Audio)", "ZiakVEVO"), s("(Audio)", "Ziak"));
        assert_eq!(split("", ""), s("Titre inconnu", "Artiste inconnu"));
    }
}
