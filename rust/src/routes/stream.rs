//! `GET /stream/{source}/{id}` pour un fichier **déjà en cache** (`app/api/routers/stream.py`).
//!
//! Rust ne sert que le chemin sans état partagé : ligne de `stream_cache` + fichier sur le disque,
//! avec une requête `Range` simple. Tout le reste part chez Python — cache manquant (téléchargement,
//! lecture directe YouTube, verrous, pannes mémorisées), exclusifs, musique locale, `Range` multiple,
//! mal formé ou insatisfaisable, `HEAD` — parce que ces chemins partagent de l'état en mémoire avec
//! `/prepare`, `/wrong-version` et `/diagnose` (phase 3 suite : tout le groupe doit bouger ensemble).

use std::{collections::HashMap, io::SeekFrom, path::Path as FsPath, time::SystemTime};

use axum::{
    Router,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use super::{invalid, parse_bool, url_encode};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    proxy,
    repo::{self, FORMAT_CHOICES, QUALITY_CHOICES},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/stream/{source}/{source_id}", get(stream))
}

/// Date de modification en secondes, comme `st_mtime` de Python (flottant).
fn mtime(meta: &std::fs::Metadata) -> f64 {
    meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64())
}

/// `str(float)` de Python : au moins une décimale (`1700000000.0`).
fn py_float(x: f64) -> String {
    format!("{x:?}")
}

fn etag(mtime: f64, size: u64) -> String {
    format!("\"{:x}\"", md5::compute(format!("{}-{size}", py_float(mtime))))
}

fn http_date(mtime: f64) -> String {
    DateTime::<Utc>::from_timestamp(mtime as i64, 0).unwrap_or_default().format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

/// Un seul intervalle `bytes=a-b`, `a-` ou `-n`, satisfaisable : (début, fin exclue). Sinon `None` (Python répond).
fn single_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (units, spec) = header.split_once('=')?;
    if units.trim().to_lowercase() != "bytes" || spec.contains(',') {
        return None;
    }
    let (a, b) = spec.trim().split_once('-')?;
    let (a, b) = (a.trim(), b.trim());
    if !a.bytes().all(|c| c.is_ascii_digit()) || !b.bytes().all(|c| c.is_ascii_digit()) || (a.is_empty() && b.is_empty()) {
        return None;
    }
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (size.checked_sub(n)?, size)
    } else {
        let start: u64 = a.parse().ok()?;
        let end = match b.parse::<u64>() {
            Ok(b) if b < size => b + 1,
            _ => size,
        };
        (start, end)
    };
    (start < size && start <= end).then_some((start, end))
}

fn touch(path: String) {
    // Les titres écoutés récemment sont gardés en dernier lors du nettoyage du cache.
    tokio::task::spawn_blocking(move || {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
            let _ = f.set_modified(SystemTime::now());
        }
    });
}

async fn stream(
    State(s): State<AppState>,
    _: Approved,
    Path((source, source_id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
    req: Request,
) -> Result<Response, ApiError> {
    let quality = q.get("quality").map_or("best", String::as_str);
    let format = q.get("format").map_or("auto", String::as_str);
    if !QUALITY_CHOICES.contains(&quality) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Qualité inconnue : {quality}")));
    }
    if !FORMAT_CHOICES.contains(&format) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Format inconnu : {format}")));
    }
    if let Some(raw) = q.get("live") {
        if parse_bool(raw).is_none() {
            return Err(invalid(["query", "live"], "bool_parsing", "Input should be a valid boolean, unable to interpret input".into(), raw.clone().into(), serde_json::Value::Null));
        }
    }
    let python = |s: AppState, req: Request| async move { Ok(proxy::fallback(State(s), req).await) };
    // Exclusifs et musique locale : Python (le fichier lossless prime sur le cache).
    if source == "exclusive" || source == "local" || s.settings.local_music_dir {
        return python(s, req).await;
    }
    let Some((file_path, content_type)) = repo::stream_cache_get(&s.db, &source, &source_id, format, quality).await.map_err(ApiError::internal)? else {
        return python(s, req).await;
    };
    // Fichier manquant sur le disque : Python le retélécharge.
    if !tokio::fs::metadata(&file_path).await.is_ok_and(|m| m.is_file()) {
        return python(s, req).await;
    }
    touch(file_path.clone());
    let meta = tokio::fs::metadata(&file_path).await.map_err(ApiError::internal)?;
    let (size, modified) = (meta.len(), mtime(&meta));
    let (tag, last_modified) = (etag(modified, size), http_date(modified));

    let headers = req.headers();
    // `If-Range` qui ne correspond plus au fichier : Starlette renvoie le fichier entier.
    let if_range_ok = headers.get(header::IF_RANGE).and_then(|v| v.to_str().ok()).is_none_or(|v| v == tag || v == last_modified);
    let range = match headers.get(header::RANGE).and_then(|v| v.to_str().ok()).filter(|_| if_range_ok) {
        None => None,
        Some(h) => match single_range(h, size) {
            Some(r) => Some(r),
            None => return python(s, req).await,
        },
    };
    if req.method() != axum::http::Method::GET {
        return python(s, req).await;
    }

    let name = FsPath::new(&file_path).file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
    let encoded = url_encode(&name);
    let disposition = if encoded != name { format!("attachment; filename*=utf-8''{encoded}") } else { format!("attachment; filename=\"{name}\"") };

    let mut file = tokio::fs::File::open(&file_path).await.map_err(ApiError::internal)?;
    let (status, start, end) = match range {
        Some((a, b)) => (StatusCode::PARTIAL_CONTENT, a, b),
        None => (StatusCode::OK, 0, size),
    };
    file.seek(SeekFrom::Start(start)).await.map_err(ApiError::internal)?;
    let body = Body::from_stream(ReaderStream::with_capacity(file.take(end - start), 64 * 1024));
    let mut resp = Response::new(body);
    *resp.status_mut() = status;
    let h: &mut HeaderMap = resp.headers_mut();
    let set = |h: &mut HeaderMap, name: header::HeaderName, v: &str| {
        if let Ok(v) = HeaderValue::from_str(v) {
            h.insert(name, v);
        }
    };
    set(h, header::CONTENT_TYPE, &content_type);
    set(h, header::ACCEPT_RANGES, "bytes");
    set(h, header::CONTENT_DISPOSITION, &disposition);
    set(h, header::CONTENT_LENGTH, &(end - start).to_string());
    set(h, header::LAST_MODIFIED, &last_modified);
    set(h, header::ETAG, &tag);
    if status == StatusCode::PARTIAL_CONTENT {
        set(h, header::CONTENT_RANGE, &format!("bytes {start}-{}/{size}", end - 1));
    }
    Ok(resp.into_response())
}
