//! Sona Connect : reprendre la lecture d'un appareil à l'autre, piloter un appareil depuis un autre
//! (`app/api/routers/connect.py`, `services/connect.py`).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Map, Number, Value, json};

use super::{
    ApiJson, body_error,
    device_login::{login_requests, network_of},
};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    connect::{CommandError, PlaybackState},
    models::Track,
    repo,
};

const MAX_SAVED: usize = 20;
const MAX_QUEUE: usize = 150;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/connect/sync", post(sync))
        .route("/connect/command", post(send_command))
        .route("/connect/saved", get(saved).post(save))
        .route("/connect/saved/{device_id}", delete(forget).patch(rename))
        .route("/connect/devices/{device_id}/queue", get(device_queue))
}

#[derive(Deserialize)]
struct PlaybackIn {
    queue: Vec<Track>,
    #[serde(default)]
    index: i64,
    #[serde(default = "zero")]
    position: Number,
    #[serde(default)]
    paused: bool,
    volume: Option<Number>,
    name: Option<String>,
    shuffle: Option<bool>,
    repeat: Option<String>,
    liked: Option<bool>,
    clip: Option<i64>,
    #[serde(default)]
    buffering: bool,
}

#[derive(Deserialize)]
struct SyncIn {
    device_id: String,
    name: String,
    #[serde(default = "web")]
    kind: String,
    state: Option<PlaybackIn>,
    #[serde(default)]
    claim: bool,
    #[serde(default = "zero")]
    wait: Number,
    #[serde(default)]
    bye: bool,
}

fn zero() -> Number {
    Number::from(0)
}

fn web() -> String {
    "web".into()
}

#[derive(Deserialize)]
struct SaveIn {
    device_id: String,
}

