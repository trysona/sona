//! Exclus, écriture et lecture du fichier (`app/api/routers/exclusives.py`, `services/exclusives.py`) : ajout d'un titre (le corps de
//! la requête EST le fichier audio, jamais lu en entier en mémoire), versions, pochette, suppression, et le fichier rassemblé
//! depuis Discord pour `/stream/exclusive/{id}`.

use std::{
    collections::HashMap,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use futures_util::StreamExt;
use rand::RngExt;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::{
    exclusives::{KINDS, MAIN, internal, not_found, one_track, pick_version, storage, track, versions_of},
    int_param, invalid,
    share::request_base as request_base_pub,
};
use crate::{
    app::AppState,
    audio_probe::{self, media_type, suffix_of},
    auth::{Admin, ApiError},
    discord_storage::{Chunk, DiscordStorage, StorageError},
    repo::{self, Exclusive, ExclusiveVersion},
};

const MAX_AUDIO_BYTES: u64 = 300 * 1024 * 1024;
const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/exclusives", post(add))
        .route("/exclusives/{exclusive_id}", delete(remove))
        .route("/exclusives/{exclusive_id}/versions", post(add_version))
        .route("/exclusives/{exclusive_id}/versions/{version_id}", delete(delete_version))
        .route("/exclusives/{exclusive_id}/cover", post(set_cover))
}

type Params = HashMap<String, String>;

fn storage_error(e: StorageError) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, &format!("Stockage Discord : {e}"))
}

fn enabled_storage(s: &AppState) -> Result<DiscordStorage, ApiError> {
    let st = storage(s);
    if st.enabled() { Ok(st) } else { Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Exclus non configurés : renseigne DISCORD_STORAGE_WEBHOOK (webhook du salon de stockage).")) }
}

// ── Fichier rassemblé depuis Discord ─────────────────────────────────────────

static LOCKS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);

fn chunks_of(raw: &str) -> Vec<Chunk> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// Fichier complet sur disque : rassemblé depuis Discord à la première lecture (`name` : l'exclu, ou `exclu_version`).
async fn materialize(st: &DiscordStorage, cache_dir: &FsPath, name: &str, filename: &str, chunks_json: &str) -> Result<PathBuf, StorageError> {
    tokio::fs::create_dir_all(cache_dir).await.map_err(|e| StorageError::Other(e.to_string()))?;
    let target = cache_dir.join(format!("{name}{}", suffix_with_dot(filename)));
    if tokio::fs::metadata(&target).await.is_ok_and(|m| m.is_file()) {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&target) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        return Ok(target);
    }
    let lock = LOCKS.lock().unwrap().entry(name.to_owned()).or_default().clone();
    let _guard = lock.lock().await;
    if tokio::fs::metadata(&target).await.is_ok_and(|m| m.is_file()) {
        return Ok(target);
    }
    let partial = PathBuf::from(format!("{}.part", target.display()));
    let result: Result<(), StorageError> = async {
        let mut out = tokio::fs::File::create(&partial).await.map_err(|e| StorageError::Other(e.to_string()))?;
        for mut chunk in chunks_of(chunks_json) {
            out.write_all(&st.read(&mut chunk).await?).await.map_err(|e| StorageError::Other(e.to_string()))?;
        }
        out.flush().await.map_err(|e| StorageError::Other(e.to_string()))
    }
    .await;
    match result {
        Ok(()) => tokio::fs::rename(&partial, &target).await.map_err(|e| StorageError::Other(e.to_string()))?,
        Err(e) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(e);
        }
    }
    Ok(target)
}

/// `Path(nom).suffix` : l'extension avec son point (la casse du nom stocké est gardée).
fn suffix_with_dot(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or("");
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i..].to_owned(),
        _ => String::new(),
    }
}

/// Fichier d'un exclu pour `/stream` : la version demandée, sinon selon la qualité des réglages.
pub(super) async fn exclusive_file(s: &AppState, id: &str, quality: &str, version: Option<&str>) -> Result<(PathBuf, String), ApiError> {
    let row = repo::exclusive_get(&s.db, id).await.map_err(internal)?.ok_or_else(not_found)?;
    let st = storage(s);
    if !st.enabled() {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Stockage des exclus non configuré."));
    }
    let extras = repo::exclusive_versions(&s.db, Some(id)).await.map_err(internal)?;
    let versions = versions_of(&row, extras.get(id).map_or(&[][..], Vec::as_slice));
    let chosen = pick_version(&versions, quality, version);
    let name = if chosen.id == MAIN { id.to_owned() } else { format!("{id}_{}", chosen.id) };
    let path = materialize(&st, &s.settings.exclusives_cache_dir, &name, chosen.filename(), chosen.chunks()).await.map_err(storage_error)?;
    // Comme le cache des titres : les exclus les moins écoutés sont rassemblés de nouveau au besoin.
    let (dir, max, keep) = (s.settings.exclusives_cache_dir.clone(), s.settings.stream_cache_max_mb * 1024 * 1024, path.clone());
    let _ = tokio::task::spawn_blocking(move || crate::playback::prune_cache(&dir, max, Some(&keep))).await;
    Ok((path, chosen.mime().to_owned()))
}

