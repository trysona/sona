//! « Écoute ensemble » (`app/api/routers/party.py`, `services/party.py`).

use std::collections::HashSet;

use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Number, Value, json};

use super::{ApiJson, body_error, invalid, path_id};
use crate::{
    app::AppState,
    auth::{ApiError, Approved, Caller},
    models::Track,
    party::{MAX_MESSAGE_LENGTH, PartyError},
    repo,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/party", post(create))
        .route("/party/active", get(active))
        .route("/party/{code}", get(state))
        .route("/party/{code}/join", post(join))
        .route("/party/{code}/leave", post(leave))
        .route("/party/{code}/state", post(set_state))
        .route("/party/{code}/queue", post(propose))
        .route("/party/{code}/queue/consume", post(consume))
        .route("/party/{code}/queue/{item_id}/vote", post(vote))
        .route("/party/{code}/queue/{item_id}", delete(unpropose))
        .route("/party/{code}/react", post(react))
        .route("/party/{code}/chat", post(chat))
        .route("/party/{code}/skip", post(skip))
        .route("/party/{code}/command", post(command))
        .route("/party/{code}/settings", post(settings))
        .route("/party/{code}/transfer", post(transfer))
        .route("/party/{code}/kick", post(kick))
}

#[derive(Deserialize)]
struct StateIn {
    track: Option<Track>,
    #[serde(default = "zero")]
    position: Number,
    #[serde(default)]
    paused: bool,
}

fn zero() -> Number {
    Number::from(0)
}

#[derive(Deserialize)]
struct ProposeIn {
    track: Track,
}

#[derive(Deserialize)]
struct ConsumeIn {
    ids: Vec<i64>,
}

#[derive(Deserialize)]
struct ReactIn {
    emoji: String,
}

#[derive(Deserialize)]
struct ChatIn {
    text: String,
}

#[derive(Deserialize)]
struct CommandIn {
    action: String,
}

#[derive(Deserialize)]
struct SettingsIn {
    open_controls: Option<bool>,
}

#[derive(Deserialize)]
struct MemberIn {
    member_id: i64,
}

impl From<PartyError> for ApiError {
    fn from(e: PartyError) -> Self {
        ApiError::new(StatusCode::from_u16(e.0).unwrap_or(StatusCode::BAD_REQUEST), &e.1)
    }
}

/// Nom et photo affichés dans la session : le compte, ou « Admin » pour l'ancien jeton.
fn identity(c: &Caller) -> (String, Option<String>) {
    match &c.account {
        None => ("Admin".into(), None),
        Some(a) => (a.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| a.lastfm_username.clone()), a.avatar_url.clone()),
    }
}

fn dump(t: &Track) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

fn text_len(field: &str, value: &str, min: usize, max: usize) -> Result<(), ApiError> {
    let n = value.chars().count();
    if n < min {
        return Err(body_error(vec![json!("body"), json!(field)], "string_too_short", "String should have at least 1 character".into(), json!(value), json!({ "min_length": min })));
    }
    if n > max {
        return Err(body_error(vec![json!("body"), json!(field)], "string_too_long", format!("String should have at most {max} characters"), json!(value), json!({ "max_length": max })));
    }
    Ok(())
}

async fn create(State(s): State<AppState>, Approved(c): Approved) -> Json<Value> {
    let (name, avatar) = identity(&c);
    Json(s.parties.create(c.user_id, &name, avatar))
}

