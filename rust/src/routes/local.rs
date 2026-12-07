//! Musique locale (`app/api/routers/local.py`) : état, analyse du dossier, liste, pochettes. Le fichier lui-même est servi par
//! `/stream/local/{id}` (voir `stream.rs`).

use std::path::PathBuf;

use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{int_param, share::request_base};
use crate::{
    app::AppState,
    auth::{Admin, ApiError, Approved},
    local_library,
    models::Track,
    repo::{self, LocalRow},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/local/status", get(status))
        .route("/local/scan", post(scan))
        .route("/local/tracks", get(tracks))
        .route("/local/tracks/{track_id}", get(one))
        .route("/local/cover/{track_id}", get(cover))
}

fn internal(e: sqlx::Error) -> ApiError {
    ApiError::internal(e)
}

fn root(s: &AppState) -> Result<PathBuf, ApiError> {
    match &s.settings.local_music_dir {
        Some(r) if r.is_dir() => Ok(r.clone()),
        _ => Err(ApiError::new(StatusCode::NOT_FOUND, "Musique locale non configurée : renseigne LOCAL_MUSIC_DIR (dossier existant sur le serveur).")),
    }
}

#[derive(Serialize)]
struct LocalTrack {
    #[serde(flatten)]
    track: Track,
    quality: String,
    lossless: bool,
}

fn local_track(base: &str, r: &LocalRow) -> LocalTrack {
    LocalTrack {
        track: Track { release_date: None, released: true,
            source: "local".into(),
            source_id: r.id.clone(),
            title: r.title.clone(),
            artist: r.artist.clone(),
            album: r.album.clone(),
            year: r.year.clone(),
            duration_seconds: r.duration_seconds,
            cover_url: Some(format!("{base}/local/cover/{}", r.id)),
            artist_source_id: None,
            album_source_id: None,
            bpm: None,
            disc_number: r.disc_number,
            track_number: r.track_number,
            artists: Vec::new(),
        },
        quality: local_library::row_quality_label(r),
        lossless: r.lossless != 0,
    }
}

async fn status(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Value>, ApiError> {
    // La musique locale est celle du propriétaire.
    let Some(root) = s.settings.local_music_dir.as_ref().filter(|_| c.is_admin) else {
        return Ok(Json(json!({ "enabled": false, "tracks": 0 })));
    };
    let (_, total) = repo::local_list(&s.db, "", 0, 1).await.map_err(internal)?;
    Ok(Json(json!({ "enabled": true, "available": root.is_dir(), "tracks": total })))
}

/// Relit le dossier : nouveaux fichiers ajoutés, modifiés relus, disparus oubliés.
async fn scan(State(s): State<AppState>, _: Admin) -> Result<Json<Value>, ApiError> {
    let root = root(&s)?;
    Ok(Json(local_library::scan(&s.db, &root).await.map_err(internal)?))
}

async fn tracks(State(s): State<AppState>, _: Admin, headers: HeaderMap, RawQuery(raw): RawQuery) -> Result<Json<Value>, ApiError> {
    let offset = int_param(raw.as_deref(), "offset", 0, 0, None)?;
    let limit = int_param(raw.as_deref(), "limit", 50, 1, Some(200))?;
    let q = url_value(raw.as_deref(), "q");
    root(&s)?;
    let (rows, total) = repo::local_list(&s.db, &q, offset, limit).await.map_err(internal)?;
    let base = request_base(&headers);
    let list: Vec<LocalTrack> = rows.iter().map(|r| local_track(&base, r)).collect();
    Ok(Json(json!({ "total": total, "tracks": list })))
}

/// Valeur décodée d'un paramètre de requête (vide s'il est absent).
fn url_value(raw: Option<&str>, name: &str) -> String {
    let pairs: std::collections::HashMap<String, String> = reqwest::Url::parse(&format!("http://x/?{}", raw.unwrap_or(""))).map(|u| u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect()).unwrap_or_default();
    pairs.get(name).cloned().unwrap_or_default()
}

async fn one(State(s): State<AppState>, _: Admin, headers: HeaderMap, Path(id): Path<String>) -> Result<Json<LocalTrack>, ApiError> {
    let row = repo::local_get(&s.db, &id).await.map_err(internal)?.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Titre inconnu."))?;
    Ok(Json(local_track(&request_base(&headers), &row)))
}

/// Sans jeton : une image <img> ne peut pas en envoyer, et l'identifiant (empreinte du chemin) ne se devine pas.
async fn cover(State(s): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let row = repo::local_get(&s.db, &id).await.map_err(internal)?;
    let found = match (&row, &s.settings.local_music_dir) {
        (Some(row), Some(root)) => {
            let (root, row) = (root.clone(), row.clone());
            tokio::task::spawn_blocking(move || local_library::resolve_path(&root, &row).and_then(|p| local_library::cover(&p))).await.ok().flatten()
        }
        _ => None,
    };
    let (data, mime) = found.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Pas de pochette."))?;
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "public, max-age=86400".into())], data).into_response())
}