/// Efface du cache disque les fichiers dont le nom commence par `prefix`.
async fn clear_cache(s: &AppState, prefix: &str) {
    let Ok(mut entries) = tokio::fs::read_dir(&s.settings.exclusives_cache_dir).await else { return };
    while let Ok(Some(e)) = entries.next_entry().await {
        if e.file_name().to_string_lossy().starts_with(prefix) {
            let _ = tokio::fs::remove_file(e.path()).await;
        }
    }
}

// ── Réception d'un fichier ───────────────────────────────────────────────────

enum SpoolError {
    TooBig,
    Io(String),
}

/// Copie le corps de la requête dans un fichier temporaire (pas en mémoire).
async fn spool(body: Body, suffix: &str, limit: u64) -> Result<(tempfile::TempPath, u64), SpoolError> {
    let io = |e: std::io::Error| SpoolError::Io(e.to_string());
    let tmp = tempfile::Builder::new().prefix("sona-exclu-").suffix(suffix).tempfile().map_err(io)?;
    let (file, path) = tmp.into_parts();
    let mut out = tokio::fs::File::from_std(file);
    let mut size = 0u64;
    let mut stream = body.into_data_stream();
    while let Some(part) = stream.next().await {
        let part = part.map_err(|e| SpoolError::Io(e.to_string()))?;
        size += part.len() as u64;
        if size > limit {
            return Err(SpoolError::TooBig);
        }
        out.write_all(&part).await.map_err(io)?;
    }
    out.flush().await.map_err(io)?;
    Ok((path, size))
}

fn spool_error(e: SpoolError) -> ApiError {
    match e {
        SpoolError::TooBig => ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Fichier trop gros."),
        SpoolError::Io(m) => ApiError::internal(m),
    }
}

/// Extension reconnue d'après le nom, sinon le type MIME envoyé.
fn audio_suffix(filename: &str, content_type: Option<&str>) -> String {
    let s = suffix_of(filename);
    if media_type(&s).is_some() {
        return s;
    }
    match content_type.unwrap_or("").split(';').next().unwrap_or("").trim() {
        "audio/mpeg" | "audio/mp3" => ".mp3",
        "audio/flac" => ".flac",
        "audio/wav" | "audio/x-wav" => ".wav",
        "audio/aiff" | "audio/x-aiff" => ".aif",
        "audio/opus" => ".opus",
        _ => "",
    }
    .to_owned()
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill(&mut buf[..]);
    hex::encode(buf)
}

fn clean_year(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|y| y.chars().count() == 4 && y.chars().all(|c| c.is_ascii_digit())).map(str::to_owned)
}

/// Paramètre de requête texte : 422 comme FastAPI (`Query(min_length=, max_length=)`).
fn text_param(q: &Params, name: &str, required: bool, min: usize, max: usize) -> Result<Option<String>, ApiError> {
    let Some(v) = q.get(name) else {
        return if required { Err(invalid(["query", name], "missing", "Field required".into(), serde_json::Value::Null, serde_json::Value::Null)) } else { Ok(None) };
    };
    let n = v.chars().count();
    if n < min {
        return Err(invalid(["query", name], "string_too_short", format!("String should have at least {min} character{}", if min > 1 { "s" } else { "" }), json!(v), json!({ "min_length": min })));
    }
    if n > max {
        return Err(invalid(["query", name], "string_too_long", format!("String should have at most {max} characters"), json!(v), json!({ "max_length": max })));
    }
    Ok(Some(v.clone()))
}

fn optional_int(raw: Option<&str>, name: &str, ge: i64, le: i64) -> Result<Option<i64>, ApiError> {
    let present = raw.unwrap_or("").split('&').any(|kv| kv.strip_prefix(name).is_some_and(|r| r.starts_with('=')));
    if present { int_param(raw, name, 0, ge, Some(le)).map(Some) } else { Ok(None) }
}

