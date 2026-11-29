//! Recherche YouTube Music (remplace `ytmusicapi`, `YTMusic().search(...)` sans authentification) :
//! requête « innertube » `WEB_REMIX` et lecture de la réponse, avec les mêmes candidats que
//! `resolver._candidate_from_ytmusic`. Vérifié en différentiel sur de vraies réponses enregistrées
//! (`tests/fixtures/ytmusic_search.json`, généré par `tests/gen_ytmusic_fixture.py`).

// Pas encore branché à une route : le groupe lecture bascule d'un bloc (étape 3b suite).
#![allow(dead_code)]

use std::{sync::LazyLock, time::Duration};

use chrono::Utc;
use regex::Regex;
use crate::models::TrackInfo;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::{
    artwork::{DISPLAY_SIZE, resize_url},
    resolver::Candidate,
};

const DOMAIN: &str = "https://music.youtube.com";
const API_KEY: &str = "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:88.0) Gecko/20100101 Firefox/88.0";
/// Nombre de résultats demandés à chaque recherche (le serveur en renvoie une page entière, ~20).
pub const SEARCH_LIMIT: usize = 8;
/// Types de résultat qui peuvent ouvrir la 2e ligne d'un résultat (« Single • Artiste • 2020 »), en anglais.
const API_RESULT_TYPES: [&str; 11] = ["single", "ep", "album", "artist", "playlist", "song", "video", "station", "profile", "podcast", "episode"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    Songs,
    Videos,
}

impl Filter {
    /// `get_search_params` de ytmusicapi (filtre sans portée, correction orthographique active).
    fn params(self) -> &'static str {
        match self {
            Filter::Songs => "EgWKAQIIAWoMEA4QChADEAQQCRAF",
            Filter::Videos => "EgWKAQIQAWoMEA4QChADEAQQCRAF",
        }
    }
}

#[derive(Debug)]
pub struct YtMusicError(pub String);

impl std::fmt::Display for YtMusicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

static YTCFG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)ytcfg\.set\s*\(\s*(\{.+?\})\s*\)\s*;").unwrap());
static VIEWS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d[^ ]* [^ ]*$").unwrap());
static DURATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+:)*\d+:\d+$").unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}$").unwrap());

pub struct YtMusic {
    http: reqwest::Client,
    base: String,
    visitor: OnceCell<String>,
}

