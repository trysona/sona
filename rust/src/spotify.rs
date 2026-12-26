//! Spotify **sans identifiants d'API** (`app/providers/spotify.py`, mode « non configuré »),
//! le seul qui sert en production depuis que l'API répond 403 : un titre se reconstitue par
//! oEmbed et par les balises d'aperçu de sa page publique ; albums et artistes n'ont pas
//! d'équivalent public. Avec des identifiants configurés, tout Spotify reste à Python
//! (jeton, refus et délai de reprise ne sont pas portés).

use std::{collections::HashMap, sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::Value;

use crate::{
    cache::{Cache, Cached},
    models::TrackInfo,
};

static META: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<meta\b[^>]*>").unwrap());
static ATTR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?"#).unwrap());

#[derive(Debug)]
pub struct SpotifyError(pub String);

impl std::fmt::Display for SpotifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Message d'albums, artistes et populaires quand l'API n'est pas configurée.
pub const NOT_CONFIGURED: &str = "Identifiants de l'API Spotify absents";

fn year_from_date(d: Option<&str>) -> Option<String> {
    d.filter(|d| d.chars().count() >= 4).map(|d| d.chars().take(4).collect())
}

/// Balises `<meta>` d'aperçu de la partie `<head>` : clé = `property` sinon `name`.
fn preview_tags(page: &str) -> HashMap<String, Vec<String>> {
    let head = page.split("</head>").next().unwrap_or("");
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    for tag in META.find_iter(head) {
        let mut attrs: HashMap<String, String> = HashMap::new();
        // Après « <meta » : les attributs ; le dernier d'un même nom l'emporte (comme `dict(attrs)`).
        for c in ATTR.captures_iter(&tag.as_str()[5..]) {
            let value = c.get(2).or(c.get(3)).or(c.get(4)).map_or("", |m| m.as_str());
            attrs.insert(c[1].to_lowercase(), html_escape::decode_html_entities(value).into_owned());
        }
        let key = attrs.get("property").filter(|k| !k.is_empty()).or(attrs.get("name")).cloned();
        let content = attrs.get("content").map(|c| c.trim().to_owned()).unwrap_or_default();
        if let Some(key) = key.filter(|k| !k.is_empty() && !content.is_empty()) {
            tags.entry(key).or_default().push(content);
        }
    }
    tags
}

/// Titre et pochette d'oEmbed ; artistes, album, année et durée des balises d'aperçu.
/// `og:description` vaut « Artistes · Album · Song · 2020 » : l'album n'en vient que si elle a cette forme.
fn track_from_public_data(id: &str, oembed: &Value, tags: &HashMap<String, Vec<String>>) -> TrackInfo {
    let first = |k: &str| tags.get(k).and_then(|v| v.first()).cloned();
    let oe = |k: &str| oembed.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let description: Vec<String> = first("og:description").unwrap_or_default().split('·').map(|p| p.trim().to_owned()).collect();
    let well_formed = description.len() == 4;
    let artist = first("music:musician_description").or_else(|| well_formed.then(|| description[0].clone()));
    let duration = first("music:duration").filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    TrackInfo { release_date: None, popularity: None,
        source: "spotify".into(),
        source_id: id.to_owned(),
        title: first("og:title").or_else(|| oe("title")).unwrap_or_else(|| "Titre inconnu".into()),
        artist: artist.filter(|a| !a.is_empty()).unwrap_or_else(|| "Artiste inconnu".into()),
        album: well_formed.then(|| description[1].clone()),
        year: year_from_date(first("music:release_date").as_deref()),
        duration_seconds: duration.and_then(|d| d.parse().ok()),
        cover_url: first("og:image").or_else(|| oe("thumbnail_url")),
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

pub struct Spotify {
    http: reqwest::Client,
    base: String,
    cache: Cache,
}

impl Spotify {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("client Spotify");
        Spotify { http, base: base.trim_end_matches('/').to_owned(), cache: Cache::default() }
    }

    /// Playlist publique lue dans le lecteur intégrable (sans identifiants d'API) : les 100 premiers titres, sans ISRC.
    pub async fn playlist(&self, id: &str) -> Result<crate::import_playlist::ExternalPlaylist, SpotifyError> {
        let mut last = SpotifyError(String::new());
        // Coupure ou refus passager : un autre essai suffit presque toujours.
        for pause in [0u64, 700, 1800] {
            tokio::time::sleep(Duration::from_millis(pause)).await;
            match self.embed_page(id).await {
                Ok(page) => return parse_embed_playlist(&page),
                Err((e, true)) => last = e,
                Err((e, false)) => return Err(e),
            }
        }
        Err(last)
    }

    /// Page du lecteur intégrable ; l'erreur dit si un nouvel essai a une chance.
    async fn embed_page(&self, id: &str) -> Result<String, (SpotifyError, bool)> {
        let unreachable = |e: reqwest::Error| (SpotifyError(format!("Spotify injoignable : {}", e.without_url())), true);
        let resp = self
            .http
            .get(format!("{}/embed/playlist/{id}", self.base))
            .header("User-Agent", BROWSER_UA)
            .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
            .header("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8")
            .send()
            .await
            .map_err(unreachable)?;
        match resp.status().as_u16() {
            404 => Err((SpotifyError(PRIVATE_PLAYLIST.into()), false)),
            code if code >= 400 => Err((SpotifyError(format!("Spotify ne répond pas pour le moment (HTTP {code}) : réessaie dans une minute")), code == 429 || code >= 500)),
            _ => resp.text().await.map_err(unreachable),
        }
    }

    pub async fn track(&self, id: &str) -> Result<TrackInfo, SpotifyError> {
        self.cache
            .get_or_load("track", id, |c| if let Cached::Track(t) = c { Some(t.clone()) } else { None }, Cached::Track, async {
                let page_url = format!("{}/track/{id}", self.base);
                let oembed: Value = self
                    .http
                    .get(format!("{}/oembed", self.base))
                    .query(&[("url", page_url.as_str())])
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                    .map_err(|e| SpotifyError(crate::http::error_text(e)))?
                    .json()
                    .await
                    .map_err(|e| SpotifyError(e.to_string()))?;
                // Page publique : sans elle on garde ce qu'oEmbed a donné.
                let tags = match self.http.get(&page_url).send().await.and_then(|r| r.error_for_status()) {
                    Ok(resp) => resp.text().await.map(|t| preview_tags(&t)).unwrap_or_default(),
                    Err(e) => {
                        tracing::info!("Page publique Spotify indisponible ({e}) : artiste et durée inconnus");
                        HashMap::new()
                    }
                };
                Ok(track_from_public_data(id, &oembed, &tags))
            })
            .await
    }
}


const PRIVATE_PLAYLIST: &str = "Spotify ne montre pas cette playlist : elle est privée, supprimée ou faite rien que pour toi (Mix du jour, Découvertes…). \
    Dans Spotify, ajoute ses titres à une playlist publique, puis colle son lien.";
const BROWSER_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15";
/// Le lecteur intégrable public ne liste que les 100 premiers titres d'une playlist.
const EMBED_PLAYLIST_LIMIT: usize = 100;
const PLAYLIST_MAX_TRACKS: usize = 1000;

static SCRIPT_TAG: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?is)<script\b([^>]*)>(.*?)</script>").unwrap());
static NEXT_DATA_ID: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r#"(?i)\bid=["']__NEXT_DATA__["']"#).unwrap());

/// Tous les objets d'un document JSON, dans l'ordre du document (parent avant enfants).
fn walk<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
    match node {
        Value::Object(map) => {
            out.push(node);
            map.values().for_each(|v| walk(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
        _ => {}
    }
}

fn largest_source(sources: Option<&Value>) -> Option<String> {
    let mut best: Option<(&Value, i64)> = None;
    for s in sources.and_then(Value::as_array).into_iter().flatten().filter(|s| s.get("url").and_then(Value::as_str).is_some_and(|u| !u.is_empty())) {
        let width = s.get("width").and_then(Value::as_i64).filter(|w| *w != 0).or_else(|| s.get("maxWidth").and_then(Value::as_i64)).unwrap_or(0);
        if best.is_none_or(|(_, w)| width > w) {
            best = Some((s, width));
        }
    }
    best.and_then(|(s, _)| s.get("url").and_then(Value::as_str).map(str::to_owned))
}

/// Playlist lue dans les données `__NEXT_DATA__` du lecteur intégrable : titre, pochette et morceaux (artistes dans `subtitle`, durée en ms).
pub fn parse_embed_playlist(page: &str) -> Result<crate::import_playlist::ExternalPlaylist, SpotifyError> {
    let mut entity: Option<Value> = None;
    for m in SCRIPT_TAG.captures_iter(page) {
        if !NEXT_DATA_ID.is_match(&m[1]) {
            continue;
        }
        let Ok(doc) = serde_json::from_str::<Value>(&m[2]) else { continue };
        let mut all = Vec::new();
        walk(&doc, &mut all);
        if let Some(found) = all.into_iter().find(|d| d.get("trackList").is_some_and(Value::is_array)) {
            entity = Some(found.clone());
            break;
        }
    }
    let entity = entity.ok_or_else(|| SpotifyError(PRIVATE_PLAYLIST.into()))?;
    let list = entity["trackList"].as_array().cloned().unwrap_or_default();
    let mut tracks = Vec::new();
    for item in &list {
        let uri = item.get("uri").and_then(Value::as_str).unwrap_or("");
        if !uri.starts_with("spotify:track:") {
            continue; // épisode de podcast, fichier local…
        }
        let artist = item.get("subtitle").and_then(Value::as_str).unwrap_or("").replace('\u{a0}', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        tracks.push(TrackInfo { release_date: None, popularity: None,
            source: "spotify".into(),
            source_id: uri.rsplit(':').next().unwrap_or("").to_owned(),
            title: item.get("title").and_then(Value::as_str).filter(|t| !t.is_empty()).unwrap_or("Titre inconnu").to_owned(),
            artist: if artist.is_empty() { "Artiste inconnu".into() } else { artist },
            album: None,
            year: None,
            duration_seconds: item.get("duration").and_then(Value::as_i64).filter(|d| *d > 0).map(|d| d / 1000),
            cover_url: None,
            artist_source_id: None,
            album_source_id: None,
            preview_url: item.pointer("/audioPreview/url").and_then(Value::as_str).filter(|u| !u.is_empty()).map(str::to_owned),
            isrc: None,
            bpm: None,
            disc_number: None,
            track_number: None,
            artists: Vec::new(),
        });
    }
    let cover = largest_source(entity.pointer("/coverArt/sources")).or_else(|| largest_source(entity.get("images")));
    let capped = list.len() >= EMBED_PLAYLIST_LIMIT;
    tracks.truncate(PLAYLIST_MAX_TRACKS);
    let name = ["name", "title"].iter().find_map(|k| entity.get(*k).and_then(Value::as_str).filter(|n| !n.is_empty())).unwrap_or("Playlist Spotify").to_owned();
    Ok(crate::import_playlist::ExternalPlaylist {
        name,
        description: None,
        cover_url: cover,
        tracks,
        note: capped.then(|| format!("Spotify ne donne que les {EMBED_PLAYLIST_LIMIT} premiers titres de cette playlist. Pour tout avoir : exporte-la en fichier sur exportify.net, puis choisis ce fichier dans « Importer une playlist ».")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn titre_depuis_les_balises() {
        let page = r#"<html><head><meta property="og:title" content="Caf&eacute; &amp; Co"><meta name='music:duration' content="213">
            <META PROPERTY=og:description CONTENT="Ärt, Feat · Alb · Song · 2020"><meta property="music:release_date" content="2020-05-01">
            <meta property="og:image" content=""></head><body><meta property="og:title" content="ignoré"></body></html>"#;
        let t = track_from_public_data("ID", &json!({"title": "oE", "thumbnail_url": "http://t"}), &preview_tags(page));
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_deref()), ("Café & Co", "Ärt, Feat", Some("Alb")));
        assert_eq!((t.year.as_deref(), t.duration_seconds, t.cover_url.as_deref()), (Some("2020"), Some(213), Some("http://t")));
        // Sans balises : seuls titre et pochette d'oEmbed.
        let t = track_from_public_data("ID", &json!({"title": "oE"}), &HashMap::new());
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album, t.cover_url), ("oE", "Artiste inconnu", None, None));
    }
}
