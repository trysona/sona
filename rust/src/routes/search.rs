//! Recherche (`app/api/routers/search.py`). Deezer ici ; dès qu'il faut iTunes, YouTube
//! Music ou un lien à résoudre, la requête part chez Python. `POST /resolve` y reste.
//!
//! Les `query_id` : chaque processus connaît les siens. Un identifiant inconnu de Rust
//! (minté par Python) est relayé tel quel, et inversement Python ne verra jamais ceux de Rust
//! (les pages suivantes d'une recherche Rust reviennent ici).

use std::{collections::HashMap, time::Duration};

use axum::{
    Json, Router,
    extract::{Query, RawQuery, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use tokio::time::{Instant, timeout, timeout_at};

use super::{int_param, invalid, url_encode};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    models::{Album, AlbumInfo, Artist, Track, TrackInfo},
    proxy,
    search::{self, ARTIST_MATCH_RATIO, Archives, CachedQuery, FALLBACK_POOL, Suggestion},
};

const FEATS_LOOKUP_MAX: usize = 12;
const FEATS_LOOKUP_BUDGET: Duration = Duration::from_millis(700);
const SUGGEST_BUDGET: Duration = Duration::from_secs(2);
const LEAD_BUDGET: Duration = Duration::from_millis(1500);
const SUGGEST_ARTISTS: usize = 3;
const POPULAR: &str = "RANKING";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/search", get(search_tracks))
        .route("/search/artists", get(search_artists))
        .route("/search/albums", get(search_albums))
        .route("/search/suggest", get(suggest))
}

/// `q` obligatoire (422 si absent), non vide une fois nettoyé (400).
fn required_text(q: &HashMap<String, String>, empty_means_400: bool) -> Result<String, ApiError> {
    let Some(raw) = q.get("q") else {
        return Err(invalid(["query", "q"], "missing", "Field required".into(), serde_json::Value::Null, serde_json::Value::Null));
    };
    let text = raw.trim().to_owned();
    if text.is_empty() && empty_means_400 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Paramètre `q` vide."));
    }
    Ok(text)
}

async fn archives(s: &AppState) -> Result<Archives, ApiError> {
    Archives::load(&s.db).await.map_err(ApiError::internal)
}

async fn search_artists(
    State(s): State<AppState>,
    _: Approved,
    Query(q): Query<HashMap<String, String>>,
    RawQuery(raw): RawQuery,
    req: Request,
) -> Result<Response, ApiError> {
    let limit = int_param(raw.as_deref(), "limit", 10, 1, Some(50))?;
    let text = required_text(&q, true)?;
    let found = s.deezer.search_artists(&text, search::ARTIST_POOL.max(limit as usize)).await.unwrap_or_else(|e| {
        tracing::warn!("Recherche d'artistes Deezer indisponible pour {text:?}: {e}");
        Vec::new()
    });
    if found.is_empty() {
        if s.playback.ytdlp.is_none() {
            return Ok(proxy::fallback(State(s), req).await);
        }
        // Repli YouTube Music : les artistes confidentiels n'existent parfois que là.
        let artists = s.playback.ytmusic.search_artists(&text, limit as usize).await.unwrap_or_else(|e| {
            tracing::warn!("Recherche d'artistes YouTube Music échouée pour {text:?}: {e}");
            Vec::new()
        });
        return Ok(Json(artists.into_iter().map(Artist::from).collect::<Vec<_>>()).into_response());
    }
    let artists = search::tidy_artists(&text, archives(&s).await?.keep_artists(found));
    Ok(Json(artists.into_iter().take(limit as usize).map(Artist::from).collect::<Vec<_>>()).into_response())
}