impl YtMusic {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent(USER_AGENT).build().expect("client YouTube Music");
        YtMusic { http, base: base.trim_end_matches('/').to_owned(), visitor: OnceCell::new() }
    }

    /// `VISITOR_DATA` de la page d'accueil, demandé une fois (en-tête `X-Goog-Visitor-Id`).
    async fn visitor_id(&self) -> Result<&String, YtMusicError> {
        self.visitor
            .get_or_try_init(|| async {
                let page = self.http.get(&self.base).send().await.map_err(|e| YtMusicError(e.without_url().to_string()))?.text().await.map_err(|e| YtMusicError(e.to_string()))?;
                let config = YTCFG.captures(&page).and_then(|c| serde_json::from_str::<Value>(&c[1]).ok());
                Ok(config.and_then(|c| c.get("VISITOR_DATA").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default())
            })
            .await
    }

    async fn search_page(&self, query: &str, filter: Filter) -> Result<Value, YtMusicError> {
        self.send("search", json!({ "query": query, "params": filter.params() })).await
    }

    /// Page d'un artiste : nom, photo et « Titres » les plus écoutés.
    pub async fn artist(&self, channel_id: &str) -> Result<ArtistPage, YtMusicError> {
        let id = channel_id.strip_prefix("MPLA").unwrap_or(channel_id);
        let response = self.send("browse", json!({ "browseId": id })).await?;
        parse_artist(&response, channel_id)
    }

    /// Playlist publique (`get_playlist` de ytmusicapi), titres nettoyés, jusqu'à `max` (lue par pages d'une centaine).
    pub async fn playlist(&self, id: &str, max: usize) -> Result<crate::import_playlist::ExternalPlaylist, YtMusicError> {
        let browse = if id.starts_with("VL") { id.to_owned() } else { format!("VL{id}") };
        let response = self.send("browse", json!({ "browseId": browse })).await?;
        let page = response.pointer("/contents/twoColumnBrowseResultsRenderer").ok_or_else(|| YtMusicError("playlist sans contenu".into()))?;
        let header = page.pointer("/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicResponsiveHeaderRenderer").unwrap_or(&Value::Null);
        let mut items = page
            .pointer("/secondaryContents/sectionListRenderer/contents/0/musicPlaylistShelfRenderer/contents")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| YtMusicError("playlist sans titres".into()))?;
        let mut tracks = Vec::new();
        loop {
            tracks.extend(items.iter().filter_map(|i| i.get("musicResponsiveListItemRenderer")).filter_map(playlist_song));
            let token = items
                .last()
                .and_then(|i| i.pointer("/continuationItemRenderer/continuationEndpoint"))
                .and_then(|e| e.pointer("/continuationCommand/token").or_else(|| e.pointer("/commandExecutorCommand/commands/1/continuationCommand/token")))
                .and_then(Value::as_str);
            let Some(token) = token.filter(|_| tracks.len() <= max) else { break };
            let next = self.send("browse", json!({ "continuation": token })).await?;
            match next.pointer("/onResponseReceivedActions/0/appendContinuationItemsAction/continuationItems").and_then(Value::as_array) {
                Some(more) if !more.is_empty() => items = more.clone(),
                _ => break,
            }
        }
        // « 237 songs » dans le sous-titre : sert seulement à dire qu'on n'a pas tout pris.
        let announced = header
            .pointer("/secondSubtitle/runs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| r["text"].as_str())
            .find(|t| t.contains("song") || t.contains("track"))
            .and_then(|t| t.chars().filter(char::is_ascii_digit).collect::<String>().parse::<usize>().ok())
            .unwrap_or(0);
        let count = announced.max(tracks.len());
        tracks.truncate(max);
        let name = header.pointer("/title/runs/0/text").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("Playlist YouTube").to_owned();
        let description: String = header
            .pointer("/description/musicDescriptionShelfRenderer/description/runs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| r["text"].as_str())
            .collect();
        let cover_url = last_thumbnail(header).or_else(|| tracks.first().and_then(|t| t.cover_url.clone()));
        Ok(crate::import_playlist::ExternalPlaylist {
            name,
            description: (!description.is_empty()).then_some(description),
            cover_url,
            note: (count > max).then(|| format!("Import partiel : les {max} premiers titres sur {count}.")),
            tracks,
        })
    }

    /// Artistes trouvés (`search(filter="artists")`), première page.
    pub async fn search_artists(&self, query: &str, limit: usize) -> Result<Vec<crate::models::ArtistInfo>, YtMusicError> {
        let page = self.send("search", json!({ "query": query, "params": "EgWKAQIgAWoMEA4QChADEAQQCRAF" })).await?;
        Ok(parse_artists(&page, limit))
    }

    async fn send(&self, endpoint: &str, mut body: Value) -> Result<Value, YtMusicError> {
        let visitor = self.visitor_id().await?;
        body["context"] = json!({
            "client": { "clientName": "WEB_REMIX", "clientVersion": format!("1.{}.01.00", Utc::now().format("%Y%m%d")), "hl": "en" },
            "user": {},
        });
        let resp = self
            .http
            .post(format!("{}/youtubei/v1/{endpoint}?alt=json&key={API_KEY}", self.base))
            .header("accept", "*/*")
            .header("origin", DOMAIN)
            .header("X-Goog-Visitor-Id", visitor.as_str())
            .json(&body)
            .send()
            .await
            .map_err(|e| YtMusicError(e.without_url().to_string()))?;
        let status = resp.status();
        let data: Value = resp.json().await.map_err(|e| YtMusicError(e.to_string()))?;
        if status.as_u16() >= 400 {
            let message = data.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
            return Err(YtMusicError(format!("Server returned HTTP {}: {}.\n{message}", status.as_u16(), status.canonical_reason().unwrap_or(""))));
        }
        Ok(data)
    }

    pub async fn search(&self, query: &str, filter: Filter) -> Result<Vec<Candidate>, YtMusicError> {
        let page = self.search_page(query, filter).await?;
        Ok(parse_search(page.get("contents").unwrap_or(&Value::Null), filter)?)
    }

    /// Candidats de toutes les formulations (chaque requête : titres, puis vidéos), sans doublon d'identifiant.
    /// Une recherche en échec est journalisée et ignorée, comme `_search_ytmusic_sync`.
    pub async fn search_candidates(&self, queries: &[String]) -> Vec<Candidate> {
        let mut found: Vec<Candidate> = Vec::new();
        for query in queries {
            for filter in [Filter::Songs, Filter::Videos] {
                match self.search(query, filter).await {
                    Ok(results) => {
                        for c in results {
                            if !found.iter().any(|f| f.video_id == c.video_id) {
                                found.push(c);
                            }
                        }
                    }
                    Err(e) => tracing::warn!("YouTube Music ({filter:?}) a échoué sur {query:?}: {e}"),
                }
            }
        }
        found
    }
}

fn text<'a>(v: &'a Value, pointer: &str) -> Option<&'a str> {
    v.pointer(pointer).and_then(Value::as_str)
}

