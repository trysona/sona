//! « Écouter sur la TV / PS5 » (`app/api/routers/tv.py`, voir `tv_cast.rs`).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiJson, check_items, check_len};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    models::{Track, TrackInfo},
    repo,
    tv_cast::{ACTIONS, CastError},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/tv", get(screens))
        .route("/tv/pair", post(pair))
        .route("/tv/{screen_id}", delete(unpair))
        .route("/tv/{screen_id}/play", post(play))
        .route("/tv/{screen_id}/queue", put(queue))
        .route("/tv/{screen_id}/state", get(state))
        .route("/tv/{screen_id}/control", post(control))
}

#[derive(Deserialize)]
struct PairIn {
    code: String,
}

#[derive(Deserialize)]
struct PlayIn {
    tracks: Vec<Track>,
    /// Seconde de départ : la musique passe à l'écran là où elle en était.
    position: Option<f64>,
}

#[derive(Deserialize)]
struct QueueIn {
    tracks: Vec<Track>,
}

#[derive(Deserialize)]
struct ControlIn {
    action: String,
    seconds: Option<f64>,
    volume: Option<i64>,
}

fn failed(status: StatusCode) -> impl Fn(CastError) -> ApiError {
    move |e| ApiError::new(status, e.message())
}

fn positive(field: &str, value: Option<f64>) -> Result<(), ApiError> {
    if value.is_some_and(|v| v < 0.0) {
        return Err(super::body_error(vec![json!("body"), json!(field)], "greater_than_equal", "Input should be greater than or equal to 0".into(), json!(value), json!({"ge": 0.0})));
    }
    Ok(())
}

async fn screens(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Value>>, ApiError> {
    let rows = repo::tv_screens(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    Ok(Json(rows.into_iter().map(|(screen_id, name, linked_at)| json!({"screen_id": screen_id, "name": name, "linked_at": linked_at})).collect()))
}

async fn pair(State(s): State<AppState>, Approved(c): Approved, ApiJson(b): ApiJson<PairIn>) -> Result<Json<Value>, ApiError> {
    check_len("code", &b.code, 4, 40)?;
    let (screen_id, name, token) = s.tv.pair(&b.code).await.map_err(failed(StatusCode::BAD_REQUEST))?;
    repo::tv_screen_add(&s.db, c.user_id, &screen_id, &name, &token).await.map_err(ApiError::internal)?;
    s.tv.forget(c.user_id, &screen_id); // nouveau jeton : la session d'avant ne vaut plus
    Ok(Json(json!({"screen_id": screen_id, "name": name})))
}

async fn unpair(State(s): State<AppState>, Approved(c): Approved, Path(screen_id): Path<String>) -> Result<Json<Value>, ApiError> {
    repo::tv_screen_remove(&s.db, c.user_id, &screen_id).await.map_err(ApiError::internal)?;
    s.tv.forget(c.user_id, &screen_id);
    Ok(Json(json!({"removed": true})))
}

async fn play(State(s): State<AppState>, Approved(c): Approved, Path(screen_id): Path<String>, ApiJson(b): ApiJson<PlayIn>) -> Result<Json<Value>, ApiError> {
    check_items("tracks", b.tracks.len(), 1, 200)?;
    positive("position", b.position)?;
    let tracks: Vec<TrackInfo> = b.tracks.into_iter().map(Into::into).collect();
    let video_id = s.tv.play(&s, c.user_id, &screen_id, tracks, b.position.unwrap_or(0.0)).await.map_err(failed(StatusCode::BAD_GATEWAY))?;
    Ok(Json(json!({"video_id": video_id})))
}

/// La suite de la file, telle qu'elle est maintenant dans Sona (sans le titre en cours).
async fn queue(State(s): State<AppState>, Approved(c): Approved, Path(screen_id): Path<String>, ApiJson(b): ApiJson<QueueIn>) -> Result<Json<Value>, ApiError> {
    check_items("tracks", b.tracks.len(), 0, 200)?;
    s.tv.queue(&s, c.user_id, &screen_id, b.tracks.into_iter().map(Into::into).collect()).await.map_err(failed(StatusCode::BAD_GATEWAY))?;
    Ok(Json(json!({"ok": true})))
}

async fn state(State(s): State<AppState>, Approved(c): Approved, Path(screen_id): Path<String>) -> Result<Json<Value>, ApiError> {
    s.tv.state(&s, c.user_id, &screen_id).await.map(Json).map_err(failed(StatusCode::BAD_GATEWAY))
}

async fn control(State(s): State<AppState>, Approved(c): Approved, Path(screen_id): Path<String>, ApiJson(b): ApiJson<ControlIn>) -> Result<Json<Value>, ApiError> {
    positive("seconds", b.seconds)?;
    if let Some(v) = b.volume.filter(|v| !(0..=100).contains(v)) {
        let (kind, how, bound, key) = if v < 0 { ("greater_than_equal", "greater", 0, "ge") } else { ("less_than_equal", "less", 100, "le") };
        return Err(super::body_error(vec![json!("body"), json!("volume")], kind, format!("Input should be {how} than or equal to {bound}"), json!(v), json!({ key: bound })));
    }
    if b.action == "stop" {
        s.tv.stop(&s, c.user_id, &screen_id).await.map_err(failed(StatusCode::BAD_GATEWAY))?;
        return Ok(Json(json!({"ok": true})));
    }
    let (command, parameters): (&str, Vec<(&str, String)>) = match (b.action.as_str(), b.seconds, b.volume) {
        ("seek", Some(seconds), _) => ("seekTo", vec![("newTime", (seconds as i64).to_string())]),
        ("volume", _, Some(volume)) => ("setVolume", vec![("volume", volume.to_string())]),
        (action, ..) => match ACTIONS.iter().find(|(a, _)| *a == action) {
            Some((_, command)) => (command, Vec::new()),
            None => return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Action inconnue : {action}"))),
        },
    };
    s.tv.send(&s, c.user_id, &screen_id, command, &parameters).await.map_err(failed(StatusCode::BAD_GATEWAY))?;
    Ok(Json(json!({"ok": true})))
}
