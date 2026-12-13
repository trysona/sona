//! « Écoute ensemble » (`app/api/routers/party.py`, `services/party.py`).

use std::collections::HashSet;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use subtle::ConstantTimeEq;

use super::{ApiJson, body_error, check_len, decode_body, invalid, path_id};
use crate::{
    app::AppState,
    auth::{ApiError, Approved, Caller},
    models::Track,
    party::{INVITE_DEFAULT_TTL, INVITE_MAX_TTL, MAX_MESSAGE_LENGTH, MAX_PARTICIPANTS_LIMIT, MAX_UPCOMING, Party, PartyError, Publisher, Settings},
    social::{self, Permission},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/party", post(create))
        .route("/party/active", get(active))
        .route("/party/invites", get(invites))
        .route("/party/{code}/invite-friend", post(invite_friend))
        .route("/party/{code}/decline", post(decline))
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
        .route("/party/{code}/invite", post(create_invite).delete(revoke_invite))
        .route("/party/{code}/ban", post(ban))
        .route("/party/{code}/mute", post(mute))
        .route("/party/{code}/moderator", post(moderator))
        .route("/party/{code}/chat/{message_id}", delete(delete_message))
        // Modération par le service de comptes : la mémoire des sessions est ici.
        .route("/internal/sessions/{code}/{action}", post(moderation))
}

#[derive(Deserialize)]
struct StateIn {
    track: Option<Track>,
    #[serde(default = "zero")]
    position: Number,
    #[serde(default)]
    paused: bool,
    #[serde(flatten)]
    from: Publisher,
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
struct MuteIn {
    member_id: i64,
    #[serde(default = "yes")]
    muted: bool,
}

#[derive(Deserialize)]
struct ModeratorIn {
    member_id: i64,
    #[serde(default = "yes")]
    moderator: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Default)]
struct JoinIn {
    invite: Option<String>,
}

#[derive(Deserialize)]
struct InviteIn {
    #[serde(default = "default_ttl")]
    ttl_seconds: i64,
}

fn default_ttl() -> i64 {
    INVITE_DEFAULT_TTL
}

#[derive(Deserialize)]
struct SessionActionIn {
    user: Option<String>,
    message_id: Option<i64>,
}

/// Corps facultatif : vide ou `null` valent « rien ».
fn optional<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<Option<T>, ApiError> {
    if body.iter().all(u8::is_ascii_whitespace) || body == b"null" { Ok(None) } else { decode_body(body).map(Some) }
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
pub(super) fn identity(c: &Caller) -> (String, Option<String>) {
    match &c.account {
        None => ("Admin".into(), None),
        Some(a) => (a.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| a.username()), a.avatar_url.clone()),
    }
}

pub(super) fn uid(c: &Caller) -> Option<String> {
    c.account.as_ref().and_then(|a| a.supabase_uid.clone())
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
    Json(s.parties.create(c.user_id, &name, avatar, uid(&c)))
}