/// `parse_song_runs` : artistes (liens), album (lien `MPRE…`), durée, année ; le reste est un artiste sans identifiant.
fn song_runs(runs: &[Value]) -> (Vec<(String, Option<String>)>, Option<(String, Option<String>)>, Option<i64>) {
    let (mut artists, mut album, mut seconds) = (Vec::new(), None, None);
    for (i, run) in runs.iter().enumerate() {
        if i % 2 == 1 {
            continue; // séparateurs
        }
        let name = run.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
        if run.get("navigationEndpoint").is_some() {
            let id = text(run, "/navigationEndpoint/browseEndpoint/browseId").map(str::to_owned);
            if id.as_deref().is_some_and(|id| id.starts_with("MPRE") || id.contains("release_detail")) {
                album = Some((name, id));
            } else {
                artists.push((name, id));
            }
        } else if VIEWS.is_match(&name) && i > 0 {
            // vues : ignorées
        } else if DURATION.is_match(&name) {
            // `parse_duration` : secondes = somme des champs séparés par « : » (heures, minutes, secondes)
            seconds = Some(name.split(':').rev().zip([1i64, 60, 3600]).map(|(part, mult)| part.parse::<i64>().unwrap_or(0) * mult).sum());
        } else if YEAR.is_match(&name) {
            // année : ignorée
        } else {
            artists.push((name, None));
        }
    }
    (artists, album, seconds)
}

/// Résultats d'une recherche filtrée (titres ou vidéos), première page : `Err` si la réponse a une
/// forme que `ytmusicapi` aurait refusée (toute la recherche échoue alors).
pub fn parse_search(contents: &Value, filter: Filter) -> Result<Vec<Candidate>, YtMusicError> {
    let bad = |what: &str| YtMusicError(format!("réponse YouTube Music inattendue : {what}"));
    if contents.is_null() {
        return Ok(Vec::new()); // pas de résultat
    }
    let results = match contents.get("tabbedSearchResultsRenderer") {
        Some(t) => t.pointer("/tabs/0/tabRenderer/content").ok_or_else(|| bad("onglet de résultats"))?,
        None => contents,
    };
    let sections = results.pointer("/sectionListRenderer/contents").and_then(Value::as_array).ok_or_else(|| bad("liste de sections"))?;
    let is_song = filter == Filter::Songs;
    let mut out = Vec::new();
    for section in sections {
        let Some(items) = section.pointer("/musicShelfRenderer/contents").and_then(Value::as_array) else { continue };
        for item in items {
            let data = item.get("musicResponsiveListItemRenderer").ok_or_else(|| bad("résultat sans musicResponsiveListItemRenderer"))?;
            let play = "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint";
            let video_type = text(data, &format!("{play}/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")).map(str::to_owned);
            let Some(video_id) = text(data, &format!("{play}/watchEndpoint/videoId")).filter(|v| !v.is_empty()).map(str::to_owned) else { continue };
            let column = |i: usize| data.pointer(&format!("/flexColumns/{i}/musicResponsiveListItemFlexColumnRenderer"));
            let title = column(0).and_then(|c| text(c, "/text/runs/0/text")).unwrap_or("").to_owned();
            let runs = column(1).and_then(|c| c.pointer("/text/runs")).and_then(Value::as_array).ok_or_else(|| bad("deuxième colonne"))?;
            // Première partie = indication de type (« Single », « Album »…) : à ignorer avec son séparateur.
            let offset = runs
                .first()
                .map(|r| r.as_object().is_some_and(|o| o.len() == 1) && r.get("text").and_then(Value::as_str).is_some_and(|t| API_RESULT_TYPES.contains(&t.to_lowercase().as_str())))
                .unwrap_or(false) as usize
                * 2;
            let (artists, album, duration) = song_runs(runs.get(offset..).unwrap_or(&[]));
            let cover = data
                .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                .and_then(Value::as_array)
                .and_then(|t| t.last())
                .and_then(|t| t.get("url"))
                .and_then(Value::as_str)
                .map(|u| resize_url(u, DISPLAY_SIZE));
            out.push(Candidate {
                video_id,
                title,
                artist: artists.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
                album: album.map(|(n, _)| n),
                duration_seconds: duration,
                cover_url: cover,
                is_song,
                artist_id: artists.first().and_then(|(_, id)| id.clone()),
                video_type,
                platform: "youtube".into(),
                url: None,
            });
        }
    }
    Ok(out)
}

