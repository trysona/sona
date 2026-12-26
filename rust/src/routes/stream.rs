//! Le groupe lecture (`app/api/routers/stream.py`) : `/stream`, `/prepare`, `/analysis`, `/wrong-version`
//! et le diagnostic admin. Ils partagent l'état de `playback.rs`, d'où leur bascule d'un bloc.
//!
//! Restent chez Python : Spotify avec identifiants d'API, sources inconnues, `HEAD`, `Range` multiple, mal formé
//! ou insatisfaisable. Chaque titre a ainsi un seul propriétaire de son état en mémoire.

use std::{collections::HashMap, io::SeekFrom, path::Path as FsPath, time::SystemTime};

use axum::{
    Router,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use super::{invalid, parse_bool, url_encode};
use crate::{
    app::AppState,
    auth::{ApiError, Approved, Owner},
    proxy,
    playback::{self, Fail},
    repo::{self, FORMAT_CHOICES, QUALITY_CHOICES},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/stream/ahead", post(ahead))
        .route("/stream/{source}/{source_id}", get(stream))
        .route("/analysis/{source}/{source_id}", get(analysis))
        .route("/stream/{source}/{source_id}/prepare", post(prepare))
        .route("/stream/{source}/{source_id}/wrong-version", post(wrong_version))
        .route("/admin/diagnose/{source}/{source_id}", post(diagnose))
        .route("/admin/diagnose/{source}/{source_id}/unreject", post(unreject))
        .route("/health", get(health))
}

/// Ce groupe est à Rust pour cette source ; sinon Python, seul propriétaire de son état.
fn handled(s: &AppState, source: &str) -> bool {
    (matches!(source, "youtube" | "soundcloud") || crate::routes::catalog_src(s, source).is_some())
}

type Params = HashMap<String, String>;

/// Qualité et format : 400 comme `_check_params`.
fn check_params(q: &Params) -> Result<(&str, &str), ApiError> {
    let quality = q.get("quality").map_or("best", String::as_str);
    let format = q.get("format").map_or("auto", String::as_str);
    if !QUALITY_CHOICES.contains(&quality) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Qualité inconnue : {quality}")));
    }
    if !FORMAT_CHOICES.contains(&format) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Format inconnu : {format}")));
    }
    Ok((quality, format))
}

