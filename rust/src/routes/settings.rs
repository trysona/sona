use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde::Deserialize;

use super::ApiJson;
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    repo::{self, FORMAT_CHOICES, QUALITY_CHOICES, UserSettings},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/settings", get(read).put(update))
}

async fn read(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<UserSettings>, ApiError> {
    Ok(Json(repo::get_settings(&s.db, c.user_id).await.map_err(ApiError::internal)?))
}

#[derive(Deserialize)]
struct Update {
    quality: Option<String>,
    format: Option<String>,
    autoplay: Option<bool>,
    sosie_enabled: Option<bool>,
    sosie_show_location: Option<bool>,
}

async fn update(
    State(s): State<AppState>,
    Approved(c): Approved,
    ApiJson(body): ApiJson<Update>,
) -> Result<Json<UserSettings>, ApiError> {
    let db = &s.db;
    // Même ordre que Python : chaque réglage valide est enregistré avant de
    // contrôler le suivant.
    if let Some(q) = &body.quality {
        if !QUALITY_CHOICES.contains(&q.as_str()) {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Qualité inconnue : {q}")));
        }
        repo::set_setting(db, c.user_id, "quality", q.as_str()).await.map_err(ApiError::internal)?;
    }
    if let Some(f) = &body.format {
        if !FORMAT_CHOICES.contains(&f.as_str()) {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Format inconnu : {f}")));
        }
        repo::set_setting(db, c.user_id, "format", f.as_str()).await.map_err(ApiError::internal)?;
    }
    if let Some(a) = body.autoplay {
        repo::set_setting(db, c.user_id, "autoplay", a).await.map_err(ApiError::internal)?;
    }
    if let Some(on) = body.sosie_enabled {
        repo::set_setting(db, c.user_id, "sosie_enabled", on).await.map_err(ApiError::internal)?;
        if !on {
            // Retrait : mon résultat et ceux où j'apparais.
            sqlx::query("DELETE FROM sosie_matches WHERE user_id = ? OR match_user_id = ?").bind(c.user_id).bind(c.user_id).execute(db).await.map_err(ApiError::internal)?;
        }
    }
    if let Some(on) = body.sosie_show_location {
        repo::set_setting(db, c.user_id, "sosie_show_location", on).await.map_err(ApiError::internal)?;
    }
    read(State(s), Approved(c)).await
}
