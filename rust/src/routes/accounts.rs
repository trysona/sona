use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header::LOCATION},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{ApiJson, path_id, url_encode};
use crate::{
    app::AppState,
    auth::{Account, Admin, ApiError, Bearer, Caller},
    repo,
};

// Reste à Python : `PUT /auth/me` (efface `presence`, état en mémoire, phase 4).
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/me", get(me).put(update_me))
        .route("/auth/config", get(config))
        .route("/auth/lastfm/callback", get(lastfm_callback))
        .route("/auth/lastfm/token", post(lastfm_token))
        .route("/auth/lastfm", post(lastfm_login))
        .route("/auth/logout", post(logout))
        .route("/admin/accounts", get(list_accounts))
        .route("/admin/accounts/{account_id}/{action}", post(decide))
}

const LASTFM_AUTH_URL: &str = "https://www.last.fm/api/auth/";
const APP_CALLBACK: &str = "encre://lastfm";

#[derive(Serialize)]
pub(super) struct AccountOut {
    id: Option<i64>,
    username: String,
    display_name: Option<String>,
    avatar_url: Option<String>,
    status: String,
    is_admin: bool,
    scrobble_to_lastfm: bool,
    created_at: Option<String>,
    share_listening: bool,
}

impl From<Account> for AccountOut {
    fn from(a: Account) -> Self {
        AccountOut {
            id: Some(a.id),
            username: a.lastfm_username,
            display_name: a.display_name,
            avatar_url: a.avatar_url,
            status: a.status,
            is_admin: a.is_admin,
            scrobble_to_lastfm: a.scrobble_to_lastfm,
            created_at: Some(a.created_at),
            share_listening: a.share_listening,
        }
    }
}

#[derive(serde::Deserialize)]
struct MeUpdate {
    scrobble_to_lastfm: Option<bool>,
    share_listening: Option<bool>,
}

fn legacy_account(state: &AppState) -> AccountOut {
    // L'ancien jeton unique (API_TOKEN) : administrateur sans compte Last.fm.
    AccountOut {
        id: None,
        username: state.settings.lastfm_user.clone().unwrap_or_else(|| "admin".into()),
        display_name: Some("Administrateur".into()),
        avatar_url: None,
        status: "approved".into(),
        is_admin: true,
        scrobble_to_lastfm: false,
        created_at: None,
        share_listening: true,
    }
}

async fn update_me(State(state): State<AppState>, caller: Caller, ApiJson(body): ApiJson<MeUpdate>) -> Result<Json<AccountOut>, ApiError> {
    let Some(account) = caller.account else { return Ok(Json(legacy_account(&state))) };
    if let Some(v) = body.scrobble_to_lastfm {
        repo::set_account_scrobbling(&state.db, account.id, v).await.map_err(ApiError::internal)?;
    }
    if let Some(v) = body.share_listening {
        repo::set_account_sharing(&state.db, account.id, v).await.map_err(ApiError::internal)?;
        if !v {
            state.presence.clear(caller.user_id);
        }
    }
    let fresh = repo::account_by_id(&state.db, account.id).await.map_err(ApiError::internal)?.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Compte introuvable."))?;
    Ok(Json(fresh.into()))
}

/// Accessible même en attente : l'app s'en sert pour savoir si l'accès a été accordé.
async fn me(State(state): State<AppState>, caller: Caller) -> Json<AccountOut> {
    Json(match caller.account {
        Some(a) => a.into(),
        // L'ancien jeton unique (API_TOKEN) : administrateur sans compte Last.fm.
        None => AccountOut {
            id: None,
            username: state.settings.lastfm_user.clone().unwrap_or_else(|| "admin".into()),
            display_name: Some("Administrateur".into()),
            avatar_url: None,
            status: "approved".into(),
            is_admin: true,
            scrobble_to_lastfm: false,
            created_at: None,
            share_listening: true,
        },
    })
}

#[derive(Serialize)]
struct AuthConfigOut {
    lastfm_enabled: bool,
    auth_url: Option<String>,
    api_key: Option<String>,
}

/// Publique : l'app en a besoin avant toute connexion.
async fn config(State(s): State<AppState>) -> Result<Json<AuthConfigOut>, ApiError> {
    // Le client Last.fm n'existe que si la clé ET le secret sont posés.
    let (Some(key), Some(_)) = (&s.settings.lastfm_api_key, &s.settings.lastfm_api_secret) else {
        return Ok(Json(AuthConfigOut { lastfm_enabled: false, auth_url: None, api_key: None }));
    };
    let url = format!("{LASTFM_AUTH_URL}?api_key={}&cb={}", url_encode(key), url_encode(APP_CALLBACK));
    Ok(Json(AuthConfigOut { lastfm_enabled: true, auth_url: Some(url), api_key: Some(key.clone()) }))
}

/// Retour de Last.fm après autorisation : renvoie vers l'app (`encre://lastfm?token=…`),
/// que la feuille de connexion d'iOS intercepte.
async fn lastfm_callback(Query(q): Query<HashMap<String, String>>) -> Result<Response, ApiError> {
    let Some(token) = q.get("token") else {
        return Err(super::invalid(
            ["query", "token"],
            "missing",
            "Field required".into(),
            json!(null),
            json!(null),
        ));
    };
    let url = format!("{APP_CALLBACK}?token={}", url_encode(token));
    Ok((StatusCode::FOUND, [(LOCATION, url)]).into_response())
}