async fn python(s: AppState, req: Request) -> Response {
    proxy::fallback(State(s), req).await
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

/// Relaie le flux direct de YouTube à l'app, `Range` compris. `identity` : les octets relayés doivent
/// correspondre exactement aux en-têtes Content-Length/Content-Range transmis.
async fn relay(s: &AppState, range: Option<HeaderValue>, live: &playback::LiveSource) -> Result<Response, String> {
    let mut builder = s.playback.relay.get(&live.url);
    for (k, v) in &live.headers {
        builder = builder.header(k, v);
    }
    builder = builder.header(header::ACCEPT_ENCODING, "identity");
    if let Some(range) = range {
        builder = builder.header(header::RANGE, range);
    }
    let upstream = builder.send().await.map_err(|e| e.without_url().to_string())?;
    let status = upstream.status();
    if !matches!(status.as_u16(), 200 | 206) {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    let mut out = Response::new(Body::empty());
    *out.status_mut() = status;
    let h = out.headers_mut();
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    for name in [header::CONTENT_LENGTH, header::CONTENT_RANGE] {
        if let Some(v) = upstream.headers().get(&name) {
            h.insert(name, v.clone());
        }
    }
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/mp4"));
    *out.body_mut() = Body::from_stream(upstream.bytes_stream());
    Ok(out)
}

async fn stream(State(s): State<AppState>, Approved(c): Approved, Path((source, source_id)): Path<(String, String)>, Query(q): Query<Params>, req: Request) -> Result<Response, ApiError> {
    let (quality, format) = check_params(&q)?;
    let mut live = true;
    if let Some(raw) = q.get("live") {
        match parse_bool(raw) {
            Some(v) => live = v,
            None => return Err(invalid(["query", "live"], "bool_parsing", "Input should be a valid boolean, unable to interpret input".into(), raw.clone().into(), serde_json::Value::Null)),
        }
    }
    // `live=false` : le titre suivant, chargé d'avance, pas celui qu'on écoute.
    if live {
        s.playback.opened(c.user_id, &playback::key(&source, &source_id, format, quality));
    }
    if source == "exclusive" && req.method() == axum::http::Method::GET {
        let (file, ctype) = super::exclusives_write::exclusive_file(&s, &source_id, quality, q.get("version").map(String::as_str)).await?;
        return serve_file(s, req, file.to_string_lossy().into_owned(), ctype, false, Vec::new()).await;
    }
    if req.method() == axum::http::Method::GET {
        if let Some((path, ctype, row)) = local_file(&s, c.is_admin, &source, &source_id, quality).await {
            let extra = vec![("X-Audio-Quality", crate::local_library::row_quality_label(&row)), ("X-Audio-Lossless", row.lossless.to_string())];
            return serve_file(s, req, path.to_string_lossy().into_owned(), ctype.to_owned(), false, extra).await;
        }
        if source == "local" {
            return Err(ApiError::new(StatusCode::NOT_FOUND, "Fichier introuvable dans ta musique locale."));
        }
    }
    if !handled(&s, &source) {
        return Ok(python(s, req).await);
    }
    if let Some((file, ctype)) = playback::cached_file(&s, &source, &source_id, format, quality).await? {
        return serve_file(s, req, file, ctype, true, Vec::new()).await;
    }
    // Pas encore en cache : sans yt-dlp, ou pour un autre verbe que GET, Python.
    if s.playback.ytdlp.is_none() || req.method() != axum::http::Method::GET {
        return Ok(python(s, req).await);
    }
    if let Some((file, ctype)) = playback::from_vault(&s, &source, &source_id, quality, format, (c.user_id, c.is_admin)).await {
        return serve_file(s, req, file, ctype, false, Vec::new()).await;
    }
    // Lecture directe si possible (démarrage en quelques secondes), fichier vérifié préparé en parallèle.
    let k = playback::key(&source, &source_id, format, quality);
    // Deux tours : une adresse gardée depuis des heures a pu mourir entre-temps, on en redemande une avant de se rabattre sur le
    // téléchargement complet, bien plus long.
    for _ in 0..if live && format != "mp3" { 2 } else { 0 } {
        if let Some(direct) = playback::live_source(&s, &source, &source_id, &k, true).await {
            playback::warm(&s, &source, &source_id, quality, format, (c.user_id, c.is_admin));
            match relay(&s, req.headers().get(header::RANGE).cloned(), &direct).await {
                Ok(resp) => {
                    s.playback.health.record(true, None);
                    return Ok(resp);
                }
                Err(e) => {
                    tracing::info!("Relais direct de {source}:{source_id} interrompu ({e})");
                    if let Some(y) = &s.playback.ytdlp {
                        y.demote_live(direct.client);
                    }
                    s.playback.live_drop(&k);
                }
            }
        } else {
            break;
        }
    }
    let (file, ctype) = playback::ensure_file(&s, &source, &source_id, quality, format, (c.user_id, c.is_admin)).await?;
    serve_file(s, req, file, ctype, false, Vec::new()).await
}

/// Fichier de ta musique locale à servir tel quel (sans réencodage), ou `None`. Un titre `local` vient forcément de là ; avec la qualité
/// « Lossless », un titre d'une autre source est remplacé par ton fichier s'il existe (ISRC, sinon artiste + titre).
async fn local_file(s: &AppState, is_admin: bool, source: &str, source_id: &str, quality: &str) -> Option<(std::path::PathBuf, &'static str, repo::LocalRow)> {
    // La musique locale est celle du propriétaire.
    let root = s.settings.local_music_dir.clone().filter(|_| is_admin)?;
    let row = if source == "local" {
        repo::local_get(&s.db, source_id).await.ok()?
    } else if quality == "lossless" {
        let track = playback::track_for(s, source, source_id).await.ok()?;
        repo::local_find(&s.db, &crate::local_library::normalize(&track.artist, &track.title), track.isrc.as_deref()).await.ok()?
    } else {
        None
    }?;
    let (r, p) = (root, row.clone());
    let path = tokio::task::spawn_blocking(move || crate::local_library::resolve_path(&r, &p)).await.ok()??;
    Some((path, crate::local_library::row_media_type(&row), row))
}

/// Fichier du cache, avec `Range` simple, `ETag`, `Last-Modified` (comme `FileResponse` de Starlette).
pub(super) async fn serve_file(s: AppState, req: Request, file_path: String, content_type: String, touch_it: bool, extra: Vec<(&'static str, String)>) -> Result<Response, ApiError> {
    if touch_it {
        touch(file_path.clone());
    }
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
            None => return Ok(python(s, req).await),
        },
    };
    if req.method() != axum::http::Method::GET {
        return Ok(python(s, req).await);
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
    for (name, value) in &extra {
        if let (Ok(n), Ok(v)) = (header::HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) {
            h.insert(n, v);
        }
    }
    if status == StatusCode::PARTIAL_CONTENT {
        set(h, header::CONTENT_RANGE, &format!("bytes {start}-{}/{size}", end - 1));
    }
    Ok(resp.into_response())
}

#[derive(serde::Deserialize)]
struct AheadIn {
    tracks: Vec<AheadTrack>,
}

#[derive(serde::Deserialize)]
struct AheadTrack {
    source: String,
    source_id: String,
}

/// Les apps annoncent les titres que la personne va sans doute lancer (suite de la file, haut de la page ouverte) : leur adresse
/// est cherchée d'avance, sans rien télécharger, et la lecture démarre aussitôt. Répond tout de suite ; au mieux, jamais d'erreur.
async fn ahead(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<Params>, axum::Json(body): axum::Json<AheadIn>) -> Result<StatusCode, ApiError> {
    let (quality, format) = check_params(&q)?;
    let mut keys: Vec<playback::Key> = Vec::new();
    for t in body.tracks.iter().take(5) {
        let known = t.source == "exclusive" || (handled(&s, &t.source) && s.playback.ytdlp.is_some());
        let k = playback::key(&t.source, &t.source_id, format, quality);
        if known && !keys.contains(&k) && crate::limits::ahead(c.user_id, c.is_admin) {
            keys.push(k);
        }
    }
    playback::prepare_ahead(&s, keys, (c.user_id, c.is_admin));
    Ok(StatusCode::ACCEPTED)
}

/// Télécharge et vérifie le morceau sans l'envoyer : l'app l'appelle avant la lecture (iOS abandonne sur une
/// réponse trop lente) et pour le morceau suivant (enchaînement instantané).
async fn prepare(State(s): State<AppState>, Approved(c): Approved, Path((source, source_id)): Path<(String, String)>, Query(q): Query<Params>, req: Request) -> Result<Response, ApiError> {
    let (quality, format) = check_params(&q)?;
    if source == "exclusive" {
        super::exclusives_write::exclusive_file(&s, &source_id, quality, q.get("version").map(String::as_str)).await?;
        return Ok(axum::Json(serde_json::json!({"ready": true})).into_response());
    }
    if local_file(&s, c.is_admin, &source, &source_id, quality).await.is_some() {
        return Ok(axum::Json(serde_json::json!({"ready": true, "local": true})).into_response());
    }
    if source == "local" {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Fichier introuvable dans ta musique locale."));
    }
    if !handled(&s, &source) || s.playback.ytdlp.is_none() {
        return Ok(python(s, req).await);
    }
    playback::ensure_file(&s, &source, &source_id, quality, format, (c.user_id, c.is_admin)).await?;
    Ok(axum::Json(serde_json::json!({"ready": true})).into_response())
}

/// Analyse pour l'AutoMix, calculée à la mise en cache ; 404 tant que le titre n'a pas été préparé. Une analyse d'avant le tempo et
/// la tonalité est servie telle quelle, et refaite en arrière-plan.
async fn analysis(State(s): State<AppState>, _: Approved, Path((source, source_id)): Path<(String, String)>) -> Result<axum::Json<serde_json::Value>, ApiError> {
    let found = repo::analysis_get(&s.db, &source, &source_id).await.map_err(ApiError::internal)?;
    if found.as_ref().is_none_or(|a| a.version.unwrap_or(1) < crate::audio_analysis::VERSION) {
        if let Some((path, _)) = repo::stream_cache_get(&s.db, &source, &source_id, "auto", "best").await.map_err(ApiError::internal)? {
            if tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file()) {
                playback::spawn_analysis(&s, &source, &source_id, path.into());
            }
        }
    }
    let Some(a) = found else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Analyse pas encore prête.")) };
    Ok(axum::Json(serde_json::json!({
        "loudness": a.loudness, "start": a.start, "mix_out": a.mix_out, "end": a.end_time, "duration": a.duration,
        "bpm": a.bpm, "beat_offset": a.beat_offset, "downbeat": a.downbeat, "key": a.key_camelot, "key_name": a.key_name,
        "key_confidence": a.key_confidence, "tempo_confidence": a.tempo_confidence,
    })))
}

/// « Mauvaise version ? » : la source servie est écartée pour de bon, son fichier supprimé.
async fn wrong_version(State(s): State<AppState>, _: Owner, Path((source, source_id)): Path<(String, String)>, req: Request) -> Result<Response, ApiError> {
    if !handled(&s, &source) {
        return Ok(python(s, req).await);
    }
    let rejected = playback::wrong_version(&s, &source, &source_id).await?;
    Ok(axum::Json(serde_json::json!({"rejected": rejected})).into_response())
}

/// « Diagnostic de lecture » : relance la préparation (sans attendre la fin du délai après un échec) et rend le compte rendu.
async fn diagnose(State(s): State<AppState>, _: Owner, Path((source, source_id)): Path<(String, String)>, req: Request) -> Result<Response, ApiError> {
    if !handled(&s, &source) || s.playback.ytdlp.is_none() {
        return Ok(python(s, req).await);
    }
    s.playback.forget_track_failures(&source, &source_id);
    let _: Result<_, Fail> = playback::ensure_file(&s, &source, &source_id, "best", "auto", (0, true)).await; // le compte rendu dit pourquoi
    let Some(mut report) = s.playback.last_report(&source, &source_id) else {
        return Ok(axum::Json(serde_json::json!({"ready": true, "message": "Ce titre est déjà prêt sur le serveur : il se lance depuis le cache."})).into_response());
    };
    let ready = report["result"] == "ok";
    let mut out = serde_json::json!({ "ready": ready });
    out.as_object_mut().expect("objet").append(report.as_object_mut().expect("objet"));
    Ok(axum::Json(out).into_response())
}

/// Réautorise les sources écartées par « Mauvaise version ? » : elles repassent la vérification par empreinte.
async fn unreject(State(s): State<AppState>, _: Owner, Path((source, source_id)): Path<(String, String)>, req: Request) -> Result<Response, ApiError> {
    if !handled(&s, &source) {
        return Ok(python(s, req).await);
    }
    let count = repo::unreject_sources(&s.db, &source, &source_id).await.map_err(ApiError::internal)?;
    s.playback.forget_track_failures(&source, &source_id);
    s.playback.forget_live_source(&source, &source_id);
    tracing::info!("{count} source(s) réautorisée(s) pour {source}:{source_id}");
    Ok(axum::Json(serde_json::json!({"unrejected": count})).into_response())
}

/// État du serveur et de la lecture (surveillance GitHub) : `streaming_verified` = au moins un titre lancé récemment.
async fn health(State(s): State<AppState>) -> axum::Json<serde_json::Value> {
    let status = s.playback.health.status();
    axum::Json(serde_json::json!({"status": "ok", "version": s.playback.version, "streaming": status.state, "streaming_cause": status.cause, "streaming_verified": status.recent_ok > 0}))
}