/// Sessions en cours : celles des amis (à rejoindre) et la sienne.
async fn active(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Value>>, ApiError> {
    let mut visible: HashSet<i64> = repo::list_accounts(&s.db).await.map_err(ApiError::internal)?.into_iter().filter(|a| a.status == "approved" && a.share_listening).map(|a| a.user_id).collect();
    visible.insert(c.user_id);
    Ok(Json(s.parties.active(c.user_id, &visible)))
}

/// `float` de pydantic pour une valeur de requête, bornée.
fn float_query(raw: Option<&str>, name: &str, default: f64, ge: f64, le: f64) -> Result<f64, ApiError> {
    let Some(value) = raw.unwrap_or("").split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=')) else { return Ok(default) };
    let n: f64 = value.parse().map_err(|_| invalid(["query", name], "float_parsing", "Input should be a valid number, unable to parse string as a number".into(), json!(value), Value::Null))?;
    if n < ge {
        return Err(invalid(["query", name], "greater_than_equal", format!("Input should be greater than or equal to {}", ge as i64), json!(value), json!({ "ge": ge })));
    }
    if n > le {
        return Err(invalid(["query", name], "less_than_equal", format!("Input should be less than or equal to {}", le as i64), json!(value), json!({ "le": le })));
    }
    Ok(n)
}

async fn state(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, RawQuery(q): RawQuery) -> Result<Json<Value>, ApiError> {
    let since = match q.as_deref().unwrap_or("").split('&').find_map(|kv| kv.strip_prefix("since=")) {
        None => None,
        Some(raw) => Some(raw.parse::<i64>().map_err(|_| invalid(["query", "since"], "int_parsing", "Input should be a valid integer, unable to parse string as an integer".into(), json!(raw), Value::Null))?),
    };
    let wait = float_query(q.as_deref(), "wait", 0.0, 0.0, 25.0)?;
    s.parties.with(&code, |p, _| p.touch_member(c.user_id))?;
    if let (Some(since), true) = (since, wait > 0.0) {
        s.parties.wait_change(&code, since, wait).await;
        // La session a pu se fermer pendant l'attente.
        let still = s.parties.with(&code, |p, _| Ok(p.members_contains(c.user_id)))?;
        if !still {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "Tu ne fais plus partie de cette session."));
        }
    }
    Ok(Json(s.parties.with(&code, |p, t| Ok(p.view(c.user_id, t)))?))
}

async fn join(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    let (name, avatar) = identity(&c);
    Ok(Json(s.parties.join(&code, c.user_id, &name, avatar)?))
}

async fn leave(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    s.parties.leave(&code, c.user_id)?;
    Ok(Json(json!({"left": true})))
}

async fn set_state(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<StateIn>) -> Result<Json<Value>, ApiError> {
    let position = b.position.as_f64().unwrap_or(0.0);
    if position < 0.0 {
        return Err(body_error(vec![json!("body"), json!("position")], "greater_than_equal", "Input should be greater than or equal to 0".into(), json!(b.position), json!({ "ge": 0.0 })));
    }
    let track = b.track.as_ref().map(dump);
    Ok(Json(s.parties.with(&code, |p, t| {
        p.set_state(c.user_id, track, position, b.paused, t)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn propose(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<ProposeIn>) -> Result<Json<Value>, ApiError> {
    let track = dump(&b.track);
    Ok(Json(s.parties.with(&code, |p, t| {
        p.propose(c.user_id, track)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn consume(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<ConsumeIn>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(&code, |p, t| {
        p.consume(c.user_id, &b.ids)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn vote(State(s): State<AppState>, Approved(c): Approved, Path((code, item_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let item_id = path_id(&item_id, "item_id")?;
    Ok(Json(s.parties.with(&code, |p, t| {
        p.vote(c.user_id, item_id)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn unpropose(State(s): State<AppState>, Approved(c): Approved, Path((code, item_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let item_id = path_id(&item_id, "item_id")?;
    Ok(Json(s.parties.with(&code, |p, t| {
        p.unpropose(c.user_id, item_id)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn react(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<ReactIn>) -> Result<Json<Value>, ApiError> {
    text_len("emoji", &b.emoji, 1, 8)?;
    Ok(Json(s.parties.with(&code, |p, t| {
        p.react(c.user_id, &b.emoji)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn chat(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<ChatIn>) -> Result<Json<Value>, ApiError> {
    text_len("text", &b.text, 1, MAX_MESSAGE_LENGTH)?;
    Ok(Json(s.parties.with(&code, |p, t| {
        p.say(c.user_id, &b.text)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn skip(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(&code, |p, t| {
        p.vote_skip(c.user_id)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn command(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<CommandIn>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(&code, |p, t| {
        p.command(c.user_id, &b.action)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn settings(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<SettingsIn>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(&code, |p, t| {
        p.configure(c.user_id, b.open_controls)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn transfer(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<MemberIn>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(&code, |p, t| {
        p.transfer(c.user_id, b.member_id)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn kick(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<MemberIn>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(&code, |p, t| {
        p.kick(c.user_id, b.member_id)?;
        Ok(p.view(c.user_id, t))
    })?))
}
