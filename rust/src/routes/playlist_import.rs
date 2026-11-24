//! Import de playlists (`app/api/routers/playlists.py`) : lancer un import, suivre son rapport, corriger un titre,
//! resynchroniser. Rust lit les playlists Deezer, SoundCloud (playlists et likes), Spotify sans API (les 100 premiers titres) et celles envoyées
//! par l'app (`/import-tracks`) ; Apple Music, YouTube, les liens courts, Spotify avec API et l'action `link` d'une correction partent chez Python.

use std::collections::HashMap;

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Path, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    body_error, check_items, check_len, decode_body, path_id,
    playlists::{PlaylistOut, out, owned},
};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    import_playlist::{self, ExternalPlaylist},
    models::{Track, TrackInfo},
    proxy,
    repo::{self, ImportItem, Val},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me/playlists/import", post(import))
        .route("/me/playlists/import-tracks", post(import_tracks))
        .route("/me/playlists/{playlist_id}/reimport", post(reimport))
        .route("/me/playlists/{playlist_id}/sync", post(reimport))
        .route("/me/playlists/{playlist_id}/import", get(report))
        .route("/me/playlists/{playlist_id}/import/{item_id}", post(fix))
}

const KNOWN_SOURCES: [&str; 5] = ["deezer", "apple", "spotify", "youtube", "soundcloud"];

fn bad(msg: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

fn internal(e: sqlx::Error) -> ApiError {
    ApiError::internal(e)
}

async fn read_body(req: Request) -> Result<(axum::http::request::Parts, axum::body::Bytes), ApiError> {
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 8 * 1024 * 1024).await.map_err(ApiError::internal)?;
    Ok((parts, bytes))
}

fn accepted(p: PlaylistOut) -> Response {
    (StatusCode::ACCEPTED, Json(p)).into_response()
}

// ── Lancer un import ─────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ImportReq {
    url: String,
}

