//! Client Deezer et lecture du catalogue, portés de `app/providers/deezer.py` et
//! `app/bot/lookup.py` (fiches gardées 6 h en mémoire, comme `lookup._cached`).

use std::{collections::HashSet, future::Future, time::Duration};

use futures_util::{StreamExt, stream};
use serde_json::Value;
use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class};

use crate::{
    cache::{Cache, Cached},
    models::{AlbumInfo, ArtistInfo, TrackInfo},
};

// Les titres imbriqués dans /album/<id> n'ont ni disque ni feats : on relit chaque
// fiche (Deezer limite à 50 requêtes / 5 s) — étalé, plafonné en nombre et en temps.
const ALBUM_DETAIL_MAX_TRACKS: usize = 100;
const ALBUM_DETAIL_CONCURRENCY: usize = 4;
const ALBUM_DETAIL_PAUSE: Duration = Duration::from_millis(300);
const ALBUM_DETAIL_BUDGET: Duration = Duration::from_secs(12);

#[derive(Debug)]
pub struct DeezerError(pub String);

impl std::fmt::Display for DeezerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

type Result<T> = std::result::Result<T, DeezerError>;

/// `{"type": …, "message": "…", "code": 501}` → « Deezer : … (code 501) ».
fn error_message(error: &Value) -> String {
    if let Some(o) = error.as_object() {
        let message = text(error, "message").or_else(|| text(error, "type")).unwrap_or_else(|| "erreur inconnue".into());
        return match o.get("code").filter(|c| !c.is_null()) {
            Some(code) => format!("Deezer : {message} (code {})", scalar(code)),
            None => format!("Deezer : {message}"),
        };
    }
    format!("Deezer : {}", scalar(error))
}

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Chaîne non vide (`d.get(k) or …` côté Python).
fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Identifiant vrai (ni 0, ni vide, ni null) rendu en texte, comme `str(d["id"]) if d.get("id")`.
fn truthy_id(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Number(n) if n.as_f64() != Some(0.0) => Some(n.to_string()),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn int(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(Value::as_i64)
}

fn obj<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).filter(|o| o.is_object()).unwrap_or(&Value::Null)
}

/// Nom comparable, sans casse, accents, espaces ni ponctuation.
pub fn artist_key(name: &str) -> String {
    name.to_lowercase().nfkd().filter(|c| c.is_alphanumeric() && canonical_combining_class(*c) == 0).collect()
}

fn year_from_date(date: Option<String>) -> Option<String> {
    date.filter(|d| d.chars().count() >= 4).map(|d| d.chars().take(4).collect())
}

/// Plus grande image disponible (`_xl` = 1000 px).
fn largest_image(d: &Value, prefix: &str) -> Option<String> {
    // Album annoncé sans pochette : Deezer donne une adresse au hash vide (`/cover//1000x1000…`), qui n'affiche rien.
    ["xl", "big", "medium"].iter().find_map(|s| text(d, &format!("{prefix}_{s}"))).filter(|u| !u.contains(&format!("/{prefix}//")))
}

fn contributors(d: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for c in d.get("contributors").and_then(Value::as_array).into_iter().flatten() {
        let name = text(c, "name").map(|n| n.trim().to_owned()).unwrap_or_default();
        let key = artist_key(&name);
        if name.is_empty() || !seen.insert(key) {
            continue;
        }
        let role = if text(c, "role").is_some_and(|r| r.to_lowercase().starts_with("feat")) { "featured" } else { "main" };
        out.push(serde_json::json!({ "name": name, "source_id": truthy_id(c.get("id")), "role": role }));
    }
    out
}