fn unsupported() -> ApiError {
    ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Format audio non reconnu (MP3, FLAC, M4A, WAV…).")
}

async fn probe(path: PathBuf) -> audio_probe::Probed {
    tokio::task::spawn_blocking(move || audio_probe::probe(&path)).await.unwrap_or_default()
}

fn content_type(headers: &HeaderMap) -> Option<String> {
    headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_owned)
}

/// Ajoute un exclu : le corps de la requête EST le fichier audio.
async fn add(State(s): State<AppState>, _: Admin, headers: HeaderMap, RawQuery(raw): RawQuery, Query(q): Query<Params>, body: Body) -> Result<Response, ApiError> {
    let title = text_param(&q, "title", true, 1, 200)?.unwrap_or_default();
    let artist = text_param(&q, "artist", true, 1, 200)?.unwrap_or_default();
    let artist_source = text_param(&q, "artist_source", false, 0, 40)?;
    let artist_source_id = text_param(&q, "artist_source_id", false, 0, 120)?;
    let year = text_param(&q, "year", false, 0, 4)?;
    let kind = q.get("kind").cloned().unwrap_or_else(|| "exclu".into());
    let filename = text_param(&q, "filename", false, 0, 300)?.unwrap_or_default();
    let persona = text_param(&q, "persona", false, 0, 100)?;
    let album = text_param(&q, "album", false, 0, 200)?;
    let album_kind = q.get("album_kind").cloned();
    let track_number = optional_int(raw.as_deref(), "track_number", 1, 999)?;
    let release_order = optional_int(raw.as_deref(), "release_order", 0, 9999)?;

    let st = enabled_storage(&s)?;
    let ctype = content_type(&headers);
    let suffix = audio_suffix(&filename, ctype.as_deref());
    if suffix.is_empty() {
        return Err(unsupported());
    }
    let (path, size) = spool(body, &suffix, MAX_AUDIO_BYTES).await.map_err(spool_error)?;
    if size == 0 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Fichier vide."));
    }
    let (title, artist) = (title.trim().to_owned(), artist.trim().to_owned());
    let info = probe(path.to_path_buf()).await;
    let chunks = st.store_file(&path, &format!("exclu{suffix}")).await.map_err(storage_error)?;
    let cover = match &info.cover {
        Some((data, mime)) => match st.store_bytes(data, "cover").await {
            Ok(c) => Some((serde_json::to_string(&c).unwrap_or_default(), mime.clone())),
            Err(e) => {
                st.delete(&chunks).await;
                return Err(storage_error(e));
            }
        },
        None => None,
    };
    let has_source_id = artist_source_id.as_deref().is_some_and(|i| !i.is_empty());
    let row = Exclusive {
        id: random_hex(8),
        title: title.clone(),
        artist: artist.clone(),
        artist_source: if has_source_id { artist_source } else { None },
        artist_source_id: artist_source_id.filter(|i| !i.is_empty()),
        year: clean_year(year.as_deref()),
        kind: if KINDS.iter().any(|(k, _)| *k == kind) { kind } else { "exclu".into() },
        duration_seconds: info.duration,
        mime: media_type(&suffix).unwrap_or("application/octet-stream").to_owned(),
        filename: format!("{artist} - {title}{suffix}"),
        size: size as i64,
        chunks: serde_json::to_string(&chunks).unwrap_or_default(),
        codec: info.quality.codec.clone(),
        lossless: info.quality.lossless,
        bitrate: info.quality.bitrate,
        sample_rate: info.quality.sample_rate,
        bit_depth: info.quality.bit_depth,
        cover_chunks: cover.as_ref().map(|c| c.0.clone()),
        cover_mime: cover.map(|c| c.1),
        persona: persona.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()),
        album: album.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()),
        album_kind: album_kind.filter(|k| matches!(k.as_str(), "album" | "ep" | "single")),
        track_number,
        release_order,
    };
    if let Err(e) = repo::exclusive_add(&s.db, &row).await {
        // Un titre n'existe qu'une fois par identité et par album : le fichier envoyé n'est pas gardé.
        st.delete(&chunks).await;
        return Err(if e.as_database_error().is_some_and(|d| d.is_unique_violation()) { ApiError::new(StatusCode::CONFLICT, "Ce titre existe déjà dans cette sortie.") } else { internal(e) });
    }
    let base = request_base_pub(&headers);
    Ok((StatusCode::CREATED, Json(track(&base, &row, &[]))).into_response())
}

