//! Préférences du compte partagées entre ses appareils (`app/api/routers/prefs.py`).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::ApiJson;
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
};

const KEYS: [&str; 1] = ["pins"];
const MAX_BYTES: usize = 64 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new().route("/prefs", get(read)).route("/prefs/{key}", put(write))
}

async fn read(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as("SELECT key, value, updated_at FROM account_prefs WHERE user_id = ?")
        .bind(c.user_id)
        .fetch_all(&s.db)
        .await
        .map_err(ApiError::internal)?;
    let mut prefs = Map::new();
    for (key, value, at) in rows {
        prefs.insert(key, json!({"value": serde_json::from_str::<Value>(&value).unwrap_or(Value::Null), "updated_at": at}));
    }
    Ok(Json(json!({"prefs": prefs})))
}

#[derive(Deserialize)]
struct PrefIn {
    value: Value,
}

async fn write(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path(key): Path<String>,
    ApiJson(body): ApiJson<PrefIn>,
) -> Result<Json<Value>, ApiError> {
    if !KEYS.contains(&key.as_str()) {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Préférence inconnue."));
    }
    let text = body.value.to_string();
    if text.len() > MAX_BYTES {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Valeur trop grande."));
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    // L'horodatage ne recule jamais : deux écritures dans la même milliseconde restent ordonnées.
    let at: i64 = sqlx::query_scalar(
        "INSERT INTO account_prefs (user_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(user_id, key) DO UPDATE SET value = excluded.value,
             updated_at = MAX(excluded.updated_at, account_prefs.updated_at + 1)
         RETURNING updated_at",
    )
    .bind(c.user_id)
    .bind(&key)
    .bind(&text)
    .bind(now)
    .fetch_one(&s.db)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({"value": body.value, "updated_at": at})))
}