fn track_from_json(d: &Value) -> Result<TrackInfo> {
    let id = truthy_id(d.get("id")).or_else(|| d.get("id").map(scalar)).ok_or_else(|| DeezerError("Deezer : titre sans identifiant".into()))?;
    let (album, artist) = (obj(d, "album"), obj(d, "artist"));
    Ok(TrackInfo {
        release_date: text(d, "release_date").or_else(|| text(album, "release_date")),
        popularity: int(d, "rank").filter(|r| *r > 0),
        source: "deezer".into(),
        source_id: id,
        title: text(d, "title").or_else(|| text(d, "title_short")).unwrap_or_else(|| "Titre inconnu".into()),
        artist: text(artist, "name").unwrap_or_else(|| "Artiste inconnu".into()),
        album: album.get("title").and_then(Value::as_str).map(str::to_owned),
        year: year_from_date(text(album, "release_date").or_else(|| text(d, "release_date"))),
        duration_seconds: int(d, "duration"),
        cover_url: largest_image(album, "cover"),
        artist_source_id: truthy_id(artist.get("id")),
        album_source_id: truthy_id(album.get("id")),
        preview_url: text(d, "preview"),
        isrc: text(d, "isrc"),
        bpm: d.get("bpm").and_then(Value::as_f64).filter(|b| *b > 0.0),
        disc_number: int(d, "disk_number").filter(|n| *n != 0),
        track_number: int(d, "track_position").filter(|n| *n != 0),
        artists: contributors(d),
    })
}

/// Les artistes d'un album en commun, le principal en tête ; vide quand il n'y en a qu'un (les invités ne comptent pas).
fn shared_artists(d: &Value) -> Vec<Value> {
    let mut all = contributors(d);
    all.retain(|a| a["role"] == "main");
    let first = text(obj(d, "artist"), "name").map(|n| artist_key(&n));
    let Some(at) = all.iter().position(|a| a["name"].as_str().map(artist_key) == first) else { return Vec::new() };
    all[..=at].rotate_right(1);
    if all.len() > 1 { all } else { Vec::new() }
}

fn album_from_json(d: &Value, tracks: Vec<TrackInfo>) -> Result<AlbumInfo> {
    let artist = obj(d, "artist");
    Ok(AlbumInfo {
        source: "deezer".into(),
        source_id: truthy_id(d.get("id")).ok_or_else(|| DeezerError("Deezer : album sans identifiant".into()))?,
        title: text(d, "title").unwrap_or_else(|| "Album inconnu".into()),
        artist: text(artist, "name").unwrap_or_else(|| "Artiste inconnu".into()),
        artist_source_id: truthy_id(artist.get("id")),
        year: year_from_date(text(d, "release_date")),
        cover_url: largest_image(d, "cover"),
        track_count: int(d, "nb_tracks"),
        duration_seconds: int(d, "duration"),
        tracks,
        record_type: text(d, "record_type"),
        release_date: d.get("release_date").and_then(Value::as_str).map(str::to_owned),
        artists: shared_artists(d),
    })
}

fn artist_from_json(d: &Value) -> Result<ArtistInfo> {
    Ok(ArtistInfo {
        source: "deezer".into(),
        source_id: truthy_id(d.get("id")).ok_or_else(|| DeezerError("Deezer : artiste sans identifiant".into()))?,
        name: text(d, "name").unwrap_or_else(|| "Artiste inconnu".into()),
        picture_url: largest_image(d, "picture"),
        fans: int(d, "nb_fan"),
    })
}

fn data(v: &Value) -> impl Iterator<Item = &Value> {
    v.get("data").and_then(Value::as_array).into_iter().flatten()
}

pub struct AlbumMeta {
    pub label: Option<String>,
    pub release_date: Option<String>,
    pub genres: Vec<String>,
}

/// Quota de Deezer : 50 requêtes / 5 s par adresse. Une recherche en lance une quinzaine : on reste sous 40 / 5 s et on retente les
/// échecs passagers, sinon Deezer répond « Quota limit exceeded » et la recherche retombe sur Apple sans le titre célèbre cherché.
const RATE_MAX: usize = 40;
const RATE_WINDOW: Duration = Duration::from_secs(5);
const RETRY_DELAYS: [Duration; 2] = [Duration::from_millis(700), Duration::from_millis(1600)];

pub struct Deezer {
    sent: tokio::sync::Mutex<std::collections::VecDeque<std::time::Instant>>,
    http: reqwest::Client,
    base: String,
    cache: Cache,
}