async fn search_albums(
    State(s): State<AppState>,
    _: Approved,
    Query(q): Query<HashMap<String, String>>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<Album>>, ApiError> {
    let limit = int_param(raw.as_deref(), "limit", 10, 1, Some(50))?;
    let text = required_text(&q, true)?;
    let (albums, artists) = tokio::join!(s.deezer.search_albums(&text, limit as usize), known_artists(&s, &text));
    let albums = search::rank_albums(&text, search::lead_artist(&text, &artists), albums.unwrap_or_else(|e| {
        tracing::warn!("Recherche d'albums Deezer indisponible pour {text:?}: {e}");
        Vec::new()
    }));
    let archives = archives(&s).await?;
    let mut albums: Vec<_> = albums.into_iter().filter(|a| archives.keep_album_artist(&a.artist)).collect();
    add_album_artists(&s, &mut albums).await;
    Ok(Json(albums.into_iter().map(Album::from).collect()))
}

/// « Gazo & Tiakola » dès la liste : la recherche Deezer ne donne que le premier artiste d'un album en commun (au mieux, vite).
async fn add_album_artists(s: &AppState, albums: &mut [AlbumInfo]) {
    let todo: Vec<(usize, String)> = albums.iter().enumerate().filter(|(_, a)| a.source == "deezer").take(FEATS_LOOKUP_MAX).map(|(i, a)| (i, a.source_id.clone())).collect();
    let mut found = stream::iter(todo).map(|(i, id)| async move { (i, s.deezer.album_artists(&id).await.ok()) }).buffer_unordered(6);
    let deadline = Instant::now() + FEATS_LOOKUP_BUDGET;
    while let Ok(Some((i, artists))) = timeout_at(deadline, found.next()).await {
        albums[i].artists = artists.unwrap_or_default();
    }
}

/// Les artistes de la saisie, triés, pour classer titres et albums. Au mieux : lente ou en panne, la recherche s'en passe.
async fn known_artists(s: &AppState, text: &str) -> Vec<crate::models::ArtistInfo> {
    match timeout(LEAD_BUDGET, s.deezer.search_artists(text, search::ARTIST_POOL)).await {
        Ok(Ok(found)) => search::tidy_artists(text, found),
        _ => Vec::new(),
    }
}

/// Quelques artistes puis quelques titres pour la saisie en cours. Au mieux : lent ou en panne,
/// la liste est simplement vide.
async fn suggest(
    State(s): State<AppState>,
    _: Approved,
    Query(q): Query<HashMap<String, String>>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<Suggestion>>, ApiError> {
    let limit = int_param(raw.as_deref(), "limit", 8, 1, Some(12))? as usize;
    let text = required_text(&q, false)?;
    if text.chars().count() < 2 {
        return Ok(Json(Vec::new()));
    }
    let key = text.to_lowercase();
    if let Some(hit) = s.suggest.get(&key) {
        return Ok(Json(hit.into_iter().take(limit).collect()));
    }
    let titles = async {
        s.deezer.search_tracks(&text, 0, 6, Some(POPULAR)).await.map(|(found, _)| search::tidy_results(&text, found))
    };
    let (artists, titles) = tokio::join!(known_artists(&s, &text), timeout(SUGGEST_BUDGET, titles));
    let archives = archives(&s).await?;
    let titles = search::rank_tracks(&text, search::lead_artist(&text, &artists), archives.keep_tracks(titles.ok().and_then(Result::ok).unwrap_or_default()));
    let artists = archives.keep_artists(artists).into_iter().take(SUGGEST_ARTISTS);
    let out: Vec<Suggestion> = artists
        .map(|a| Suggestion {
            kind: "artist",
            text: a.name,
            subtitle: Some("Artiste".into()),
            picture_url: a.picture_url,
            source: a.source,
            source_id: a.source_id,
            artist_source_id: None,
        })
        .chain(titles.into_iter().map(|t| Suggestion {
            kind: "track",
            text: t.title,
            subtitle: Some(t.artist),
            picture_url: t.cover_url,
            source: t.source,
            source_id: t.source_id,
            artist_source_id: t.artist_source_id,
        }))
        .collect();
    if !out.is_empty() {
        s.suggest.put(key, out.clone());
    }
    Ok(Json(out.into_iter().take(limit).collect()))
}

#[derive(Serialize)]
struct SearchResponse {
    query_id: String,
    provider: Option<&'static str>,
    total: i64,
    tracks: Vec<Track>,
}

enum Outcome {
    Found(&'static str, Vec<TrackInfo>, i64),
    /// Page au-delà des résultats de la source retenue.
    Empty(i64),
    /// Il faut iTunes ou YouTube : Python.
    Python,
    /// La source retenue est en panne.
    Down,
}

// shortcut: première page seulement (une vingtaine de titres, Python en demande 40) ; suivre la continuation si la 5e page manque.
async fn youtube_titles(s: &AppState, text: &str, index: usize, limit: usize) -> (Vec<TrackInfo>, i64) {
    let found = s.playback.ytmusic.search(text, crate::ytmusic::Filter::Songs).await.unwrap_or_else(|e| {
        tracing::warn!("Recherche YouTube Music échouée pour {text:?}: {e}");
        Vec::new()
    });
    let total = found.len() as i64;
    let tracks = found.into_iter().skip(index).take(limit).map(|c| TrackInfo { release_date: None, popularity: None,
        source: "youtube".into(),
        source_id: c.video_id,
        title: c.title,
        artist: if c.artist.is_empty() { "Artiste inconnu".into() } else { c.artist },
        album: c.album,
        year: None,
        duration_seconds: c.duration_seconds,
        cover_url: c.cover_url,
        artist_source_id: c.artist_id,
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    });
    (tracks.collect(), total)
}

/// Le moteur YouTube général tolère mieux les requêtes tronquées ou mal orthographiées.
async fn youtube_raw_titles(ytdlp: &crate::ytdlp::Ytdlp, text: &str, index: usize, limit: usize) -> (Vec<TrackInfo>, i64) {
    let data = ytdlp.search_flat(text, FALLBACK_POOL).await.unwrap_or_else(|e| {
        tracing::warn!("Recherche YouTube (yt-dlp) échouée pour {text:?}: {e}");
        serde_json::Value::Null
    });
    let found: Vec<TrackInfo> = data["entries"].as_array().into_iter().flatten().filter_map(crate::media::track_from_search).collect();
    let total = found.len() as i64;
    (found.into_iter().skip(index).take(limit).collect(), total)
}

/// Cascade de `search_tracks` : Deezer, artiste Deezer, iTunes, YouTube Music puis YouTube. Sans yt-dlp, YouTube reste à Python.
async fn cascade(s: &AppState, query: &CachedQuery, index: usize, limit: usize) -> Outcome {
    let order: &[&'static str] = match query.provider {
        Some(p) => &[p],
        None => &["deezer", "deezer_artist", "apple", "youtube", "youtube_raw"],
    };
    let mut failures = 0;
    for &name in order {
        let tried: Result<(Vec<TrackInfo>, i64), String> = match name {
            "deezer" => s.deezer.search_tracks(&query.text, index, limit, Some(POPULAR)).await.map_err(|e| e.to_string()),
            "deezer_artist" => artist_titles(s, &query.text, index, limit).await.map_err(|e| e.to_string()),
            "apple" => apple_titles(s, &query.text, index, limit).await.map_err(|e| e.to_string()),
            _ => match &s.playback.ytdlp {
                None => return Outcome::Python,
                Some(y) if name == "youtube_raw" => Ok(youtube_raw_titles(y, &query.text, index, limit).await),
                Some(_) => Ok(youtube_titles(s, &query.text, index, limit).await),
            },
        };
        match tried {
            Ok((tracks, total)) if !tracks.is_empty() => return Outcome::Found(name, tracks, total),
            Ok((_, total)) if query.provider == Some(name) => return Outcome::Empty(total),
            Ok(_) => {}
            Err(e) => {
                failures += 1;
                tracing::warn!("Recherche {name} indisponible pour {:?}: {e}", query.text);
            }
        }
    }
    if failures == order.len() { Outcome::Down } else { Outcome::Empty(0) }
}

/// La recherche de morceaux Deezer ne tolère pas les fautes, celle d'artistes si : quand la saisie
/// ressemble à un nom d'artiste, ses titres populaires.
async fn artist_titles(s: &AppState, text: &str, index: usize, limit: usize) -> Result<(Vec<TrackInfo>, i64), crate::deezer::DeezerError> {
    let artists = search::rank_artists(text, s.deezer.search_artists(text, 5).await?);
    let Some(best) = artists.into_iter().find(|a| search::name_similarity(text, &a.name) >= ARTIST_MATCH_RATIO) else {
        return Ok((Vec::new(), 0));
    };
    let pool = s.deezer.top_tracks(&best.source_id, FALLBACK_POOL).await?;
    let total = pool.len() as i64;
    Ok((pool.into_iter().skip(index).take(limit).collect(), total))
}

/// Le premier résultat de la cascade (reconnaissance d'un titre).
pub async fn first_track(s: &AppState, text: String) -> Option<TrackInfo> {
    match cascade(s, &CachedQuery { text, provider: None }, 0, 5).await {
        Outcome::Found(_, tracks, _) => tracks.into_iter().next(),
        _ => None,
    }
}

/// Artistes en featuring : lus sur la fiche des premiers titres (au mieux, vite).
async fn add_feats(s: &AppState, tracks: &mut [TrackInfo]) {
    let todo: Vec<(usize, String)> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.source == "deezer" && t.artists.is_empty())
        .take(FEATS_LOOKUP_MAX)
        .map(|(i, t)| (i, t.source_id.clone()))
        .collect();
    let mut found = stream::iter(todo)
        .map(|(i, id)| async move { (i, s.deezer.track(&id).await.ok()) })
        .buffer_unordered(6);
    let deadline = Instant::now() + FEATS_LOOKUP_BUDGET;
    while let Ok(Some((i, full))) = timeout_at(deadline, found.next()).await {
        if let Some(full) = full {
            tracks[i].artists = full.artists;
        }
    }
}

async fn search_tracks(
    State(s): State<AppState>,
    _: Approved,
    Query(q): Query<HashMap<String, String>>,
    RawQuery(raw): RawQuery,
    req: Request,
) -> Result<Response, ApiError> {
    let offset = int_param(raw.as_deref(), "offset", 0, 0, None)? as usize;
    let limit = int_param(raw.as_deref(), "limit", 20, 1, Some(50))? as usize;
    let (cached, id) = match q.get("query_id").filter(|i| !i.is_empty()) {
        Some(id) => match s.queries.get(id) {
            Some(cached) => (cached, id.clone()),
            // Identifiant d'une recherche menée par Python (ou périmé : 404 de sa part).
            None => return Ok(proxy::fallback(State(s), req).await),
        },
        None => match q.get("q").map(|t| t.trim()).filter(|t| !t.is_empty()) {
            Some(text) => {
                let cached = CachedQuery { text: text.to_owned(), provider: None };
                (cached.clone(), s.queries.put(cached))
            }
            None => return Err(ApiError::new(StatusCode::BAD_REQUEST, "Paramètre `q` ou `query_id` requis.")),
        },
    };

    // Première page : l'artiste visé se cherche en même temps, il décide de l'ordre.
    let artists = async { if offset == 0 { known_artists(&s, &cached.text).await } else { Vec::new() } };
    let (outcome, artists) = tokio::join!(cascade(&s, &cached, offset, limit), artists);
    let (provider, mut tracks, total) = match outcome {
        Outcome::Found(name, tracks, total) => {
            s.queries.set_provider(&id, name);
            (Some(name), tracks, total)
        }
        Outcome::Empty(total) => (cached.provider, Vec::new(), total),
        Outcome::Down => return Err(ApiError::new(StatusCode::BAD_GATEWAY, "Aucune source de recherche disponible.")),
        Outcome::Python => {
            // Un `query_id` seul n'apprend rien à Python : on lui redonne le texte.
            let (mut parts, body) = req.into_parts();
            let uri = format!("/search?q={}&offset={offset}&limit={limit}", url_encode(&cached.text));
            parts.uri = uri.parse().map_err(ApiError::internal)?;
            return Ok(proxy::fallback(State(s), Request::from_parts(parts, body)).await);
        }
    };

    // Pas de ré-ordonnancement d'une page suivante : l'ordre de la source fait foi.
    tracks = search::tidy_results(if offset == 0 { &cached.text } else { "" }, tracks);
    if offset == 0 {
        tracks = search::rank_tracks(&cached.text, search::lead_artist(&cached.text, &artists), tracks);
    }
    tracks = archives(&s).await?.keep_tracks(tracks);
    add_feats(&s, &mut tracks).await;
    Ok(Json(SearchResponse { query_id: id, provider, total, tracks: tracks.into_iter().map(Into::into).collect() }).into_response())
}

/// iTunes n'a pas de décalage : un lot, paginé ici.
async fn apple_titles(s: &AppState, text: &str, index: usize, limit: usize) -> Result<(Vec<TrackInfo>, i64), crate::apple::AppleError> {
    let pool = s.apple.search_tracks(text, FALLBACK_POOL).await?;
    let total = pool.len() as i64;
    Ok((pool.into_iter().skip(index).take(limit).collect(), total))
}
