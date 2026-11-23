//! Identification de l'appelant, comme `app/api/auth.py` : l'ancien jeton
//! unique `API_TOKEN` (administrateur) ou une session de l'app (jeton dont
//! seule l'empreinte SHA-256 est en base).

use axum::{
    Json,
    extract::FromRequestParts,
    http::{Method, StatusCode, header::AUTHORIZATION, request::Parts},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::app::AppState;

const PENDING_MESSAGE: &str = "Compte en attente de validation par un administrateur.";
const REJECTED_MESSAGE: &str = "Accès à l'app refusé par un administrateur.";

/// Erreur au format FastAPI : `{"detail": ...}` (texte, ou liste pour un 422).
pub struct ApiError(pub StatusCode, pub Value);

impl ApiError {
    pub fn new(status: StatusCode, detail: &str) -> Self {
        Self(status, Value::String(detail.to_owned()))
    }

    pub fn internal(e: impl std::fmt::Display) -> Self {
        tracing::error!("erreur interne : {e}");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne.")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "detail": self.1 }))).into_response()
    }
}

#[derive(sqlx::FromRow, Clone, Debug)]
pub struct Account {
    pub id: i64,
    pub lastfm_username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub status: String,
    pub is_admin: bool,
    pub user_id: i64,
    pub scrobble_to_lastfm: bool,
    pub created_at: String,
    pub share_listening: bool,
    pub lastfm_session_key: Option<String>,
}

/// L'appelant, quel que soit l'état de son compte (`identify` côté Python).
pub struct Caller {
    pub account: Option<Account>,
    /// Espace de données : celui du compte, ou `API_USER_ID` pour l'ancien jeton.
    pub user_id: i64,
    pub is_admin: bool,
}

/// Compte accepté par un administrateur : toutes les routes de l'app
/// (`require_token` côté Python).
pub struct Approved(pub Caller);

pub(crate) fn bearer_token(parts: &Parts) -> Result<String, ApiError> {
    let header = parts.headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
    if let Some((scheme, token)) = header.and_then(|h| h.split_once(' ')) {
        if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
            return Ok(token.trim().to_owned());
        }
    }
    // Lecteur web : une balise <audio> n'envoie pas d'en-tête, le jeton passe
    // alors dans l'adresse — seulement pour lire un flux audio.
    if parts.method == Method::GET && parts.uri.path().starts_with("/stream/") {
        let query = parts.uri.query().unwrap_or("");
        if let Some(token) = query.split('&').find_map(|kv| kv.strip_prefix("token=")) {
            if !token.is_empty() {
                return Ok(token.to_owned());
            }
        }
    }
    Err(ApiError::new(StatusCode::UNAUTHORIZED, "Connexion requise."))
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = bearer_token(parts)?;
        if let Some(api_token) = &state.settings.api_token {
            if bool::from(token.as_bytes().ct_eq(api_token.as_bytes())) {
                return Ok(Caller { account: None, user_id: state.settings.api_user_id, is_admin: true });
            }
        }
        let hash = hex::encode(Sha256::digest(token.as_bytes()));
        let account = sqlx::query_as::<_, Account>(
            "SELECT a.id, a.lastfm_username, a.display_name, a.avatar_url, a.status, a.is_admin,
                    a.user_id, a.scrobble_to_lastfm, a.created_at, a.share_listening, a.lastfm_session_key
             FROM app_sessions s JOIN app_accounts a ON a.id = s.account_id
             WHERE s.token_hash = ?",
        )
        .bind(hash)
        .fetch_optional(&state.db)
        .await
        .map_err(ApiError::internal)?;
        match account {
            Some(a) => Ok(Caller { user_id: a.user_id, is_admin: a.is_admin, account: Some(a) }),
            None => Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "Session expirée ou invalide : reconnecte-toi.",
            )),
        }
    }
}

impl FromRequestParts<AppState> for Approved {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let caller = Caller::from_request_parts(parts, state).await?;
        match caller.account.as_ref().map(|a| a.status.as_str()) {
            None | Some("approved") => Ok(Approved(caller)),
            Some("pending") => Err(ApiError::new(StatusCode::FORBIDDEN, PENDING_MESSAGE)),
            Some(_) => Err(ApiError::new(StatusCode::FORBIDDEN, REJECTED_MESSAGE)),
        }
    }
}

/// Administrateur d'un compte accepté (`require_admin` côté Python).
pub struct Admin(pub Caller);

impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Approved(caller) = Approved::from_request_parts(parts, state).await?;
        if caller.is_admin {
            Ok(Admin(caller))
        } else {
            Err(ApiError::new(StatusCode::FORBIDDEN, "Réservé aux administrateurs."))
        }
    }
}

/// Le jeton présenté, sans le vérifier (`bearer_token` côté Python : déconnexion).
pub struct Bearer(pub String);

impl FromRequestParts<AppState> for Bearer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, ApiError> {
        bearer_token(parts).map(Bearer)
    }
}