/// Page d'un artiste YouTube Music (`get_artist` de ytmusicapi, ce que Sona en lit).
pub struct ArtistPage {
    pub name: String,
    pub picture_url: Option<String>,
    pub songs: Vec<TrackInfo>,
}

/// Textes des fragments pairs d'une colonne (les impairs sont les séparateurs), avec leur identifiant de navigation.
fn column_runs(item: &Value, index: usize) -> Option<&Vec<Value>> {
    item.get("flexColumns")?.get(index)?.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")?.as_array()
}

/// `parse_playlist_item` + `_track_from_ytmusic_song` : une ligne de l'étagère « Titres ».
fn artist_song(item: &Value, artist_name: &str, channel_id: &str) -> Option<TrackInfo> {
    let video_id = item
        .pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId")
        .and_then(Value::as_str)?;
    let columns = item.get("flexColumns")?.as_array()?.len();
    let (mut title_at, mut artist_at, mut album_at, mut unrecognized, mut channel_at) = (None, None, None, None, None);
    for index in 0..columns {
        let run = column_runs(item, index).and_then(|r| r.first());
        let Some(endpoint) = run.and_then(|r| r.get("navigationEndpoint")) else {
            if run.and_then(|r| r.get("text")).is_some() {
                unrecognized = unrecognized.or(Some(index));
            }
            continue;
        };
        if endpoint.get("watchEndpoint").is_some() {
            title_at = Some(index);
        } else {
            match endpoint.pointer("/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType").and_then(Value::as_str) {
                Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_UNKNOWN") => artist_at = Some(index),
                Some("MUSIC_PAGE_TYPE_ALBUM") => album_at = Some(index),
                Some("MUSIC_PAGE_TYPE_USER_CHANNEL") => channel_at = Some(index),
                Some("MUSIC_PAGE_TYPE_NON_MUSIC_AUDIO_TRACK_PAGE") => title_at = Some(index),
                _ => {}
            }
        }
    }
    let artist_at = artist_at.or(unrecognized).or(channel_at);
    let first_text = |index: usize| column_runs(item, index).and_then(|r| r.first()).and_then(|r| r.get("text")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let title = title_at.and_then(first_text);
    if title.as_deref() == Some("Song deleted") {
        return None;
    }
    let artists: Vec<(String, Option<String>)> = artist_at
        .and_then(|i| column_runs(item, i))
        .map(|runs| {
            runs.iter()
                .step_by(2)
                .map(|r| (r.get("text").and_then(Value::as_str).unwrap_or("").to_owned(), r.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(Value::as_str).map(str::to_owned)))
                .collect()
        })
        .unwrap_or_default();
    let duration = item
        .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text")
        .and_then(|t| t.get("simpleText").and_then(Value::as_str).or_else(|| t.pointer("/runs/0/text").and_then(Value::as_str)))
        .map(|d| d.split(':').rev().zip([1i64, 60, 3600]).map(|(part, mult)| part.replace(',', "").parse::<i64>().unwrap_or(0) * mult).sum());
    let cover = item
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|t| t.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(|u| resize_url(u, DISPLAY_SIZE));
    let joined = artists.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
    Some(TrackInfo { release_date: None, popularity: None,
        source: "youtube".into(),
        source_id: video_id.to_owned(),
        title: title.unwrap_or_else(|| "Titre inconnu".into()),
        artist: if joined.is_empty() { artist_name.to_owned() } else { joined },
        album: album_at.and_then(first_text),
        year: None,
        duration_seconds: duration,
        cover_url: cover,
        // `artists[0]` peut être un invité : à défaut d'identifiant, celui de la fiche reste un meilleur repère que rien.
        artist_source_id: Some(artists.first().and_then(|(_, id)| id.clone()).filter(|i| !i.is_empty()).unwrap_or_else(|| channel_id.to_owned())),
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    })
}

fn parse_artists(page: &Value, limit: usize) -> Vec<crate::models::ArtistInfo> {
    page.pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|section| section.pointer("/musicShelfRenderer/contents").and_then(Value::as_array))
        .flatten()
        .filter_map(|c| c.get("musicResponsiveListItemRenderer"))
        .filter_map(|item| {
            let id = text(item, "/navigationEndpoint/browseEndpoint/browseId").filter(|i| !i.is_empty())?;
            let name = column_runs(item, 0)?.first()?["text"].as_str().filter(|n| !n.is_empty())?;
            Some(crate::models::ArtistInfo { source: "youtube".into(), source_id: id.to_owned(), name: name.to_owned(), picture_url: last_thumbnail(item), fans: None })
        })
        .take(limit)
        .collect()
}