/// N'importe quel jeton présenté : s'il n'ouvre aucune session, il n'y a rien à fermer.
async fn logout(State(s): State<AppState>, Bearer(token): Bearer) -> Result<StatusCode, ApiError> {
    repo::delete_session(&s.db, &hex::encode(Sha256::digest(token.as_bytes()))).await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_accounts(State(s): State<AppState>, _: Admin) -> Result<Json<Vec<AccountOut>>, ApiError> {
    let accounts = repo::list_accounts(&s.db).await.map_err(ApiError::internal)?;
    Ok(Json(accounts.into_iter().map(Into::into).collect()))
}

/// `approve` (accorder l'accès), `reject` (refuser / révoquer : ses sessions sont
/// fermées), `promote` / `demote` (droits d'admin).
async fn decide(
    State(s): State<AppState>,
    Admin(caller): Admin,
    Path((account_id, action)): Path<(String, String)>,
) -> Result<Json<AccountOut>, ApiError> {
    let account_id = path_id(&account_id, "account_id")?;
    let db = &s.db;
    if repo::account_by_id(db, account_id).await.map_err(ApiError::internal)?.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Compte introuvable."));
    }
    let me = caller.account.as_ref().map(|a| a.id);
    if me == Some(account_id) && matches!(action.as_str(), "reject" | "demote") {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Impossible de te retirer ton propre accès."));
    }
    match action.as_str() {
        "approve" => repo::set_account_status(db, account_id, "approved", me).await,
        "reject" => repo::set_account_status(db, account_id, "rejected", me).await,
        "promote" | "demote" => repo::set_account_admin(db, account_id, action == "promote").await,
        _ => return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Action inconnue : {action}"))),
    }
    .map_err(ApiError::internal)?;
    let updated = repo::account_by_id(db, account_id).await.map_err(ApiError::internal)?;
    updated.map(|a| Json(a.into())).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Compte introuvable."))
}

#[derive(Serialize)]
struct LastfmTokenOut {
    token: String,
    auth_url: String,
}

/// Connexion depuis Sona web installé sur l'écran d'accueil : le site demande ici un jeton, ouvre
/// la page d'autorisation avec, puis l'échange (`POST /auth/lastfm`) au retour.
async fn lastfm_token(State(s): State<AppState>) -> Result<Json<LastfmTokenOut>, ApiError> {
    let (Some(lastfm), Some(key)) = (&s.lastfm, &s.settings.lastfm_api_key) else {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Connexion Last.fm non configurée sur le serveur."));
    };
    let token = lastfm.get_token().await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, &e.to_string()))?;
    let auth_url = format!("{LASTFM_AUTH_URL}?api_key={}&token={}", url_encode(key), url_encode(&token));
    Ok(Json(LastfmTokenOut { token, auth_url }))
}

#[derive(serde::Deserialize)]
struct LastfmLoginIn {
    token: String,
}

#[derive(Serialize)]
struct LoginOut {
    session_token: String,
    account: AccountOut,
}

/// Échange le jeton renvoyé par Last.fm contre une session de l'app. Un nouveau compte attend la
/// validation d'un administrateur (sauf les pseudos de `ADMIN_LASTFM_USERS`, acceptés d'office).
async fn lastfm_login(State(s): State<AppState>, ApiJson(body): ApiJson<LastfmLoginIn>) -> Result<Json<LoginOut>, ApiError> {
    let Some(lastfm) = &s.lastfm else {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "Connexion Last.fm non configurée : LASTFM_API_KEY et LASTFM_API_SECRET dans le .env du serveur.",
        ));
    };
    let session = lastfm.get_session(&body.token).await.map_err(|e| ApiError::new(StatusCode::UNAUTHORIZED, &e.to_string()))?;
    let profile = lastfm.profile(&session.username).await;
    let is_admin = s.settings.admin_lastfm_users.contains(&session.username.to_lowercase());
    let (account, created) = repo::upsert_account(
        &s.db,
        &session.username,
        profile.display_name.as_deref(),
        profile.avatar_url.as_deref(),
        &session.key,
        is_admin,
        s.settings.api_user_id,
    )
    .await
    .map_err(ApiError::internal)?;
    if created && account.status == "pending" {
        tokio::spawn(notify_admins(s.clone(), account.display_name.clone(), account.lastfm_username.clone()));
    }
    let session_token = repo::create_session(&s.db, account.id).await.map_err(ApiError::internal)?;
    Ok(Json(LoginOut { session_token, account: account.into() }))
}

/// Prévient les admins du bot Telegram qu'une demande d'accès attend (au mieux : une notification
/// ratée ne bloque rien).
async fn notify_admins(s: AppState, display_name: Option<String>, username: String) {
    let Some(token) = s.settings.bot_token.clone() else { return };
    let name = display_name.filter(|n| !n.is_empty()).unwrap_or_else(|| username.clone());
    let text = format!(
        "🔔 Nouvelle demande d'accès à l'app Sona : {name} (Last.fm : {username}).\nAccepte-la depuis l'app : Réglages → Administration."
    );
    let result: Result<(), String> = async {
        for chat_id in repo::list_admins(&s.db).await.map_err(|e| e.to_string())? {
            s.http
                .post(format!("{}/bot{token}/sendMessage", s.settings.telegram_base))
                .form(&[("chat_id", chat_id.to_string()), ("text", text.clone())])
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::info!("Notification Telegram de la demande d'accès impossible : {e}");
    }
}