#[derive(Deserialize)]
struct RenameIn {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct CommandIn {
    device_id: String,
    target: String,
    action: String,
    position: Option<Number>,
    volume: Option<Number>,
    index: Option<i64>,
    queue: Option<Vec<Track>>,
    name: Option<String>,
    /// `clip` : lancer (true) ou quitter (false) le clip du titre en cours.
    on: Option<bool>,
}

type Loc = Vec<Value>;

fn at(loc: &[&str]) -> Loc {
    std::iter::once("body").chain(loc.iter().copied()).map(|s| json!(s)).collect()
}

fn text_len(loc: Loc, value: &str, min: usize, max: usize) -> Result<(), ApiError> {
    let n = value.chars().count();
    if n < min {
        let s = if min > 1 { "s" } else { "" };
        return Err(body_error(loc, "string_too_short", format!("String should have at least {min} character{s}"), json!(value), json!({ "min_length": min })));
    }
    if n > max {
        return Err(body_error(loc, "string_too_long", format!("String should have at most {max} characters"), json!(value), json!({ "max_length": max })));
    }
    Ok(())
}

fn pattern(loc: Loc, value: &str, allowed: &[&str]) -> Result<(), ApiError> {
    if allowed.contains(&value) {
        return Ok(());
    }
    let p = format!("^({})$", allowed.join("|"));
    Err(body_error(loc, "string_pattern_mismatch", format!("String should match pattern '{p}'"), json!(value), json!({ "pattern": p })))
}

/// Borne d'un nombre flottant (`ge`/`le`) : mêmes messages que pydantic, `ctx` en flottant.
fn float_range(loc: Loc, n: &Number, ge: f64, le: Option<f64>) -> Result<(), ApiError> {
    let x = n.as_f64().unwrap_or(0.0);
    if x < ge {
        return Err(body_error(loc, "greater_than_equal", format!("Input should be greater than or equal to {}", ge as i64), json!(n), json!({ "ge": ge })));
    }
    if let Some(le) = le.filter(|le| x > *le) {
        return Err(body_error(loc, "less_than_equal", format!("Input should be less than or equal to {}", le as i64), json!(n), json!({ "le": le })));
    }
    Ok(())
}

fn int_range(loc: Loc, n: i64, ge: i64, le: Option<i64>) -> Result<(), ApiError> {
    if n < ge {
        return Err(body_error(loc, "greater_than_equal", format!("Input should be greater than or equal to {ge}"), json!(n), json!({ "ge": ge })));
    }
    if let Some(le) = le.filter(|le| n > *le) {
        return Err(body_error(loc, "less_than_equal", format!("Input should be less than or equal to {le}"), json!(n), json!({ "le": le })));
    }
    Ok(())
}

fn list_len(loc: Loc, n: usize, min: usize, max: usize) -> Result<(), ApiError> {
    if n < min {
        let s = if min > 1 { "s" } else { "" };
        return Err(body_error(loc, "too_short", format!("List should have at least {min} item{s} after validation, not {n}"), json!([]), json!({ "field_type": "List", "min_length": min, "actual_length": n })));
    }
    if n > max {
        return Err(body_error(loc, "too_long", format!("List should have at most {max} items after validation, not {n}"), json!([]), json!({ "field_type": "List", "max_length": max, "actual_length": n })));
    }
    Ok(())
}

/// Titre de `Track` tel que `model_dump()` le rend (tous les champs, dans l'ordre de pydantic).
fn dump(t: &Track) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

async fn sync(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, ApiJson(p): ApiJson<SyncIn>) -> Result<Json<Value>, ApiError> {
    text_len(at(&["device_id"]), &p.device_id, 6, 64)?;
    text_len(at(&["name"]), &p.name, 1, 60)?;
    pattern(at(&["kind"]), &p.kind, &["iphone", "web", "desktop", "quest", "tv"])?;
    float_range(at(&["wait"]), &p.wait, 0.0, Some(30.0))?;
    let mut state = None;
    if let Some(st) = &p.state {
        list_len(at(&["state", "queue"]), st.queue.len(), 1, 500)?;
        int_range(at(&["state", "index"]), st.index, 0, None)?;
        float_range(at(&["state", "position"]), &st.position, 0.0, None)?;
        if let Some(v) = &st.volume {
            float_range(at(&["state", "volume"]), v, 0.0, Some(1.0))?;
        }
        if let Some(n) = &st.name {
            text_len(at(&["state", "name"]), n, 0, 200)?;
        }
        if let Some(r) = &st.repeat {
            pattern(at(&["state", "repeat"]), r, &["off", "all", "one"])?;
        }
        state = Some(PlaybackState {
            queue: st.queue.iter().map(dump).collect(),
            index: st.index,
            position: st.position.as_f64().unwrap_or(0.0),
            paused: st.paused,
            buffering: st.buffering,
            volume: st.volume.as_ref().map(|n| json!(n)),
            name: st.name.clone(),
            shuffle: st.shuffle.map(Value::Bool),
            repeat: st.repeat.clone().map(Value::String),
            liked: st.liked.map(Value::Bool),
            clip: st.clip.filter(|h| (1..=4320).contains(h)),
        });
    }
    if p.bye {
        s.connect.bye(c.user_id, &p.device_id);
        return Ok(Json(json!({})));
    }
    // Sona pour Windows, le casque Quest et la TV s'inscrivent tout seuls dans « Appareils » (sauf s'ils y ont été oubliés), une écriture chacun.
    let autosave = (c.user_id, p.device_id.clone(), p.name.clone());
    if matches!(p.kind.as_str(), "desktop" | "quest" | "tv") && !s.connect.autosaved.lock().unwrap().contains(&autosave) {
        repo::connect_autosave(&s.db, c.user_id, &p.device_id, &p.name, &p.kind).await.map_err(ApiError::internal)?;
        s.connect.autosaved.lock().unwrap().insert(autosave);
    }
    // Un appareil du compte est sur ce réseau : une demande de connexion venue de là lui sera proposée.
    if c.account.is_some() {
        s.devices.seen(&network_of(&s, &headers), c.user_id);
    }
    let mut result = s.connect.sync_wait(c.user_id, &p.device_id, &p.name, &p.kind, state, p.claim, p.wait.as_f64().unwrap_or(0.0)).await;
    result["login_requests"] = Value::Array(login_requests(&s, &c, &headers));
    Ok(Json(result))
}

async fn send_command(State(s): State<AppState>, Approved(c): Approved, ApiJson(p): ApiJson<CommandIn>) -> Result<StatusCode, ApiError> {
    text_len(at(&["device_id"]), &p.device_id, 6, 64)?;
    text_len(at(&["target"]), &p.target, 6, 64)?;
    if let Some(n) = &p.position {
        float_range(at(&["position"]), n, 0.0, None)?;
    }
    if let Some(n) = &p.volume {
        float_range(at(&["volume"]), n, 0.0, Some(1.0))?;
    }
    if let Some(i) = p.index {
        int_range(at(&["index"]), i, 0, Some(500))?;
    }
    if let Some(q) = &p.queue {
        list_len(at(&["queue"]), q.len(), 1, MAX_QUEUE)?;
    }
    if let Some(n) = &p.name {
        text_len(at(&["name"]), n, 0, 200)?;
    }
    let mut extra = Map::new();
    if let Some(v) = &p.position {
        extra.insert("position".into(), json!(v));
    }
    if let Some(v) = &p.volume {
        extra.insert("volume".into(), json!(v));
    }
    if let Some(v) = p.index {
        extra.insert("index".into(), json!(v));
    }
    if let Some(v) = &p.name {
        extra.insert("name".into(), json!(v));
    }
    if let Some(v) = p.on {
        extra.insert("on".into(), json!(v));
    }
    if p.action == "play_tracks" {
        let Some(queue) = p.queue.as_ref().filter(|q| !q.is_empty()) else {
            return Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "Aucun titre à lancer."));
        };
        extra.insert("queue".into(), Value::Array(queue.iter().map(dump).collect()));
        extra.insert("index".into(), json!(p.index.unwrap_or(0).min(queue.len() as i64 - 1)));
    }
    match s.connect.command(c.user_id, &p.device_id, &p.target, &p.action, extra) {
        Err(CommandError::Unknown) => Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "Commande inconnue.")),
        Err(CommandError::NothingToPlay) => Err(ApiError::new(StatusCode::CONFLICT, "Lance d'abord un titre : il n'y a rien à envoyer.")),
        Ok(false) => Err(ApiError::new(StatusCode::NOT_FOUND, "Cet appareil n'est plus connecté.")),
        Ok(true) => Ok(StatusCode::NO_CONTENT),
    }
}