/// Sessions en cours : celles des amis (à rejoindre) et la sienne.
async fn active(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Value>>, ApiError> {
    let mut visible: HashSet<i64> = social::friend_accounts(&s, c.account.as_ref(), Permission::Presence).await.into_iter().map(|a| a.user_id).collect();
    visible.insert(c.user_id);
    Ok(Json(s.parties.active(c.user_id, &visible)))
}

/// Invitations reçues : l'application les relit toutes les quelques secondes.
async fn invites(State(s): State<AppState>, Approved(c): Approved) -> Json<Vec<Value>> {
    Json(s.parties.invites_for(c.user_id))
}

#[derive(Deserialize)]
struct FriendIn {
    account_id: i64,
}

async fn invite_friend(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<FriendIn>) -> Result<Json<Value>, ApiError> {
    let friends = social::friend_accounts(&s, c.account.as_ref(), Permission::Profile).await;
    let Some(friend) = friends.into_iter().find(|a| a.id == b.account_id) else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Cette personne n'est pas dans tes amis.")) };
    s.parties.with(&code, |p, _| p.invite_friend(c.user_id, friend.user_id))?;
    Ok(Json(json!({"invited": true})))
}

async fn decline(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    s.parties.with(&code, |p, _| Ok(p.decline_invite(c.user_id)))?;
    Ok(Json(json!({"declined": true})))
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

/// (ami accepté de l'hôte ?, un blocage existe avec un membre ?), calculés par le service de comptes. En cas de doute (service
/// injoignable) : ni ami, et refus, un blocage restant possible.
async fn relations_with(s: &AppState, c: &Caller, code: &str) -> Result<(bool, bool), ApiError> {
    let me = uid(c);
    let (others, host) = s.parties.with(code, |p, _| Ok(p.uids(me.as_deref().unwrap_or(""))))?;
    let (Some(accounts), Some(me)) = (&s.accounts, me) else { return Ok((false, false)) };
    if others.is_empty() {
        return Ok((false, false));
    }
    Ok(match accounts.relations(&me, &others).await {
        Ok(found) => (host.and_then(|h| found.get(&h).map(|r| r.friend)).unwrap_or(false), found.values().any(|r| r.blocked)),
        Err(e) => {
            tracing::warn!("Relations de la session illisibles : {e}");
            (false, true)
        }
    })
}

async fn join(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let payload: JoinIn = optional(&body)?.unwrap_or_default();
    if let Some(i) = &payload.invite {
        check_len("invite", i, 0, 200)?;
    }
    let (name, avatar) = identity(&c);
    let (is_friend, blocked) = relations_with(&s, &c, &code).await?;
    Ok(Json(s.parties.join(&code, c.user_id, &name, avatar, uid(&c), is_friend, blocked, payload.invite.as_deref())?))
}

async fn leave(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    s.parties.leave(&code, c.user_id)?;
    Ok(Json(json!({"left": true})))
}

async fn set_state(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(mut b): ApiJson<StateIn>) -> Result<Json<Value>, ApiError> {
    // La suite de la file est renvoyée à tout le monde : mêmes champs qu'un titre, rien d'autre.
    if let Some(upcoming) = &mut b.from.upcoming {
        upcoming.truncate(MAX_UPCOMING);
        *upcoming = upcoming.drain(..).filter_map(|v| serde_json::from_value::<Track>(v).ok()).map(|t| dump(&t)).collect();
    }
    if let Some(d) = &b.from.device {
        check_len("device", d, 1, 100)?;
    }
    let position = b.position.as_f64().unwrap_or(0.0);
    if position < 0.0 {
        return Err(body_error(vec![json!("body"), json!("position")], "greater_than_equal", "Input should be greater than or equal to 0".into(), json!(b.position), json!({ "ge": 0.0 })));
    }
    let track = b.track.as_ref().map(dump);
    Ok(Json(s.parties.with(&code, |p, t| {
        p.set_state(c.user_id, track, position, b.paused, t, b.from)?;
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
    // Filtre du service de comptes ; indisponible, le signalement et la modération restent.
    if let Some(accounts) = &s.accounts {
        if accounts.text_offensive(&b.text).await {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Message refusé : il contient un terme interdit."));
        }
    }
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

async fn settings(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<Settings>) -> Result<Json<Value>, ApiError> {
    if let Some(v) = b.max_participants {
        if v < 2 {
            return Err(body_error(vec![json!("body"), json!("max_participants")], "greater_than_equal", "Input should be greater than or equal to 2".into(), json!(v), json!({ "ge": 2 })));
        }
        if v > MAX_PARTICIPANTS_LIMIT {
            return Err(body_error(vec![json!("body"), json!("max_participants")], "less_than_equal", format!("Input should be less than or equal to {MAX_PARTICIPANTS_LIMIT}"), json!(v), json!({ "le": MAX_PARTICIPANTS_LIMIT })));
        }
    }
    Ok(Json(s.parties.with(&code, |p, t| {
        p.configure(c.user_id, b)?;
        Ok(p.view(c.user_id, t))
    })?))
}

async fn create_invite(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let ttl = optional::<InviteIn>(&body)?.map_or(INVITE_DEFAULT_TTL, |p| p.ttl_seconds);
    if !(60..=INVITE_MAX_TTL).contains(&ttl) {
        let (kind, bound, key) = if ttl < 60 { ("greater_than_equal", 60, "ge") } else { ("less_than_equal", INVITE_MAX_TTL, "le") };
        let how = if ttl < 60 { "greater" } else { "less" };
        return Err(body_error(vec![json!("body"), json!("ttl_seconds")], kind, format!("Input should be {how} than or equal to {bound}"), json!(ttl), json!({ key: bound })));
    }
    let (token, expires) = s.parties.with(&code, |p, _| p.create_invite(c.user_id, ttl))?;
    let at = DateTime::<Utc>::from_timestamp_micros((expires * 1e6) as i64).map(|d| d.to_rfc3339_opts(SecondsFormat::Micros, false));
    Ok(Json(json!({"token": token, "expires_at": at})))
}

/// Une action sur la session, puis son état vu par l'appelant.
fn act(s: &AppState, code: &str, viewer: i64, f: impl FnOnce(&mut Party) -> Result<(), PartyError>) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.parties.with(code, |p, t| {
        f(p)?;
        Ok(p.view(viewer, t))
    })?))
}

async fn revoke_invite(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    act(&s, &code, c.user_id, |p| p.revoke_invite(c.user_id))
}

async fn ban(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<MemberIn>) -> Result<Json<Value>, ApiError> {
    act(&s, &code, c.user_id, |p| p.ban(c.user_id, b.member_id))
}

async fn mute(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<MuteIn>) -> Result<Json<Value>, ApiError> {
    act(&s, &code, c.user_id, |p| p.mute(c.user_id, b.member_id, b.muted))
}

async fn moderator(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>, ApiJson(b): ApiJson<ModeratorIn>) -> Result<Json<Value>, ApiError> {
    act(&s, &code, c.user_id, |p| p.set_moderator(c.user_id, b.member_id, b.moderator))
}

async fn delete_message(State(s): State<AppState>, Approved(c): Approved, Path((code, message_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let id = path_id(&message_id, "message_id")?;
    act(&s, &code, c.user_id, |p| p.delete_message(Some(c.user_id), id))
}

/// `close`, `kick`, `delete_message`, demandés par le service de comptes (secret partagé ; non configuré, jamais ouvert).
async fn moderation(State(s): State<AppState>, headers: HeaderMap, Path((code, action)): Path<(String, String)>, ApiJson(b): ApiJson<SessionActionIn>) -> Result<Json<Value>, ApiError> {
    let Some(secret) = s.settings.sona_internal_secret.as_deref() else {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Routes internes non configurées."));
    };
    let given = headers.get("x-sona-internal").map_or(&b""[..], |v| v.as_bytes());
    if !bool::from(given.ct_eq(secret.as_bytes())) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Refusé."));
    }
    // Station publique : un message signalé se supprime, une personne « expulsée » perd le chat.
    if s.parties.stations.exists(&code) {
        s.parties.stations.with(&code, |st, _| match action.as_str() {
            "delete_message" => st.delete_message(b.message_id.unwrap_or(-1)),
            "kick" => {
                let user = st.user_of(b.user.as_deref()).ok_or(PartyError(404, "Membre introuvable.".into()))?;
                st.mute(user, true);
                Ok(())
            }
            _ => Err(PartyError(400, "Une station publique ne se ferme pas.".into())),
        })?;
        return Ok(Json(json!({"ok": true})));
    }
    s.parties.with(&code, |_, _| Ok(()))?;
    match action.as_str() {
        "close" => s.parties.close(&code),
        "kick" => s.parties.moderation_kick(&code, b.user.as_deref())?,
        "delete_message" => s.parties.with(&code, |p, _| p.delete_message(None, b.message_id.unwrap_or(-1)))?,
        other => return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Action inconnue : {other}"))),
    }
    Ok(Json(json!({"ok": true})))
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
