//! Identification de l'appelant, comme `app/api/auth.py` : l'ancien jeton unique `API_TOKEN` (administrateur), un jeton Supabase
//! (vérifié par le service de comptes) ou une session d'appareil / Last.fm (jeton dont seule l'empreinte SHA-256 est en base).

use axum::{
    Json,
    extract::FromRequestParts,
    http::{Method, StatusCode, header::AUTHORIZATION, request::Parts},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::{
    accounts::{Denied, SonaAccounts},
    app::AppState,
};

const PENDING_MESSAGE: &str = "Ce type de compte n'est plus ouvert aux nouveaux venus : crée un compte Sona.";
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
        // L'écran de sanction lit le corps tel quel : `{error: "sanctioned", status, reason, until}`.
        let body = if self.1["error"] == "sanctioned" { self.1 } else { json!({ "detail": self.1 }) };
        (self.0, Json(body)).into_response()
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
    /// UUID du compte Supabase rattaché (`None` : ancien compte Last.fm jamais rattaché).
    #[sqlx(default)]
    pub supabase_uid: Option<String>,
}

impl Account {
    /// Nom montré aux autres : le pseudo Last.fm, jamais le nom interne `sb:<uuid>` d'un compte Sona.
    pub fn username(&self) -> String {
        if self.lastfm_username.starts_with("sb:") {
            self.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Sona".into())
        } else {
            self.lastfm_username.clone()
        }
    }

    pub fn is_sona(&self) -> bool {
        self.supabase_uid.is_some() || self.lastfm_username.starts_with("sb:")
    }
}

/// L'appelant, quel que soit l'état de son compte (`identify` côté Python).
pub struct Caller {
    pub account: Option<Account>,
    /// Espace de données : celui du compte, ou `API_USER_ID` pour l'ancien jeton.
    pub user_id: i64,
    pub is_admin: bool,
    /// Connexion anonyme (« sans compte ») : écoute oui, actions lourdes non.
    pub is_guest: bool,
}

impl Caller {
    /// Le propriétaire : un administrateur qui est le compte `SONA_OWNER_UID` (ou l'ancien jeton). Sans ce réglage, tout administrateur.
    pub fn is_owner(&self, settings: &crate::config::Settings) -> bool {
        if !self.is_admin {
            return false;
        }
        match (&settings.owner_uid, &self.account) {
            (Some(owner), Some(a)) => a.supabase_uid.as_deref().is_some_and(|u| u.to_lowercase() == *owner),
            _ => true,
        }
    }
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
                return Ok(Caller { account: None, user_id: state.settings.api_user_id, is_admin: true, is_guest: false });
            }
        }
        if let Some(accounts) = state.accounts.as_ref().filter(|_| looks_like_jwt(&token)) {
            return supabase(state, accounts, &token).await;
        }
        let hash = hex::encode(Sha256::digest(token.as_bytes()));
        let account = sqlx::query_as::<_, Account>(
            "SELECT a.*, (SELECT uid FROM supabase_links WHERE account_id = a.id) AS supabase_uid
             FROM app_sessions s JOIN app_accounts a ON a.id = s.account_id
             WHERE s.token_hash = ?",
        )
        .bind(hash)
        .fetch_optional(&state.db)
        .await
        .map_err(ApiError::internal)?;
        let Some(a) = account else { return Err(expired()) };
        let mut is_admin = a.is_admin;
        // Session d'appareil (TV, casque) d'un compte Sona : sanctions et rôle s'appliquent comme avec le jeton Supabase.
        if let (Some(uid), Some(accounts)) = (&a.supabase_uid, &state.accounts) {
            let who = accounts.standing(uid).await.map_err(denied)?.ok_or_else(expired)?;
            if let Some(status @ ("banned" | "suspended")) = who["status"].as_str() {
                return Err(sanctioned(status, None, None));
            }
            if let Some(role) = who["role"].as_str() {
                is_admin = role == "admin";
            }
        }
        Ok(Caller { user_id: a.user_id, is_admin, account: Some(a), is_guest: false })
    }
}

fn expired() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "Session expirée ou invalide : reconnecte-toi.")
}

fn sanctioned(status: &str, reason: Option<String>, until: Option<String>) -> ApiError {
    ApiError(StatusCode::FORBIDDEN, json!({ "error": "sanctioned", "status": status, "reason": reason, "until": until }))
}

fn denied(why: Denied) -> ApiError {
    match why {
        Denied::Invalid => expired(),
        Denied::Sanctioned { status, reason, until } => sanctioned(&status, reason, until),
        Denied::Unavailable => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Service de comptes indisponible."),
    }
}

fn looks_like_jwt(token: &str) -> bool {
    token.len() < 8192 && token.split('.').count() == 3 && token.split('.').all(|p| !p.is_empty())
}

/// Réclamation `is_anonymous` du jeton. Lue seulement APRÈS sa vérification par le service de comptes.
fn anonymous(token: &str) -> bool {
    token
        .split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|claims| claims["is_anonymous"] == true)
}

/// Jeton Supabase : le service de comptes le vérifie à chaque appel ; le compte de données est créé à la première requête.
async fn supabase(state: &AppState, accounts: &SonaAccounts, token: &str) -> Result<Caller, ApiError> {
    let who = accounts.verify(token).await.map_err(denied)?;
    let profile = accounts.profile(&who.uid).await;
    let field = |k: &str| profile[k].as_str().filter(|v| !v.is_empty()).map(str::to_owned);
    let display = field("display_name").unwrap_or_else(|| who.username.clone());
    let account = crate::repo::ensure_account_for_uid(&state.db, &who.uid, &display, field("avatar_url").as_deref(), who.is_admin)
        .await
        .map_err(ApiError::internal)?;
    Ok(Caller { user_id: account.user_id, is_admin: who.is_admin, is_guest: anonymous(token), account: Some(account) })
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

/// Le propriétaire de Sona (`require_owner`) : il gère la lecture.
pub struct Owner;

impl FromRequestParts<AppState> for Owner {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let Admin(caller) = Admin::from_request_parts(parts, state).await?;
        if caller.is_owner(&state.settings) {
            Ok(Owner)
        } else {
            Err(ApiError::new(StatusCode::FORBIDDEN, "Réservé au propriétaire de Sona."))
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
