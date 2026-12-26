//! Client iTunes / Apple Music (API publique de recherche et de lookup), porté de
//! `app/providers/apple.py`. Les pages de playlists sont lues par `apple_playlist.rs`.

use std::{future::Future, time::Duration};

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

use crate::{
    cache::{Cache, Cached},
    models::{AlbumInfo, ArtistInfo, TrackInfo},
};

// Catalogues essayés pour un identifiant : France d'abord, puis celui par défaut (États-Unis).
const STOREFRONTS: [Option<&str>; 2] = [Some("fr"), None];
static ARTWORK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/\d+x\d+bb\.").unwrap());

#[derive(Debug)]
pub struct AppleError(pub String);

impl std::fmt::Display for AppleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

type Result<T> = std::result::Result<T, AppleError>;

fn err(msg: &str) -> AppleError {
    AppleError(msg.to_owned())
}

fn upsize_artwork(url: Option<&str>) -> Option<String> {
    url.filter(|u| !u.is_empty()).map(|u| ARTWORK.replace(u, "/1000x1000bb.").into_owned())
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Identifiant vrai (ni 0 ni vide) rendu en texte, comme `str(d[k]) if d.get(k)`.
fn id_of(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::Number(n) if n.as_f64() != Some(0.0) => Some(n.to_string()),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn year_from_date(d: Option<String>) -> Option<String> {
    d.filter(|d| d.chars().count() >= 4).map(|d| d.chars().take(4).collect())
}

fn track_from_json(d: &Value) -> Result<TrackInfo> {
    let id = d.get("trackId").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).ok_or_else(|| err("Apple Music : morceau sans identifiant"))?;
    Ok(TrackInfo { release_date: None, popularity: None,
        source: "apple".into(),
        source_id: id,
        title: text(d, "trackName").unwrap_or_else(|| "Titre inconnu".into()),
        artist: text(d, "artistName").unwrap_or_else(|| "Artiste inconnu".into()),
        album: d.get("collectionName").and_then(Value::as_str).map(str::to_owned),
        year: year_from_date(text(d, "releaseDate")),
        duration_seconds: d.get("trackTimeMillis").and_then(Value::as_i64).filter(|m| *m != 0).map(|m| m.div_euclid(1000)),
        cover_url: upsize_artwork(d.get("artworkUrl100").and_then(Value::as_str)),
        artist_source_id: id_of(d, "artistId"),
        album_source_id: id_of(d, "collectionId"),
        preview_url: text(d, "previewUrl"),
        isrc: None,
        bpm: None,
        disc_number: d.get("discNumber").and_then(Value::as_i64).filter(|n| *n != 0),
        track_number: d.get("trackNumber").and_then(Value::as_i64).filter(|n| *n != 0),
        artists: Vec::new(),
    })
}

pub struct Apple {
    http: reqwest::Client,
    lookup_url: String,
    search_url: String,
    cache: Cache,
}

impl Apple {
    pub fn new(base: &str) -> Self {
        let base = base.trim_end_matches('/');
        Apple {
            http: reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("client Apple"),
            lookup_url: format!("{base}/lookup"),
            search_url: format!("{base}/search"),
            cache: Cache::default(),
        }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Morceaux par identifiants, dans l'ordre demandé (lots de 150).
    pub async fn lookup_tracks(&self, ids: &[String], country: &str) -> Result<Vec<TrackInfo>> {
        let mut found = std::collections::HashMap::new();
        for chunk in ids.chunks(150) {
            let params = [("id", chunk.join(",")), ("country", country.to_owned()), ("entity", "song".to_owned())];
            for r in self.results(&self.lookup_url, &params).await? {
                if r["wrapperType"] == "track" && r["trackId"].is_u64() {
                    let track = track_from_json(&r)?;
                    found.insert(track.source_id.clone(), track);
                }
            }
        }
        Ok(ids.iter().filter_map(|i| found.get(i).cloned()).collect())
    }

    async fn results(&self, url: &str, params: &[(&str, String)]) -> Result<Vec<Value>> {
        let resp = self
            .http
            .get(url)
            .query(params)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| AppleError(crate::http::error_text(e)))?;
        let data: Value = resp.json().await.map_err(|e| AppleError(e.to_string()))?;
        Ok(data.get("results").and_then(Value::as_array).cloned().unwrap_or_default())
    }

    /// Par identifiant dans plusieurs catalogues : un titre importé d'une playlist française
    /// n'existe parfois pas dans le catalogue américain (celui par défaut de l'API).
    async fn lookup_any(&self, params: &[(&str, String)]) -> Result<Vec<Value>> {
        let mut results = Vec::new();
        for country in STOREFRONTS {
            let mut p = params.to_vec();
            if let Some(c) = country {
                p.push(("country", c.into()));
            }
            results = self.results(&self.lookup_url, &p).await?;
            if !results.is_empty() {
                return Ok(results);
            }
        }
        Ok(results)
    }

    async fn cached<T: Clone>(
        &self,
        kind: &'static str,
        id: &str,
        pick: fn(&Cached) -> Option<T>,
        wrap: fn(T) -> Cached,
        load: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        self.cache.get_or_load(kind, id, pick, wrap, load).await
    }

    /// Lot de résultats (l'API n'a pas de décalage : l'appelant pagine dedans).
    pub async fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<TrackInfo>> {
        let params = [("term", query.to_owned()), ("entity", "song".into()), ("media", "music".into()), ("limit", limit.to_string())];
        self.results(&self.search_url, &params).await?.iter().filter(|r| r.get("trackId").is_some_and(|i| !i.is_null() && *i != 0)).map(track_from_json).collect()
    }

    pub async fn track(&self, id: &str) -> Result<TrackInfo> {
        self.cached("track", id, |c| if let Cached::Track(t) = c { Some(t.clone()) } else { None }, Cached::Track, async {
            let results = self.lookup_any(&[("id", id.to_owned()), ("entity", "song".into())]).await?;
            for r in &results {
                let found = r.get("trackId").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned));
                if found.as_deref() == Some(id) {
                    return track_from_json(r);
                }
            }
            Err(err("Morceau introuvable sur Apple Music."))
        })
        .await
    }

    pub async fn album(&self, id: &str) -> Result<AlbumInfo> {
        self.cached("album", id, |c| if let Cached::Album(a) = c { Some(a.clone()) } else { None }, Cached::Album, async {
            let results = self.lookup_any(&[("id", id.to_owned()), ("entity", "song".into())]).await?;
            if results.is_empty() {
                return Err(err("Album introuvable sur Apple Music."));
            }
            let collection = results.iter().find(|r| r.get("wrapperType").and_then(Value::as_str) == Some("collection"));
            let tracks = results
                .iter()
                .filter(|r| r.get("wrapperType").and_then(Value::as_str) == Some("track"))
                .map(track_from_json)
                .collect::<Result<Vec<_>>>()?;
            let duration = Some(tracks.iter().map(|t| t.duration_seconds.unwrap_or(0)).sum::<i64>()).filter(|d| *d != 0);
            if let Some(c) = collection {
                return Ok(AlbumInfo {
                    artists: Vec::new(),
                    source: "apple".into(),
                    source_id: id_of(c, "collectionId").ok_or_else(|| err("Apple Music : album sans identifiant"))?,
                    title: text(c, "collectionName").unwrap_or_else(|| "Album inconnu".into()),
                    artist: text(c, "artistName").unwrap_or_else(|| "Artiste inconnu".into()),
                    artist_source_id: id_of(c, "artistId"),
                    year: year_from_date(text(c, "releaseDate")),
                    cover_url: upsize_artwork(c.get("artworkUrl100").and_then(Value::as_str)),
                    track_count: c.get("trackCount").and_then(Value::as_i64),
                    duration_seconds: duration,
                    tracks,
                    record_type: None,
                    release_date: None,
                });
            }
            let first = tracks.first().ok_or_else(|| err("list index out of range"))?.clone();
            Ok(AlbumInfo {
                artists: Vec::new(),
                source: "apple".into(),
                source_id: id.to_owned(),
                title: first.album.filter(|a| !a.is_empty()).unwrap_or_else(|| "Album inconnu".into()),
                artist: first.artist,
                artist_source_id: first.artist_source_id,
                year: first.year,
                cover_url: first.cover_url,
                track_count: Some(tracks.len() as i64),
                duration_seconds: duration,
                tracks,
                record_type: None,
                release_date: None,
            })
        })
        .await
    }

    pub async fn artist(&self, id: &str) -> Result<ArtistInfo> {
        self.cached("artist", id, |c| if let Cached::Artist(a) = c { Some(a.clone()) } else { None }, Cached::Artist, async {
            let results = self.lookup_any(&[("id", id.to_owned()), ("entity", "song".into()), ("limit", "1".into())]).await?;
            let artist = results.first().ok_or_else(|| err("Artiste introuvable sur Apple Music."))?;
            Ok(ArtistInfo {
                source: "apple".into(),
                source_id: id.to_owned(),
                name: text(artist, "artistName").unwrap_or_else(|| "Artiste inconnu".into()),
                picture_url: None,
                fans: None,
            })
        })
        .await
    }

    /// (albums, singles et EP) : un « album » a plus de 3 titres, le reste est un single.
    pub async fn artist_albums(&self, id: &str) -> Result<(Vec<AlbumInfo>, Vec<AlbumInfo>)> {
        self.cached("albums", id, |c| if let Cached::Albums(a) = c { Some(a.clone()) } else { None }, Cached::Albums, async {
            let params = [("id", id.to_owned()), ("entity", "album".into()), ("limit", "100".into())];
            let (mut albums, mut singles) = (Vec::new(), Vec::new());
            for r in self.results(&self.lookup_url, &params).await?.iter().filter(|r| r.get("wrapperType").and_then(Value::as_str) == Some("collection")) {
                let count = r.get("trackCount").and_then(Value::as_i64).unwrap_or(0);
                let info = AlbumInfo {
                    artists: Vec::new(),
                    source: "apple".into(),
                    source_id: id_of(r, "collectionId").ok_or_else(|| err("Apple Music : album sans identifiant"))?,
                    title: text(r, "collectionName").unwrap_or_else(|| "Album inconnu".into()),
                    artist: text(r, "artistName").unwrap_or_else(|| "Artiste inconnu".into()),
                    artist_source_id: Some(id.to_owned()),
                    year: year_from_date(text(r, "releaseDate")),
                    cover_url: upsize_artwork(r.get("artworkUrl100").and_then(Value::as_str)),
                    track_count: r.get("trackCount").and_then(Value::as_i64),
                    duration_seconds: None,
                    tracks: Vec::new(),
                    record_type: None,
                    release_date: None,
                };
                if text(r, "collectionType").is_some_and(|t| t.to_lowercase() == "album") && count > 3 { albums.push(info) } else { singles.push(info) }
            }
            Ok((albums, singles))
        })
        .await
    }

    pub async fn artist_top_tracks(&self, id: &str) -> Result<Vec<TrackInfo>> {
        self.cached("top", id, |c| if let Cached::Tracks(t) = c { Some(t.clone()) } else { None }, Cached::Tracks, async {
            let results = self.lookup_any(&[("id", id.to_owned()), ("entity", "song".into()), ("limit", "25".into())]).await?;
            results.iter().filter(|r| r.get("wrapperType").and_then(Value::as_str) == Some("track")).map(track_from_json).collect()
        })
        .await
    }
}