async fn import(State(s): State<AppState>, Approved(c): Approved, req: Request) -> Result<Response, ApiError> {
    let (parts, bytes) = read_body(req).await?;
    let body: ImportReq = decode_body(&bytes)?;
    check_len("url", &body.url, 1, 2000)?;
    let Some(link) = import_playlist::native_link(&body.url, !s.settings.spotify_configured) else {
        if crate::links::extract_first_url(&body.url).is_none() {
            return Err(bad("Colle le lien de partage d'une playlist Deezer, Spotify, Apple Music, YouTube ou SoundCloud."));
        }
        return Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await);
    };
    let id = repo::playlist_create_import(&s.db, c.user_id, "Import en cours…", link.source, Some(&link.url)).await.map_err(internal)?;
    import_playlist::spawn_import(s.clone(), id, Some(link), false, None);
    Ok(accepted(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

#[derive(Deserialize)]
struct DeviceTrack {
    title: String,
    artist: String,
    album: Option<String>,
    duration_seconds: Option<i64>,
    apple_id: Option<String>,
}

#[derive(Deserialize)]
struct ImportTracksReq {
    name: String,
    tracks: Vec<DeviceTrack>,
}

/// Playlist lue par l'app dans la bibliothèque Musique de l'iPhone : la liste complète, là où la page publique d'Apple s'arrête à 300.
async fn import_tracks(State(s): State<AppState>, Approved(c): Approved, req: Request) -> Result<Response, ApiError> {
    let (_, bytes) = read_body(req).await?;
    let body: ImportTracksReq = decode_body(&bytes)?;
    check_len("name", &body.name, 1, 200)?;
    check_items("tracks", body.tracks.len(), 1, 3000)?;
    for (i, t) in body.tracks.iter().enumerate() {
        for (field, value) in [("title", &t.title), ("artist", &t.artist)] {
            if value.is_empty() {
                return Err(body_error(vec![json!("body"), json!("tracks"), json!(i), json!(field)], "string_too_short", "String should have at least 1 character".into(), json!(value), json!({ "min_length": 1 })));
            }
        }
    }
    let tracks: Vec<TrackInfo> = body
        .tracks
        .into_iter()
        .map(|t| {
            let apple_id = t.apple_id.as_deref().map(str::trim).filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).unwrap_or("").to_owned();
            TrackInfo { source: "apple".into(), source_id: apple_id, title: t.title, artist: t.artist, album: t.album, year: None, duration_seconds: t.duration_seconds, cover_url: None, artist_source_id: None, album_source_id: None, preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: Vec::new() }
        })
        .collect();
    let name = body.name.trim().to_owned();
    let id = repo::playlist_create_import(&s.db, c.user_id, &name.chars().take(200).collect::<String>(), "apple", None).await.map_err(internal)?;
    let playlist = ExternalPlaylist { name, description: None, cover_url: None, tracks, note: None };
    import_playlist::spawn_import(s.clone(), id, None, false, Some(playlist));
    Ok(accepted(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

/// Resynchronise une playlist importée : relit la playlist d'origine et ajoute les titres apparus depuis.
async fn reimport(State(s): State<AppState>, Approved(c): Approved, Path(id): Path<String>, req: Request) -> Result<Response, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    let playlist = owned(&s.db, c.user_id, id).await?;
    let Some(origin_url) = playlist.origin_url.clone().filter(|u| !u.is_empty()) else {
        return Err(bad("Cette playlist n'a pas été importée : rien à mettre à jour."));
    };
    if playlist.import_status == "importing" {
        return Err(bad("Import déjà en cours."));
    }
    let Some(link) = import_playlist::native_link(&origin_url, !s.settings.spotify_configured) else {
        return Ok(proxy::fallback(State(s), req).await);
    };
    repo::playlist_update_fields(
        &s.db,
        id,
        vec![("import_status", Val::Text(Some("importing".into()))), ("import_total", Val::Int(None)), ("import_done", Val::Int(Some(0))), ("import_error", Val::Text(None))],
    )
    .await
    .map_err(internal)?;
    import_playlist::spawn_import(s.clone(), id, Some(link), true, None);
    Ok(accepted(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

// ── Rapport et corrections ───────────────────────────────────────────────────

#[derive(Serialize)]
struct ItemOut {
    id: Option<i64>,
    position: i64,
    status: String,
    reason: Option<String>,
    original: Track,
    matched: Option<Track>,
    entry_id: Option<i64>,
    fixed: bool,
}

impl From<ImportItem> for ItemOut {
    fn from(i: ImportItem) -> Self {
        ItemOut { id: i.id, position: i.position, status: i.status, reason: i.reason, original: i.original.into(), matched: i.matched.map(Into::into), entry_id: i.entry_id, fixed: i.fixed }
    }
}

async fn report(State(s): State<AppState>, Approved(c): Approved, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    let playlist = owned(&s.db, c.user_id, id).await?;
    let counts = repo::import_counts(&s.db, id).await.map_err(internal)?;
    let items = repo::import_items(&s.db, id, q.get("status").map(String::as_str)).await.map_err(internal)?;
    let count = |k: &str| counts.get(k).copied().unwrap_or(0);
    let items: Vec<ItemOut> = items.into_iter().map(Into::into).collect();
    Ok(Json(json!({
        "playlist": out(&s.db, c.user_id, playlist).await?,
        "counts": { "found": count("found"), "uncertain": count("uncertain"), "missing": count("missing") },
        "items": items,
    })))
}

#[derive(Deserialize)]
struct FixReq {
    action: String,
    track: Option<Track>,
    url: Option<String>,
}

fn track_to_info(t: Track) -> TrackInfo {
    TrackInfo { source: t.source, source_id: t.source_id, title: t.title, artist: t.artist, album: t.album, year: t.year, duration_seconds: t.duration_seconds, cover_url: t.cover_url, artist_source_id: t.artist_source_id, album_source_id: t.album_source_id, preview_url: None, isrc: None, bpm: None, disc_number: t.disc_number, track_number: t.track_number, artists: t.artists }
}

/// Corrige un titre importé : le valider, le retirer, en choisir un autre dans la recherche. Coller un lien YouTube / SoundCloud
/// (`link`) reste chez Python.
async fn fix(State(s): State<AppState>, Approved(c): Approved, Path((id, item)): Path<(String, String)>, req: Request) -> Result<Response, ApiError> {
    let (id, item) = (path_id(&id, "playlist_id")?, path_id(&item, "item_id")?);
    let (parts, bytes) = read_body(req).await?;
    let body: FixReq = decode_body(&bytes)?;
    if let Some(u) = &body.url {
        check_len("url", u, 0, 500)?;
    }
    if body.action == "link" {
        return Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await);
    }
    owned(&s.db, c.user_id, id).await?;
    let fixed = match body.action.as_str() {
        "replace" => {
            let track = body.track.ok_or_else(|| bad("Choisis le titre à mettre à la place."))?;
            if !KNOWN_SOURCES.contains(&track.source.as_str()) {
                return Err(bad(&format!("Source inconnue : {}", track.source)));
            }
            import_playlist::fix_item(&s, id, item, "replace", Some(track_to_info(track))).await
        }
        "accept" | "remove" => import_playlist::fix_item(&s, id, item, &body.action, None).await,
        _ => return Err(bad("Correction inconnue (accept, remove, replace ou link).")),
    };
    let fixed = fixed.map_err(|e| bad(&e.0))?;
    Ok(Json(ItemOut::from(fixed)).into_response())
}