/// Segment d'adresse : ce que httpx laisse tel quel (lettres, chiffres, `-._~:@`).
fn segment(s: &str) -> String {
    s.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-._~:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

impl Deezer {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("client Deezer");
        Deezer { sent: Default::default(), http, base: base.trim_end_matches('/').to_owned(), cache: Cache::default() }
    }

    /// Attend, au besoin, pour rester sous `RATE_MAX` requêtes par `RATE_WINDOW`.
    async fn throttle(&self) {
        let mut sent = self.sent.lock().await;
        loop {
            while sent.front().is_some_and(|at| at.elapsed() >= RATE_WINDOW) {
                sent.pop_front();
            }
            if sent.len() < RATE_MAX {
                sent.push_back(std::time::Instant::now());
                return;
            }
            let wait = sent.front().map_or(RATE_WINDOW, |at| RATE_WINDOW.saturating_sub(at.elapsed()));
            tokio::time::sleep(wait + Duration::from_millis(10)).await;
        }
    }

    /// Un essai ; le booléen dit si l'échec est passager (quota, panne, coupure) et mérite d'être retenté.
    async fn get_once(&self, path: &str, params: &[(&str, String)]) -> std::result::Result<Value, (DeezerError, bool)> {
        self.throttle().await;
        let resp = self.http.get(format!("{}{path}", self.base)).query(params).send().await.map_err(|e| (DeezerError(crate::http::error_text(e)), true))?;
        let status = resp.status().as_u16();
        let resp = resp.error_for_status().map_err(|e| (DeezerError(crate::http::error_text(e)), status == 429 || status >= 500))?;
        let data: Value = resp.json().await.map_err(|e| (DeezerError(e.to_string()), false))?;
        match data.get("error").filter(|e| !e.is_null() && *e != &Value::Bool(false) && *e != &Value::String(String::new())) {
            // 4 = quota dépassé, 700 = service indisponible.
            Some(error) => Err((DeezerError(error_message(error)), matches!(error["code"].as_i64(), Some(4 | 700)))),
            None => Ok(data),
        }
    }

    async fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        for delay in RETRY_DELAYS {
            match self.get_once(path, params).await {
                Err((e, true)) => {
                    tracing::info!("Deezer {path} : {e}, nouvel essai");
                    tokio::time::sleep(delay).await;
                }
                other => return other.map_err(|(e, _)| e),
            }
        }
        self.get_once(path, params).await.map_err(|(e, _)| e)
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

    pub async fn track(&self, id: &str) -> Result<TrackInfo> {
        self.cached("track", id, |c| if let Cached::Track(t) = c { Some(t.clone()) } else { None }, Cached::Track, async {
            track_from_json(&self.get(&format!("/track/{}", segment(id)), &[]).await?)
        })
        .await
    }

    /// Les artistes d'un album en commun (voir `shared_artists`), sans charger ses titres un par un.
    pub async fn album_artists(&self, id: &str) -> Result<Vec<Value>> {
        self.cached("album-artists", id, |c| if let Cached::Names(a) = c { Some(a.clone()) } else { None }, Cached::Names, async {
            Ok(shared_artists(&self.get(&format!("/album/{}", segment(id)), &[]).await?))
        })
        .await
    }

    pub async fn album(&self, id: &str) -> Result<AlbumInfo> {
        self.cached("album", id, |c| if let Cached::Album(a) = c { Some(a.clone()) } else { None }, Cached::Album, async {
            let d = self.get(&format!("/album/{}", segment(id)), &[]).await?;
            let mut tracks = Vec::new();
            let mut embedded: Vec<Value> = data(d.get("tracks").unwrap_or(&Value::Null)).into_iter().cloned().collect();
            // `/album/<id>` n'imbrique que 25 titres : au-delà, la liste complète est ailleurs.
            if int(&d, "nb_tracks").is_some_and(|n| (embedded.len() as i64) < n) {
                if let Ok(full) = self.get(&format!("/album/{}/tracks", segment(id)), &[("limit", "500".to_owned())]).await {
                    let all: Vec<Value> = data(&full).into_iter().cloned().collect();
                    if !all.is_empty() {
                        embedded = all;
                    }
                }
            }
            for t in &embedded {
                // Les titres imbriqués n'ont pas d'objet album complet.
                let mut merged = t.clone();
                merged["album"] = serde_json::json!({
                    "id": d.get("id"), "title": d.get("title"), "cover_medium": d.get("cover_medium"),
                    "cover_big": d.get("cover_big"), "cover_xl": d.get("cover_xl"), "release_date": d.get("release_date"),
                });
                tracks.push(track_from_json(&merged)?);
            }
            self.add_track_details(&mut tracks).await;
            album_from_json(&d, tracks)
        })
        .await
    }

    /// Disque, position et artistes crédités lus sur la fiche de chaque titre. Au
    /// mieux : un titre dont la fiche ne répond pas reste tel quel.
    async fn add_track_details(&self, tracks: &mut [TrackInfo]) {
        if tracks.is_empty() || tracks.len() > ALBUM_DETAIL_MAX_TRACKS {
            return;
        }
        let ids: Vec<String> = tracks.iter().map(|t| t.source_id.clone()).collect();
        let mut fetched = stream::iter(ids.into_iter().enumerate())
            .map(|(i, id)| async move {
                let full = match self.get(&format!("/track/{}", segment(&id)), &[]).await {
                    Ok(v) => track_from_json(&v).ok(),
                    Err(_) => None,
                };
                tokio::time::sleep(ALBUM_DETAIL_PAUSE).await;
                (i, full)
            })
            .buffer_unordered(ALBUM_DETAIL_CONCURRENCY);
        let deadline = tokio::time::Instant::now() + ALBUM_DETAIL_BUDGET;
        while let Ok(Some((i, full))) = tokio::time::timeout_at(deadline, fetched.next()).await {
            if let Some(full) = full {
                let t = &mut tracks[i];
                t.disc_number = full.disc_number;
                t.track_number = full.track_number;
                t.artists = full.artists;
                t.isrc = t.isrc.take().or(full.isrc);
                // Un titre sorti avant son album (single) garde sa propre date.
                t.release_date = full.release_date.or(t.release_date.take());
                t.bpm = t.bpm.or(full.bpm);
            }
        }
        // Titres sans fiche : ils suivent le disque du précédent.
        let mut disc = None;
        for t in tracks.iter_mut() {
            match t.disc_number {
                Some(d) => disc = Some(d),
                None => t.disc_number = disc,
            }
        }
    }

    /// Playlist présentée comme un album : le créateur tient le rôle de l'artiste.
    pub async fn playlist(&self, id: &str) -> Result<AlbumInfo> {
        let d = self.get(&format!("/playlist/{}", segment(id)), &[]).await?;
        let tracks = data(d.get("tracks").unwrap_or(&Value::Null)).map(track_from_json).collect::<Result<Vec<_>>>()?;
        let count = int(&d, "nb_tracks").filter(|n| *n != 0).unwrap_or(tracks.len() as i64);
        Ok(AlbumInfo {
            source: "deezer".into(),
            source_id: truthy_id(d.get("id")).ok_or_else(|| DeezerError("Deezer : playlist sans identifiant".into()))?,
            title: text(&d, "title").unwrap_or_else(|| "Playlist".into()),
            artist: text(obj(&d, "creator"), "name").unwrap_or_else(|| "Playlist".into()),
            artist_source_id: None,
            year: None,
            cover_url: largest_image(&d, "picture"),
            track_count: Some(count),
            duration_seconds: int(&d, "duration"),
            tracks,
            record_type: None,
            release_date: None,
            artists: Vec::new(),
        })
    }

    /// Playlist complète pour l'import (au-delà des ~400 titres de `/playlist/{id}`), page par page.
    pub async fn playlist_for_import(&self, id: &str) -> Result<crate::import_playlist::ExternalPlaylist> {
        const MAX_TRACKS: usize = 1000;
        let d = self.get(&format!("/playlist/{}", segment(id)), &[]).await?;
        let mut tracks = Vec::new();
        let mut index = 0usize;
        while tracks.len() < MAX_TRACKS {
            let page = self.get(&format!("/playlist/{}/tracks", segment(id)), &[("index", index.to_string()), ("limit", "100".into())]).await?;
            let items: Vec<&Value> = data(&page).collect();
            for t in &items {
                if truthy_id(t.get("id")).is_some() {
                    tracks.push(track_from_json(t)?);
                }
            }
            let has_next = page.get("next").is_some_and(|n| !n.is_null() && n.as_str() != Some(""));
            if items.is_empty() || !has_next {
                break;
            }
            index += items.len();
        }
        tracks.truncate(MAX_TRACKS);
        Ok(crate::import_playlist::ExternalPlaylist {
            name: text(&d, "title").unwrap_or_else(|| "Playlist Deezer".into()),
            description: text(&d, "description"),
            cover_url: largest_image(&d, "picture"),
            tracks,
            note: None,
        })
    }

    pub async fn artist(&self, id: &str) -> Result<ArtistInfo> {
        self.cached("artist", id, |c| if let Cached::Artist(a) = c { Some(a.clone()) } else { None }, Cached::Artist, async {
            artist_from_json(&self.get(&format!("/artist/{}", segment(id)), &[]).await?)
        })
        .await
    }

    /// Label, date de sortie et genres d'un album, pour les crédits.
    pub async fn album_meta(&self, id: &str) -> Result<AlbumMeta> {
        let d = self.get(&format!("/album/{}", segment(id)), &[]).await?;
        let genres = data(d.get("genres").unwrap_or(&Value::Null)).filter_map(|g| text(g, "name")).collect();
        Ok(AlbumMeta { label: text(&d, "label"), release_date: text(&d, "release_date"), genres })
    }

    /// Titres populaires : tri par `rank` (stable), un seul exemplaire par titre.
    pub async fn artist_top_tracks(&self, id: &str) -> Result<Vec<TrackInfo>> {
        self.cached("top", id, |c| if let Cached::Tracks(t) = c { Some(t.clone()) } else { None }, Cached::Tracks, self.top_tracks(id, 25)).await
    }

    /// Sans cache, avec la limite voulue (la recherche en lit 40).
    pub async fn top_tracks(&self, id: &str, limit: usize) -> Result<Vec<TrackInfo>> {
        async {
            let d = self.get(&format!("/artist/{}/top", segment(id)), &[("limit", limit.to_string())]).await?;
            let mut items: Vec<&Value> = data(&d).collect();
            items.sort_by_key(|i| std::cmp::Reverse(i.get("rank").and_then(Value::as_i64).unwrap_or(0)));
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for i in items {
                let title = text(i, "title_short").or_else(|| text(i, "title")).unwrap_or_default();
                if seen.insert(artist_key(&title)) {
                    out.push(track_from_json(i)?);
                }
            }
            Ok(out)
        }
        .await
    }

    /// L'identifiant de l'album (ou EP) `title` d'un artiste, dès qu'il a au moins `min` titres. Sans cache : une soirée d'écoute
    /// guette sa sortie, une réponse gardée 6 h la ferait rater.
    pub async fn find_release(&self, artist_id: &str, title: &str, min: usize) -> Result<Option<String>> {
        let list = self.get(&format!("/artist/{}/albums", segment(artist_id)), &[("limit", "100".into())]).await?;
        let title = title.to_lowercase();
        let wanted = |a: &&Value| matches!(text(a, "record_type").as_deref(), Some("album" | "ep")) && text(a, "title").is_some_and(|t| t.to_lowercase() == title);
        let Some(id) = data(&list).find(wanted).and_then(|a| int(a, "id")) else { return Ok(None) };
        let tracks = self.get(&format!("/album/{id}/tracks"), &[("limit", "100".into())]).await?;
        Ok((data(&tracks).count() >= min).then(|| id.to_string()))
    }

    /// (albums, singles et EP). `/artist/{id}/albums` ne dit pas de qui sont les albums : l'artiste (le nom de l'appelant, sinon
    /// (demandé à Deezer au besoin) est reporté sur chacun.
    pub async fn artist_albums(&self, id: &str, known_name: Option<&str>) -> Result<(Vec<AlbumInfo>, Vec<AlbumInfo>)> {
        self.cached("albums", id, |c| if let Cached::Albums(a) = c { Some(a.clone()) } else { None }, Cached::Albums, async {
            let d = self.get(&format!("/artist/{}/albums", segment(id)), &[("limit", "100".into())]).await?;
            let entries: Vec<&Value> = data(&d).collect();
            let named = |e: &Value| text(obj(e, "artist"), "name").is_some();
            let artist_name = if let Some(n) = known_name.filter(|_| entries.iter().any(|e| !named(e))) {
                Some(n.to_owned())
            } else if entries.iter().any(|e| !named(e)) {
                match self.get(&format!("/artist/{}", segment(id)), &[]).await.and_then(|v| artist_from_json(&v)) {
                    Ok(a) => Some(a.name),
                    Err(_) => None,
                }
            } else {
                None
            };
            let (mut albums, mut singles) = (Vec::new(), Vec::new());
            for e in entries {
                let mut e = e.clone();
                if let (false, Some(name)) = (named(&e), &artist_name) {
                    e["artist"] = serde_json::json!({ "id": id, "name": name });
                }
                let info = album_from_json(&e, Vec::new())?;
                if info.record_type.as_deref().is_some_and(|t| t.to_lowercase() == "album") { albums.push(info) } else { singles.push(info) }
            }
            Ok((albums, singles))
        })
        .await
    }

    /// Sans cache, avec la limite voulue (les mixes en lisent 15).
    pub async fn related_artists_n(&self, id: &str, limit: usize) -> Result<Vec<ArtistInfo>> {
        let d = self.get(&format!("/artist/{}/related", segment(id)), &[("limit", limit.to_string())]).await?;
        data(&d).map(artist_from_json).collect()
    }

    pub async fn related_artists(&self, id: &str) -> Result<Vec<ArtistInfo>> {
        self.cached("related", id, |c| if let Cached::Artists(a) = c { Some(a.clone()) } else { None }, Cached::Artists, async {
            let d = self.get(&format!("/artist/{}/related", segment(id)), &[("limit", "20".into())]).await?;
            data(&d).map(artist_from_json).collect()
        })
        .await
    }

    /// Morceau portant ce code ISRC, ou `None` s'il n'est pas au catalogue (Deezer répond « no data » : ce n'est pas une panne).
    pub async fn track_by_isrc(&self, isrc: &str) -> Result<Option<TrackInfo>> {
        match self.get(&format!("/track/isrc:{}", segment(isrc)), &[]).await {
            Ok(d) => Ok(if truthy_id(d.get("id")).is_some() { Some(track_from_json(&d)?) } else { None }),
            Err(e) => {
                tracing::info!("Aucun morceau Deezer pour l'ISRC {isrc} : {e}");
                Ok(None)
            }
        }
    }

    /// Titres de la recherche et leur total (`order` : « RANKING » = les plus écoutés d'abord).
    pub async fn search_tracks(&self, query: &str, index: usize, limit: usize, order: Option<&str>) -> Result<(Vec<TrackInfo>, i64)> {
        let mut params = vec![("q", query.to_owned()), ("index", index.to_string()), ("limit", limit.to_string())];
        if let Some(o) = order {
            params.push(("order", o.to_owned()));
        }
        let d = self.get("/search/track", &params).await?;
        let items = data(&d).map(track_from_json).collect::<Result<Vec<_>>>()?;
        let total = d.get("total").and_then(Value::as_i64).unwrap_or(items.len() as i64);
        Ok((items, total))
    }

    /// Tolérante aux fautes côté Deezer (« eiak » → Ziak).
    pub async fn search_artists(&self, query: &str, limit: usize) -> Result<Vec<ArtistInfo>> {
        let d = self.get("/search/artist", &[("q", query.to_owned()), ("limit", limit.to_string())]).await?;
        data(&d).map(artist_from_json).collect()
    }

    pub async fn search_albums(&self, query: &str, limit: usize) -> Result<Vec<AlbumInfo>> {
        let d = self.get("/search/album", &[("q", query.to_owned()), ("limit", limit.to_string())]).await?;
        data(&d).map(|a| album_from_json(a, Vec::new())).collect()
    }

    /// Playlists trouvées, telles que Deezer les décrit (pour repérer celles de ses éditeurs).
    pub async fn search_playlists_raw(&self, query: &str) -> Result<Vec<Value>> {
        let d = self.get("/search/playlist", &[("q", query.to_owned()), ("limit", "50".into())]).await?;
        Ok(data(&d).cloned().collect())
    }

    /// Les titres lisibles d'une playlist ou d'une station.
    pub async fn readable_tracks(&self, path: &str) -> Result<Vec<TrackInfo>> {
        let d = self.get(path, &[("limit", "100".into())]).await?;
        data(&d).filter(|t| t["readable"] != Value::Bool(false)).map(track_from_json).collect()
    }

    /// Titres d'une station thématique : un nouveau tirage à chaque appel, donc jamais gardé.
    pub async fn radio_tracks(&self, radio_id: &str) -> Result<Vec<TrackInfo>> {
        let d = self.get(&format!("/radio/{}/tracks", segment(radio_id)), &[("limit", "25".into())]).await?;
        data(&d).map(track_from_json).collect()
    }

    /// « Mix » de l'artiste : un nouveau tirage à chaque appel, donc jamais gardé.
    pub async fn artist_radio(&self, id: &str) -> Result<Vec<TrackInfo>> {
        self.artist_radio_n(id, 25).await
    }

    pub async fn artist_radio_n(&self, id: &str, limit: usize) -> Result<Vec<TrackInfo>> {
        let d = self.get(&format!("/artist/{}/radio", segment(id)), &[("limit", limit.to_string())]).await?;
        data(&d).map(track_from_json).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cles_et_champs_comme_python() {
        assert_eq!(artist_key("Céline Dion"), "celinedion");
        assert_eq!(artist_key("AC/DC"), "acdc");
        let d = json!({
            "id": 42, "title": "", "title_short": "Court", "duration": 215, "preview": "u", "bpm": 0, "disk_number": 0,
            "track_position": 4, "isrc": "FR1",
            "artist": {"id": 9, "name": "Ärt"},
            "album": {"id": 3, "title": "Alb", "release_date": "2021-05-01", "cover_big": "b", "cover_medium": "m"},
            "contributors": [
                {"id": 9, "name": "Ärt", "role": "Main"}, {"id": 10, "name": "Feat", "role": "Featured"},
                {"id": 11, "name": "ÄRT", "role": "Main"}, {"id": 0, "name": " ", "role": "Main"}
            ],
        });
        let t = track_from_json(&d).unwrap();
        assert_eq!((t.source_id.as_str(), t.title.as_str(), t.year.as_deref(), t.cover_url.as_deref()), ("42", "Court", Some("2021"), Some("b")));
        assert_eq!((t.bpm, t.disc_number, t.track_number), (None, None, Some(4)));
        assert_eq!(t.artists.len(), 2); // doublon d'artiste et nom vide écartés
        assert_eq!(t.artists[1]["role"], "featured");
        let album = |people: Value| album_from_json(&json!({ "id": 1, "artist": {"id": 9, "name": "Gazo"}, "contributors": people }), Vec::new()).unwrap();
        let shared = album(json!([{"id": 10, "name": "Tiakola", "role": "Main"}, {"id": 9, "name": "Gazo", "role": "Main"}, {"id": 11, "name": "Invité", "role": "Featured"}]));
        assert_eq!(json!(crate::models::Album::from(shared))["artist"], "Gazo & Tiakola");
        let alone = json!(crate::models::Album::from(album(json!([{"id": 9, "name": "Gazo", "role": "Main"}, {"id": 11, "name": "Invité", "role": "Featured"}]))));
        assert_eq!((alone["artist"].as_str(), alone.get("artists")), (Some("Gazo"), None));
        assert_eq!(error_message(&json!({"message": "no data", "code": 800})), "Deezer : no data (code 800)");
        assert_eq!(error_message(&json!("boum")), "Deezer : boum");
    }
}
