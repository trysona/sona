//! Connexion d'un appareil par QR code (`app/api/routers/device_login.py`) : la TV affiche un QR code,
//! on l'autorise depuis un appareil connecté.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiJson, accounts::AccountOut, check_len};
use crate::{
    app::AppState,
    auth::{ApiError, Approved, Caller},
    device_login::{POLL_INTERVAL, TTL_SECONDS, network_key, now},
    repo,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/device/nearby", get(nearby))
        .route("/auth/device/start", post(start))
        .route("/auth/device/poll", post(poll))
        .route("/auth/device/approve", post(approve))
        .route("/auth/device/deny", post(deny))
        .route("/auth/device/{user_code}", get(details))
}

#[derive(Deserialize)]
struct StartIn {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct PollIn {
    device_code: String,
}

#[derive(Deserialize)]
struct CodeIn {
    user_code: String,
}

/// Adresse que la TV affichera en QR code. Le schéma suit `X-Forwarded-Proto` (comme uvicorn derrière nginx).
fn verify_url(s: &AppState, headers: &HeaderMap, user_code: &str) -> String {
    let base = match (&s.settings.web_app_url, &s.settings.share_base_url) {
        (Some(url), _) => url.clone(),
        (None, Some(share)) => format!("{share}/web"),
        (None, None) => {
            let host = headers.get("host").and_then(|h| h.to_str().ok()).unwrap_or("localhost");
            let scheme = headers.get("x-forwarded-proto").and_then(|h| h.to_str().ok()).and_then(|v| v.split(',').next()).map_or("http", str::trim);
            format!("{scheme}://{host}/web")
        }
    };
    format!("{}/?link={user_code}", base.trim_end_matches('/'))
}

async fn start(State(s): State<AppState>, headers: HeaderMap, ApiJson(body): ApiJson<StartIn>) -> Result<Json<Value>, ApiError> {
    check_len("name", &body.name, 0, 60)?;
    let network = network_of(&s, &headers);
    let Some(created) = s.devices.start(&body.name, &network) else {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Trop de connexions en attente : réessaie dans quelques minutes."));
    };
    // Les appareils du compte posés sur le même réseau voient la demande tout de suite : un appui sur « Autoriser » suffit.
    for user_id in s.devices.watchers_of(&created.network) {
        s.connect.wake(user_id);
    }
    Ok(Json(json!({
        "device_code": created.device_code,
        "user_code": created.user_code,
        "verify_url": verify_url(&s, &headers, &created.user_code),
        "expires_in": TTL_SECONDS as i64,
        "interval": POLL_INTERVAL,
    })))
}

/// Le réseau de l'appelant, d'après l'adresse transmise par le proxy local. Sans proxy et à l'écoute sur le réseau, on ne sait pas :
/// rien n'est proposé, plutôt que de confondre tous les appareils.
pub(super) fn network_of(s: &AppState, headers: &HeaderMap) -> String {
    match headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()) {
        Some(ip) => network_key(ip),
        None if matches!(s.settings.host.as_str(), "127.0.0.1" | "localhost" | "::1") => network_key("127.0.0.1"),
        None => String::new(),
    }
}

/// Demandes de connexion venues du même réseau que l'appelant (vide pour le jeton unique).
pub(super) fn login_requests(s: &AppState, c: &Caller, headers: &HeaderMap) -> Vec<Value> {
    if c.account.is_none() {
        return Vec::new();
    }
    s.devices
        .nearby(&network_of(s, headers))
        .into_iter()
        .map(|r| json!({"user_code": r.user_code, "name": r.name, "expires_in": (TTL_SECONDS - (now() - r.created)).max(0.0) as i64}))
        .collect()
}

/// Appareils qui demandent l'accès depuis le même réseau : l'app propose « Autoriser ».
async fn nearby(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap) -> Json<Vec<Value>> {
    Json(login_requests(&s, &c, &headers))
}

/// `pending` tant que personne n'a autorisé ; `approved` (une seule fois) avec la session ; 410 si expiré ou refusé.
async fn poll(State(s): State<AppState>, ApiJson(body): ApiJson<PollIn>) -> Result<Json<Value>, ApiError> {
    check_len("device_code", &body.device_code, 10, 100)?;
    let gone = |m: &str| ApiError::new(StatusCode::GONE, m);
    let Some(found) = s.devices.by_device_code(&body.device_code).filter(|f| !f.expired(now())) else {
        return Err(gone("Code expiré : relance la connexion."));
    };
    if found.denied {
        s.devices.consume(&found.device_code);
        return Err(gone("Connexion refusée depuis l'autre appareil."));
    }
    let Some(token) = found.session_token else { return Ok(Json(json!({"status": "pending"}))) };
    s.devices.consume(&found.device_code);
    let account: Option<AccountOut> = found.account.map(Into::into);
    Ok(Json(json!({"status": "approved", "session_token": token, "account": account})))
}

/// Ce que l'appareil connecté voit avant d'autoriser : le nom de l'appareil qui demande.
async fn details(State(s): State<AppState>, _: Caller, Path(user_code): Path<String>) -> Result<Json<Value>, ApiError> {
    let Some(found) = s.devices.by_user_code(&user_code).filter(|f| !f.expired(now())) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Code inconnu ou expiré."));
    };
    Ok(Json(json!({"user_code": found.user_code, "name": found.name, "expires_in": (TTL_SECONDS - (now() - found.created)) as i64})))
}

/// Autorise l'appareil : il reçoit sa propre session sur ce compte.
async fn approve(State(s): State<AppState>, Approved(c): Approved, ApiJson(body): ApiJson<CodeIn>) -> Result<Json<Value>, ApiError> {
    crate::limits::no_guest(&c)?;
    check_len("user_code", &body.user_code, 4, 20)?;
    let Some(account) = c.account else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Connecte-toi avec ton compte Sona (pas avec le jeton du serveur) pour autoriser un appareil."));
    };
    let Some(found) = s.devices.by_user_code(&body.user_code).filter(|f| !f.expired(now())) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Code inconnu ou expiré : relance la connexion sur l'appareil."));
    };
    let token = repo::create_session(&s.db, account.id).await.map_err(ApiError::internal)?;
    s.devices.update(&found.device_code, |r| {
        r.session_token = Some(token);
        r.account = Some(account);
    });
    Ok(Json(json!({"ok": true, "name": found.name})))
}

async fn deny(State(s): State<AppState>, _: Caller, ApiJson(body): ApiJson<CodeIn>) -> Result<Json<Value>, ApiError> {
    check_len("user_code", &body.user_code, 4, 20)?;
    if let Some(found) = s.devices.by_user_code(&body.user_code) {
        s.devices.update(&found.device_code, |r| r.denied = true);
    }
    Ok(Json(json!({"ok": true})))
}