/// Un appareil enregistré, avec sa lecture s'il est allumé.
fn saved_item(s: &AppState, user_id: i64, row: &repo::SavedDevice) -> Value {
    let live = s.connect.device_info(user_id, &row.device_id);
    let get = |k: &str| live.as_ref().and_then(|l| l.get(k)).cloned().unwrap_or(Value::Null);
    let truthy = |v: &Value| v.as_bool().unwrap_or(false);
    let name = row.label.clone().filter(|l| !l.is_empty()).or_else(|| get("name").as_str().filter(|n| !n.is_empty()).map(str::to_owned)).unwrap_or_else(|| row.name.clone());
    let kind = get("kind").as_str().filter(|k| !k.is_empty()).map_or_else(|| row.kind.clone(), str::to_owned);
    json!({
        "id": row.device_id, "name": name, "kind": kind, "renamed": row.label.as_deref().is_some_and(|l| !l.is_empty()),
        "saved_at": row.saved_at, "online": truthy(&get("online")), "playing": truthy(&get("playing")),
        "track": get("track"), "volume": get("volume"), "position": live.as_ref().and_then(|l| l.get("position")).cloned().unwrap_or(json!(0)),
        "seen_seconds": get("seen_seconds"), "shuffle": get("shuffle"), "repeat": get("repeat"), "liked": get("liked"),
    })
}

/// « Appareils » : les appareils enregistrés (PC…), allumés ou non.
async fn saved(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Value>>, ApiError> {
    let rows = repo::connect_saved(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    Ok(Json(rows.iter().map(|r| saved_item(&s, c.user_id, r)).collect()))
}

async fn save(State(s): State<AppState>, Approved(c): Approved, ApiJson(p): ApiJson<SaveIn>) -> Result<Json<Value>, ApiError> {
    text_len(at(&["device_id"]), &p.device_id, 6, 64)?;
    let Some(live) = s.connect.device_info(c.user_id, &p.device_id) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Appareil introuvable : ouvre Sona dessus, avec ce compte."));
    };
    let rows = repo::connect_saved(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    if rows.len() >= MAX_SAVED && rows.iter().all(|r| r.device_id != p.device_id) {
        return Err(ApiError::new(StatusCode::CONFLICT, &format!("{MAX_SAVED} appareils au plus : oublies-en un d'abord.")));
    }
    let (name, kind) = (live["name"].as_str().unwrap_or(""), live["kind"].as_str().unwrap_or(""));
    repo::connect_save(&s.db, c.user_id, &p.device_id, name, kind).await.map_err(ApiError::internal)?;
    let rows = repo::connect_saved(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    let row = rows.iter().find(|r| r.device_id == p.device_id).ok_or_else(|| ApiError::internal("appareil enregistré introuvable"))?;
    Ok(Json(saved_item(&s, c.user_id, row)))
}

async fn forget(State(s): State<AppState>, Approved(c): Approved, Path(device_id): Path<String>) -> Result<StatusCode, ApiError> {
    repo::connect_forget(&s.db, c.user_id, &device_id).await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Renomme un appareil enregistré (nom vide : son propre nom).
async fn rename(State(s): State<AppState>, Approved(c): Approved, Path(device_id): Path<String>, ApiJson(p): ApiJson<RenameIn>) -> Result<Json<Value>, ApiError> {
    text_len(at(&["name"]), &p.name, 0, 40)?;
    let label = Some(p.name.trim()).filter(|l| !l.is_empty());
    if !repo::connect_rename(&s.db, c.user_id, &device_id, label).await.map_err(ApiError::internal)? {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Appareil inconnu."));
    }
    let rows = repo::connect_saved(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    let row = rows.iter().find(|r| r.device_id == device_id).ok_or_else(|| ApiError::internal("appareil introuvable"))?;
    Ok(Json(saved_item(&s, c.user_id, row)))
}

/// « À suivre » sur un autre appareil : sa file, pour y choisir un titre.
async fn device_queue(State(s): State<AppState>, Approved(c): Approved, Path(device_id): Path<String>) -> Result<Json<Value>, ApiError> {
    s.connect.device_queue(c.user_id, &device_id).map(Json).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Cet appareil n'est plus connecté."))
}
