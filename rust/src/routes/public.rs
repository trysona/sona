//! Page publique « J'écoute » : un lien secret, activé et révoqué par le compte lui-même.
//! `GET /p/{token}/now` reste à Python : il lit `presence` (phase 4).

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