/// Ajoute une autre version du titre (ex. le FLAC d'un exclu en MP3) : le corps est le fichier.
async fn add_version(State(s): State<AppState>, _: Admin, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<Params>, body: Body) -> Result<Response, ApiError> {
    let filename = text_param(&q, "filename", false, 0, 300)?.unwrap_or_default();
    let st = enabled_storage(&s)?;
    repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    let ctype = content_type(&headers);
    let suffix = audio_suffix(&filename, ctype.as_deref());
    if suffix.is_empty() {
        return Err(unsupported());
    }
    let (path, size) = spool(body, &suffix, MAX_AUDIO_BYTES).await.map_err(spool_error)?;
    if size == 0 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Fichier vide."));
    }
    let info = probe(path.to_path_buf()).await;
    let chunks = st.store_file(&path, &format!("exclu{suffix}")).await.map_err(storage_error)?;
    let version = ExclusiveVersion {
        id: random_hex(6),
        exclusive_id: id.clone(),
        codec: info.quality.codec,
        lossless: info.quality.lossless,
        bitrate: info.quality.bitrate,
        sample_rate: info.quality.sample_rate,
        bit_depth: info.quality.bit_depth,
        mime: media_type(&suffix).unwrap_or("application/octet-stream").to_owned(),
        filename: format!("version{suffix}"),
        size: size as i64,
        chunks: serde_json::to_string(&chunks).unwrap_or_default(),
    };
    if let Err(e) = repo::exclusive_version_add(&s.db, &version).await {
        st.delete(&chunks).await;
        return Err(internal(e));
    }
    let base = request_base_pub(&headers);
    Ok((StatusCode::CREATED, Json(one_track(&s, &base, &id).await?)).into_response())
}

/// Retire une version ajoutée (le fichier d'origine ne se supprime qu'avec l'exclu).
async fn delete_version(State(s): State<AppState>, _: Admin, headers: HeaderMap, Path((id, version_id)): Path<(String, String)>) -> Result<Json<super::exclusives::ExclusiveTrack>, ApiError> {
    repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    let extras = repo::exclusive_versions(&s.db, Some(&id)).await.map_err(internal)?.remove(&id).unwrap_or_default();
    let Some(target) = extras.iter().find(|e| e.id == version_id) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Version inconnue (le fichier d'origine ne se retire pas)."));
    };
    repo::exclusive_version_delete(&s.db, &id, &version_id).await.map_err(internal)?;
    storage(&s).delete(&chunks_of(&target.chunks)).await;
    clear_cache(&s, &format!("{id}_{version_id}")).await;
    Ok(Json(one_track(&s, &request_base_pub(&headers), &id).await?))
}

/// Remplace la pochette (le corps est l'image).
async fn set_cover(State(s): State<AppState>, _: Admin, headers: HeaderMap, Path(id): Path<String>, body: axum::body::Bytes) -> Result<Json<super::exclusives::ExclusiveTrack>, ApiError> {
    let st = enabled_storage(&s)?;
    let row = repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    let mime = content_type(&headers).unwrap_or_default().split(';').next().unwrap_or("").trim().to_owned();
    if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp") {
        return Err(ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Pochette : JPEG, PNG ou WebP."));
    }
    if body.is_empty() || body.len() > MAX_COVER_BYTES {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Pochette vide ou supérieure à 8 Mo."));
    }
    let chunks = st.store_bytes(&body, "cover").await.map_err(storage_error)?;
    let fields = vec![("cover_chunks", repo::Val::Text(Some(serde_json::to_string(&chunks).unwrap_or_default()))), ("cover_mime", repo::Val::Text(Some(mime)))];
    repo::exclusive_update(&s.db, &id, fields).await.map_err(internal)?;
    st.delete(&chunks_of(row.cover_chunks.as_deref().unwrap_or(""))).await;
    Ok(Json(one_track(&s, &request_base_pub(&headers), &id).await?))
}

/// Supprime l'exclu, ses versions, ses morceaux sur Discord et ses fichiers en cache.
async fn remove(State(s): State<AppState>, _: Admin, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    let row = repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    let extras = repo::exclusive_versions(&s.db, Some(&id)).await.map_err(internal)?.remove(&id).unwrap_or_default();
    repo::exclusive_delete(&s.db, &id).await.map_err(internal)?;
    let mut all = chunks_of(&row.chunks);
    all.extend(chunks_of(row.cover_chunks.as_deref().unwrap_or("")));
    for e in &extras {
        all.extend(chunks_of(&e.chunks));
    }
    storage(&s).delete(&all).await;
    clear_cache(&s, &id).await;
    Ok(StatusCode::NO_CONTENT)
}
