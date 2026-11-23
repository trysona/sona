//! Page publique « J'écoute » : un lien secret, activé et révoqué par le compte lui-même.
//! `GET /p/{token}/now` lit la présence en mémoire (`presence.rs`).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::Rng;
use serde::Serialize;

use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    repo,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me/public-link", get(read).post(create).delete(delete))
        .route("/p/{token}", get(page))
        .route("/p/{token}/now", get(now))
}

#[derive(Serialize)]
struct TokenOut {
    token: Option<String>,
}

async fn read(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<TokenOut>, ApiError> {
    Ok(Json(TokenOut { token: repo::public_link(&s.db, c.user_id).await.map_err(ApiError::internal)? }))
}

/// Crée le lien (ou en change : l'ancien ne marche plus).
async fn create(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<TokenOut>, ApiError> {
    let mut bytes = [0u8; 12];
    rand::rng().fill_bytes(&mut bytes);
    let token = URL_SAFE_NO_PAD.encode(bytes);
    repo::public_link_set(&s.db, c.user_id, &token).await.map_err(ApiError::internal)?;
    Ok(Json(TokenOut { token: Some(token) }))
}

async fn delete(State(s): State<AppState>, Approved(c): Approved) -> Result<StatusCode, ApiError> {
    repo::public_link_delete(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn page(State(s): State<AppState>, Path(token): Path<String>) -> Result<Response, ApiError> {
    let known = if (8..=64).contains(&token.chars().count()) {
        repo::public_link_user(&s.db, &token).await.map_err(ApiError::internal)?
    } else {
        None
    };
    if known.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Ce lien n'existe pas (ou plus)."));
    }
    let html = tokio::fs::read(s.settings.root.join("web/now.html")).await.map_err(ApiError::internal)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (header::HeaderName::from_static("x-robots-tag"), "noindex"),
        ],
        html,
    )
        .into_response())
}

/// Ce que montre la page : le titre en cours (et où il en est), sinon la dernière écoute.
async fn now(State(s): State<AppState>, Path(token): Path<String>) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = if (8..=64).contains(&token.chars().count()) { repo::public_link_user(&s.db, &token).await.map_err(ApiError::internal)? } else { None };
    let Some(user_id) = user_id else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Ce lien n'existe pas (ou plus).")) };
    let account = repo::account_by_user_id(&s.db, user_id).await.map_err(ApiError::internal)?;
    let sharing = account.as_ref().is_none_or(|a| a.share_listening);
    let name = account.as_ref().map_or_else(|| "Sona".to_owned(), |a| a.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| a.lastfm_username.clone()));
    let playing = if sharing { s.presence.get(user_id) } else { None }.map(|e| {
        let position = (chrono::Utc::now() - e.started_at).num_milliseconds() as f64 / 1000.0;
        serde_json::json!({
            "title": e.track.title, "artist": e.track.artist, "album": e.track.album, "cover_url": e.track.cover_url,
            "duration": e.track.duration_seconds, "position": (position * 10.0).round_ties_even() / 10.0,
        })
    });
    let mut last = None;
    if playing.is_none() && sharing {
        if let Some(p) = repo::plays_recent(&s.db, user_id, 1).await.map_err(ApiError::internal)?.into_iter().next() {
            last = Some(serde_json::json!({"title": p.title, "artist": p.artist, "album": p.album, "cover_url": p.cover_url, "played_at": p.played_at}));
        }
    }
    Ok(Json(serde_json::json!({"name": name, "avatar_url": account.and_then(|a| a.avatar_url), "playing": playing, "last": last})))
}
