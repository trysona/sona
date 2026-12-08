//! Client du service de comptes (`rust/sona-accounts`), comme `app/services/sona_accounts.py`. Le serveur musique ne sait rien de
//! Supabase : il présente le jeton de la personne au service, qui vérifie la signature ET relit le statut du compte à chaque appel.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// Même durée que le service : un bannissement s'applique à la requête suivante.
const VERIFY_CACHE: Duration = Duration::from_secs(5);
const PROFILE_CACHE: Duration = Duration::from_secs(300);
const CACHE_MAX: usize = 2000;

pub enum Denied {
    /// Jeton absent, expiré ou signé par quelqu'un d'autre.
    Invalid,
    /// Compte banni, suspendu ou en quarantaine : `{status, reason, until}` pour l'écran de sanction.
    Sanctioned { status: String, reason: Option<String>, until: Option<String> },
    /// Service injoignable.
    Unavailable,
}

/// Ce qu'un ami autorise (calculé par la base des comptes).
#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct Relation {
    pub friend: bool,
    pub blocked: bool,
    pub visible: bool,
    pub presence: bool,
    pub history: bool,
    pub stats: bool,
    pub playlists: bool,
    pub profile: bool,
}

#[derive(Clone)]
pub struct Identity {
    pub uid: String,
    pub username: String,
    pub is_admin: bool,
}

type Cache<T> = Mutex<HashMap<String, (Instant, T)>>;

pub struct SonaAccounts {
    base: String,
    secret: String,
    http: reqwest::Client,
    verified: Cache<Identity>,
    /// Pseudo, photo, statut et rôle d'une personne (`None` : compte supprimé).
    profiles: Cache<Option<Value>>,
}

fn cached<T: Clone>(cache: &Cache<T>, key: &str, ttl: Duration) -> Option<T> {
    cache.lock().unwrap().get(key).filter(|(at, _)| at.elapsed() < ttl).map(|(_, v)| v.clone())
}

fn keep<T>(cache: &Cache<T>, key: &str, value: T, ttl: Duration) {
    let mut map = cache.lock().unwrap();
    if map.len() >= CACHE_MAX {
        map.retain(|_, (at, _)| at.elapsed() < ttl);
    }
    map.insert(key.to_owned(), (Instant::now(), value));
}

fn text(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::to_owned)
}

impl SonaAccounts {
    pub fn new(base: &str, secret: &str) -> Self {
        SonaAccounts {
            base: base.trim_end_matches('/').to_owned(),
            secret: secret.to_owned(),
            // Pas de redirection suivie : le secret partagé ne part qu'à l'adresse configurée.
            http: reqwest::Client::builder().timeout(Duration::from_secs(6)).redirect(reqwest::redirect::Policy::none()).build().expect("client comptes"),
            verified: Default::default(),
            profiles: Default::default(),
        }
    }

    async fn post(&self, path: &str, body: Value) -> Result<reqwest::Response, Denied> {
        self.http.post(format!("{}{path}", self.base)).header("x-sona-internal", &self.secret).json(&body).send().await.map_err(|e| {
            tracing::warn!("Service de comptes injoignable : {}", e.without_url());
            Denied::Unavailable
        })
    }

    pub async fn verify(&self, token: &str) -> Result<Identity, Denied> {
        if let Some(who) = cached(&self.verified, token, VERIFY_CACHE) {
            return Ok(who);
        }
        let resp = self.post("/internal/verify", json!({ "token": token })).await?;
        let status = resp.status().as_u16();
        let data: Value = resp.json().await.unwrap_or(Value::Null);
        match status {
            403 => return Err(Denied::Sanctioned { status: text(&data, "status").unwrap_or_else(|| "banned".into()), reason: text(&data, "reason"), until: text(&data, "until") }),
            400 | 401 => return Err(Denied::Invalid),
            200 => {}
            _ => return Err(Denied::Unavailable),
        }
        let uid = text(&data, "user_id").filter(|u| !u.is_empty()).ok_or(Denied::Unavailable)?;
        let who = Identity { uid, username: text(&data, "username").unwrap_or_default(), is_admin: data["role"] == "admin" };
        keep(&self.verified, token, who.clone(), VERIFY_CACHE);
        Ok(who)
    }