fn last_thumbnail(node: &Value) -> Option<String> {
    node.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").and_then(Value::as_array).and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(str::to_owned)
}

/// Une ligne de playlist (`_track_from_ytmusic`) : pochette telle quelle, et pour la vidéo d'un particulier le titre contient souvent
/// « Artiste - Titre ».
fn playlist_song(item: &Value) -> Option<TrackInfo> {
    if item["musicItemRendererDisplayPolicy"] == "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT" {
        return None; // indisponible
    }
    let mut track = artist_song(item, "", "")?;
    track.cover_url = last_thumbnail(item);
    track.artist_source_id = None;
    let video_type = item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType");
    if video_type.is_some_and(|v| v == "MUSIC_VIDEO_TYPE_UGC") || track.artist.is_empty() {
        let channel = track.artist.split(", ").next().unwrap_or("").to_owned();
        (track.title, track.artist) = crate::media::split_video_title(&track.title, &channel);
    }
    Some(track)
}

pub fn parse_artist(response: &Value, channel_id: &str) -> Result<ArtistPage, YtMusicError> {
    let header = response
        .get("header")
        .and_then(|h| h.get("musicImmersiveHeaderRenderer").or_else(|| h.get("musicVisualHeaderRenderer")))
        .ok_or_else(|| YtMusicError("page d'artiste sans en-tête".into()))?;
    let name = header.pointer("/title/runs/0/text").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("Artiste inconnu").to_owned();
    let picture_url = header
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|t| t.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let songs = response
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicShelfRenderer/contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("musicResponsiveListItemRenderer"))
        .take(25)
        .filter_map(|item| artist_song(item, &name, channel_id))
        .collect();
    Ok(ArtistPage { name, picture_url, songs })
}

#[cfg(test)]
mod tests_artist {
    use super::*;

