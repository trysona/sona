//! Moments sur la timeline d'un titre (`app/api/routers/extras.py`) : un emoji et un mot posés à une
//! seconde précise, visibles de soi et de ses amis.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{delete, get},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ApiJson, check_len, invalid, path_id};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    repo,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/moments/{source}/{source_id}", get(list).post(add)).route("/moments/{moment_id}", delete(remove))
}

#[derive(Serialize)]
struct MomentOut {
    id: i64,
    position: f64,
    emoji: String,
    text: Option<String>,
    name: String,
    avatar_url: Option<String>,
    is_me: bool,
}

type People = HashMap<i64, (String, Option<String>)>;

/// Toi et tes amis (ceux qui partagent leur écoute) : nom et avatar.
async fn circle(s: &AppState, me: i64) -> Result<(Vec<i64>, People), ApiError> {
    let mut order = Vec::new();
    let mut people = People::new();
    for a in repo::list_accounts(&s.db).await.map_err(ApiError::internal)? {
        if a.status == "approved" && (a.share_listening || a.user_id == me) {
            let name = a.display_name.filter(|n| !n.is_empty()).unwrap_or(a.lastfm_username);
            if people.insert(a.user_id, (name, a.avatar_url)).is_none() {
                order.push(a.user_id);
            }
        }
    }
    if !people.contains_key(&me) {
        people.insert(me, ("Toi".to_owned(), None));
        order.push(me);
    }
    Ok((order, people))
}

async fn list(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path((source, source_id)): Path<(String, String)>,
) -> Result<Json<Vec<MomentOut>>, ApiError> {
    let (ids, people) = circle(&s, c.user_id).await?;
    let rows = repo::moments_for(&s.db, &source, &source_id, &ids).await.map_err(ApiError::internal)?;
    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let (name, avatar_url) = people.get(&r.user_id).cloned().unwrap_or_default();
                MomentOut { id: r.id, position: r.position, emoji: r.emoji, text: r.text, name, avatar_url, is_me: r.user_id == c.user_id }
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct MomentIn {
    position: Value,
    emoji: String,
    text: Option<String>,
}

async fn add(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path((source, source_id)): Path<(String, String)>,
    ApiJson(b): ApiJson<MomentIn>,
) -> Result<Json<Value>, ApiError> {
    // La valeur saisie est rapportée telle quelle (`-1`, pas `-1.0`) ; les bornes s'écrivent en flottants.
    let Some(position) = b.position.as_f64() else {
        return Err(invalid(["body", "position"], "float_type", "Input should be a valid number".into(), b.position.clone(), Value::Null));
    };
    if position < 0.0 {
        return Err(invalid(["body", "position"], "greater_than_equal", "Input should be greater than or equal to 0".into(), b.position.clone(), json!({"ge": 0.0})));
    }
    if position > 7200.0 {
        return Err(invalid(["body", "position"], "less_than_equal", "Input should be less than or equal to 7200".into(), b.position.clone(), json!({"le": 7200.0})));
    }
    check_len("emoji", &b.emoji, 1, 8)?;
    if let Some(t) = &b.text {
        check_len("text", t, 0, 80)?;
    }
    let text = b.text.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let id = repo::moment_add(&s.db, c.user_id, &source, &source_id, position, &b.emoji, text).await.map_err(ApiError::internal)?;
    Ok(Json(json!({ "id": id })))
}

async fn remove(State(s): State<AppState>, Approved(c): Approved, Path(moment_id): Path<String>) -> Result<Json<Value>, ApiError> {
    let id = path_id(&moment_id, "moment_id")?;
    repo::moment_delete(&s.db, c.user_id, id).await.map_err(ApiError::internal)?;
    Ok(Json(json!({ "deleted": true })))
}