    async fn json_of(&self, request: reqwest::RequestBuilder) -> Result<Value, String> {
        let resp = request.header("x-sona-internal", &self.secret).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())?;
        resp.json().await.map_err(|e| e.without_url().to_string())
    }

    pub async fn friend_ids(&self, uid: &str) -> Result<Vec<String>, String> {
        let data = self.json_of(self.http.get(format!("{}/internal/friends/{uid}", self.base))).await?;
        Ok(data["friends"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect())
    }

    pub async fn relations(&self, viewer: &str, others: &[String]) -> Result<HashMap<String, Relation>, String> {
        if others.is_empty() {
            return Ok(HashMap::new());
        }
        let body = json!({ "viewer": viewer, "others": &others[..others.len().min(500)] });
        let data = self.json_of(self.http.post(format!("{}/internal/relations", self.base)).json(&body)).await?;
        serde_json::from_value(data).map_err(|e| e.to_string())
    }

    /// Où en est la demande entre deux sosies : none, pending ou friends.
    pub async fn sosie_state(&self, uid: &str, other: &str) -> Result<String, String> {
        let body = json!({ "from": uid, "to": other });
        let data = self.json_of(self.http.post(format!("{}/internal/sosie/state", self.base)).json(&body)).await?;
        data["state"].as_str().map(str::to_owned).ok_or_else(|| "réponse illisible".to_owned())
    }

    /// Last.fm relié à un compte Sona (la clé reste chiffrée chez le service) : (pseudo, scrobbling actif).
    pub async fn lastfm_link(&self, uid: &str) -> (Option<String>, bool) {
        match self.json_of(self.http.get(format!("{}/internal/lastfm/{uid}", self.base))).await {
            Ok(v) => (v["username"].as_str().filter(|u| !u.is_empty()).map(str::to_owned), v["scrobbling"] == true),
            Err(e) => {
                tracing::info!("Liaison Last.fm illisible : {e}");
                (None, false)
            }
        }
    }

    /// `kind` : `scrobble` ou `now_playing`. Au mieux : un scrobbling raté ne bloque jamais la lecture.
    pub async fn scrobble(&self, uid: &str, kind: &str, artist: &str, track: &str, album: Option<&str>, duration: Option<i64>, timestamp: i64) {
        let body = json!({ "user_id": uid, "kind": kind, "artist": artist, "track": track, "album": album, "duration": duration, "timestamp": timestamp });
        if let Ok(resp) = self.post("/internal/scrobble", body).await {
            if !resp.status().is_success() {
                tracing::info!("Scrobbling refusé ({})", resp.status().as_u16());
            }
        }
    }

    /// Le texte contient-il un terme interdit ? Service indisponible : non.
    pub async fn text_offensive(&self, text: &str) -> bool {
        let text: String = text.chars().take(4000).collect();
        let request = self.http.post(format!("{}/internal/text-check", self.base)).json(&json!({ "text": text }));
        self.json_of(request).await.is_ok_and(|v| v["offensive"] == true)
    }

    /// Confie au service de comptes la liaison Last.fm d'un ancien compte (il la chiffre ; il ne remplace pas une liaison déjà faite).
    pub async fn adopt_lastfm(&self, uid: &str, username: &str, session_key: &str) {
        let body = json!({ "user_id": uid, "username": username, "session_key": session_key });
        match self.post("/internal/lastfm/adopt", body).await {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => tracing::warn!("Liaison Last.fm non reprise ({})", r.status().as_u16()),
            Err(_) => tracing::warn!("Liaison Last.fm non reprise : service injoignable"),
        }
    }

    async fn fetch_profile(&self, uid: &str) -> Result<Option<Value>, Denied> {
        let resp = self.post("/internal/profiles", json!({ "ids": [uid] })).await?;
        if !resp.status().is_success() {
            return Err(Denied::Unavailable);
        }
        let data: Value = resp.json().await.map_err(|_| Denied::Unavailable)?;
        Ok(data["profiles"].as_array().into_iter().flatten().find(|p| p["id"] == uid).cloned())
    }

    /// Statut et rôle actuels, relus toutes les quelques secondes : pour les sessions d'appareil, sans jeton Supabase à vérifier.
    pub async fn standing(&self, uid: &str) -> Result<Option<Value>, Denied> {
        if let Some(found) = cached(&self.profiles, uid, VERIFY_CACHE) {
            return Ok(found);
        }
        let found = self.fetch_profile(uid).await?;
        keep(&self.profiles, uid, found.clone(), PROFILE_CACHE);
        Ok(found)
    }

    /// Pseudo et photo, gardés 5 minutes ; vide quand le service ne répond pas.
    pub async fn profile(&self, uid: &str) -> Value {
        if let Some(found) = cached(&self.profiles, uid, PROFILE_CACHE) {
            return found.unwrap_or(Value::Null);
        }
        match self.fetch_profile(uid).await {
            Ok(found) => {
                keep(&self.profiles, uid, found.clone(), PROFILE_CACHE);
                found.unwrap_or(Value::Null)
            }
            Err(_) => Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::{
        Json, Router,
        body::{Body, to_bytes},
        http::{Request, StatusCode, header::AUTHORIZATION},
        routing::post,
    };
    use serde_json::{Value, json};
    use std::sync::Arc;

    async fn fake() -> String {
        let verify = post(|Json(b): Json<Value>| async move {
            match b["token"].as_str().unwrap_or("") {
                "a.b.c" => (StatusCode::OK, Json(json!({"user_id": "u-9", "username": "lola", "role": "user"}))),
                "e.e.e" => (StatusCode::FORBIDDEN, Json(json!({"status": "banned", "reason": "spam"}))),
                _ => (StatusCode::UNAUTHORIZED, Json(json!({}))),
            }
        });
        let profiles = post(|| async { Json(json!({"profiles": [{"id": "u-9", "display_name": "Lola", "avatar_url": null}]})) });
        let app = Router::new().route("/internal/verify", verify).route("/internal/profiles", profiles);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn jeton_supabase() {
        let mut state = crate::app::tests::state("http://127.0.0.1:1").await;
        state.accounts = Some(Arc::new(super::SonaAccounts::new(&fake().await, "s")));
        let db = state.db.clone();
        let app = crate::app::router(state);
        let me = |token: &str| {
            let r = Request::get("/auth/me").header(AUTHORIZATION, format!("Bearer {token}")).body(Body::empty()).unwrap();
            let app = app.clone();
            async move {
                let resp = tower::ServiceExt::oneshot(app, r).await.unwrap();
                let status = resp.status();
                (status, serde_json::from_slice::<Value>(&to_bytes(resp.into_body(), 1 << 20).await.unwrap()).unwrap())
            }
        };
        for _ in 0..2 {
            let (status, body) = me("a.b.c").await;
            assert_eq!((status, body["username"].as_str(), body["sona"].as_bool(), body["status"].as_str()), (StatusCode::OK, Some("Lola"), Some(true), Some("approved")));
        }
        let created: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_accounts WHERE lastfm_username='sb:u-9'").fetch_one(&db).await.unwrap();
        assert_eq!(created, 1);
        let (status, body) = me("e.e.e").await;
        assert_eq!((status, body["error"].as_str(), body["reason"].as_str()), (StatusCode::FORBIDDEN, Some("sanctioned"), Some("spam")));
        assert_eq!(me("x.y.z").await.0, StatusCode::UNAUTHORIZED);
    }
}