    /// Vraies pages enregistrées : mêmes nom, photo et titres que `ytmusicapi` + `_track_from_ytmusic_song`.
    #[test]
    fn identique_a_ytmusicapi() {
        let corpus: Value = serde_json::from_str(include_str!("../tests/fixtures/ytmusic_artist.json")).unwrap();
        let mut total = 0;
        for case in corpus["cases"].as_array().unwrap() {
            let page = parse_artist(&case["response"], case["channel"].as_str().unwrap()).unwrap();
            assert_eq!(page.name, case["name"].as_str().unwrap());
            assert_eq!(page.picture_url.as_deref(), case["picture"].as_str(), "{}", page.name);
            let want = case["tracks"].as_array().unwrap();
            assert_eq!(page.songs.len(), want.len(), "{}", page.name);
            for (g, w) in page.songs.iter().zip(want) {
                let s = |k: &str| w[k].as_str().map(str::to_owned);
                assert_eq!(g.source_id, w["source_id"].as_str().unwrap(), "{}", page.name);
                assert_eq!(g.title, w["title"].as_str().unwrap());
                assert_eq!(g.artist, w["artist"].as_str().unwrap(), "{}", g.title);
                assert_eq!(g.album, s("album"), "{}", g.title);
                assert_eq!(g.duration_seconds, w["duration_seconds"].as_i64(), "{}", g.title);
                assert_eq!(g.cover_url, s("cover_url"), "{}", g.title);
                assert_eq!(g.artist_source_id, s("artist_source_id"), "{}", g.title);
                total += 1;
            }
        }
        assert!(total >= 25, "{total} titres");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse de vraies réponses enregistrées : mêmes candidats que `ytmusicapi` + `_candidate_from_ytmusic`.
    #[test]
    fn identique_a_ytmusicapi() {
        let corpus: Value = serde_json::from_str(include_str!("../tests/fixtures/ytmusic_search.json")).unwrap();
        let (mut total, mut with_album, mut with_artist_id) = (0, 0, 0);
        for case in corpus["cases"].as_array().unwrap() {
            let filter = if case["filter"] == "songs" { Filter::Songs } else { Filter::Videos };
            assert_eq!(case["request"]["params"], filter.params(), "paramètres de filtre");
            let got = parse_search(&case["contents"], filter).unwrap();
            let want = case["expected"].as_array().unwrap();
            let ctx = format!("{:?} ({})", case["query"], case["filter"]);
            assert_eq!(got.len(), want.len(), "nombre de résultats pour {ctx}");
            for (g, w) in got.iter().zip(want) {
                let s = |k: &str| w[k].as_str().map(str::to_owned);
                assert_eq!(g.video_id, w["video_id"].as_str().unwrap(), "{ctx}");
                assert_eq!(g.title, w["title"].as_str().unwrap(), "{ctx}");
                assert_eq!(g.artist, w["artist"].as_str().unwrap(), "{ctx} {}", g.title);
                assert_eq!(g.album, s("album"), "{ctx} {}", g.title);
                assert_eq!(g.duration_seconds, w["duration"].as_i64(), "{ctx} {}", g.title);
                assert_eq!(g.cover_url, s("cover_url"), "{ctx} {}", g.title);
                assert_eq!(g.is_song, w["is_song"].as_bool().unwrap(), "{ctx}");
                assert_eq!(g.artist_id, s("artist_id"), "{ctx} {}", g.title);
                assert_eq!(g.video_type, s("video_type"), "{ctx} {}", g.title);
                total += 1;
                with_album += g.album.is_some() as usize;
                with_artist_id += g.artist_id.is_some() as usize;
            }
        }
        // Le corpus doit exercer les cas qui comptent, sinon le test ne prouverait rien.
        assert!(total > 150 && with_album > 40 && with_artist_id > 100, "{total} résultats, {with_album} albums, {with_artist_id} artistes");
    }

    /// Appel réel à YouTube Music (`cargo test live -- --ignored --nocapture`) : affiche les 5 premiers résultats.
    #[tokio::test]
    #[ignore = "réseau"]
    async fn live_recherche_reelle() {
        let yt = YtMusic::new(DOMAIN);
        for filter in [Filter::Songs, Filter::Videos] {
            let r = yt.search("Stromae Alors on danse", filter).await.unwrap();
            println!("{filter:?} : {} résultats", r.len());
            for c in r.iter().take(5) {
                println!("  {} | {} | {} | {:?}s | {:?} | {:?}", c.video_id, c.title, c.artist, c.duration_seconds, c.video_type, c.artist_id);
            }
            assert!(r.len() >= 5 && r.iter().all(|c| !c.video_id.is_empty()));
        }
    }

    #[test]
    fn durees_et_lignes() {
        let run = |t: &str| json!({ "text": t });
        let link = |t: &str, id: &str| json!({ "text": t, "navigationEndpoint": { "browseEndpoint": { "browseId": id } } });
        let (artists, album, secs) = song_runs(&[link("Stromae", "UC1"), run(" • "), link("Racine carrée", "MPREb_x"), run(" • "), run("3:26"), run(" • "), run("1:02:03")]);
        assert_eq!(artists, [("Stromae".to_owned(), Some("UC1".to_owned()))]);
        assert_eq!(album.map(|a| a.0).as_deref(), Some("Racine carrée"));
        assert_eq!(secs, Some(3723)); // la dernière durée l'emporte, comme dans Python
        assert_eq!(song_runs(&[run("Artiste seul"), run(" • "), run("2020"), run(" • "), run("1,2M views")]).0, [("Artiste seul".to_owned(), None)]);
    }
}
