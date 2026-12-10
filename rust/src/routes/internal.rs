//! Routes de serveur à serveur pour `sona-accounts` (`app/api/routers/internal.py`) : export, suppression, modération. Protégées par
//! le secret partagé `x-sona-internal` ; non configuré, elles répondent 503 : jamais ouvertes par défaut. La modération des sessions
//! « Écoute ensemble » est dans `party.rs`.

use axum::{
    Json, Router,
    extract::{FromRequestParts, Path, State},
    http::{StatusCode, request::Parts},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

use super::ApiJson;
use crate::{app::AppState, auth::ApiError, repo};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/internal/users/{uid}/export", get(export))
        .route("/internal/users/{uid}", delete(remove))
        .route("/internal/content/{kind}/{reference}/{action}", post(moderate))
}

/// Preuve que l'appel vient du service de comptes.
pub(super) struct Internal;

impl FromRequestParts<AppState> for Internal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, s: &AppState) -> Result<Self, ApiError> {
        let Some(secret) = s.settings.sona_internal_secret.as_deref() else {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Routes internes non configurées."));
        };
        let given = parts.headers.get("x-sona-internal").map_or(&b""[..], |v| v.as_bytes());
        if bool::from(given.ct_eq(secret.as_bytes())) { Ok(Internal) } else { Err(ApiError::new(StatusCode::UNAUTHORIZED, "Refusé.")) }
    }
}

async fn user_of(s: &AppState, uid: &str) -> Result<Option<i64>, ApiError> {
    Ok(repo::account_for_uid(&s.db, uid).await.map_err(ApiError::internal)?.map(|a| a.user_id))
}

async fn export(State(s): State<AppState>, _: Internal, Path(uid): Path<String>) -> Result<Json<Value>, ApiError> {
    // Renvoyé tel quel : sona-accounts l'insère sous la clé « music » de l'export complet.
    Ok(Json(match user_of(&s, &uid).await? {
        Some(user_id) => repo::export_user_data(&s.db, user_id).await.map_err(ApiError::internal)?,
        None => json!({}),
    }))
}

async fn remove(State(s): State<AppState>, _: Internal, Path(uid): Path<String>) -> Result<StatusCode, ApiError> {
    if let Some(user_id) = user_of(&s, &uid).await? {
        s.parties.leave_all(user_id);
        s.parties.stations.forget(user_id);
        // Les fichiers eux-mêmes, avant leurs fiches.
        for row in repo::upload_list(&s.db, user_id).await.map_err(ApiError::internal)? {
            super::uploads::erase(&s, &row).await;
        }
        for cover in repo::custom_covers(&s.db, user_id).await.map_err(ApiError::internal)? {
            super::uploads::erase_cover(&s, Some(&cover)).await;
        }
        repo::delete_user_data(&s.db, user_id).await.map_err(ApiError::internal)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ContentIn {
    owner: Option<String>,
}

/// Masquer (repasse la playlist en privé) ou supprimer un contenu signalé.
async fn moderate(State(s): State<AppState>, _: Internal, Path((kind, reference, action)): Path<(String, String, String)>, ApiJson(body): ApiJson<ContentIn>) -> Result<Json<Value>, ApiError> {
    let id = Some(reference.as_str()).filter(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())).and_then(|r| r.parse::<i64>().ok());
    let (Some(id), true) = (id, kind == "playlist" && matches!(action.as_str(), "hide" | "delete")) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Contenu ou action inconnus."));
    };
    let owner = match body.owner.as_deref().filter(|o| !o.is_empty()) {
        Some(uid) => user_of(&s, uid).await?,
        None => None,
    };
    let Some(owner) = owner else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Propriétaire introuvable.")) };
    let Some(playlist) = repo::playlist_get(&s.db, owner, id).await.map_err(ApiError::internal)? else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Playlist introuvable."));
    };
    if action == "hide" {
        // Masquée : ses liens publics ne la montrent plus non plus.
        sqlx::query("UPDATE playlists SET visibility='private' WHERE id=? AND user_id=?").bind(id).bind(owner).execute(&s.db).await.map_err(ApiError::internal)?;
        sqlx::query("UPDATE share_links SET revoked=1 WHERE kind='playlist' AND ref=?").bind(id.to_string()).execute(&s.db).await.map_err(ApiError::internal)?;
    } else {
        repo::playlist_delete(&s.db, owner, id).await.map_err(ApiError::internal)?;
        super::uploads::erase_cover(&s, playlist.custom_cover.as_deref()).await;
    }
    Ok(Json(json!({"ok": true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::{Body, to_bytes}, http::Request};
    use std::sync::Arc;

    #[tokio::test]
    async fn export_et_suppression() {
        let mut state = crate::app::tests::state("http://127.0.0.1:1").await;
        let mut settings = (*state.settings).clone();
        settings.sona_internal_secret = Some("s3cret".into());
        state.settings = Arc::new(settings);
        let db = state.db.clone();
        let account = repo::ensure_account_for_uid(&db, "u-1", "Lola", None, false).await.unwrap();
        sqlx::query("INSERT INTO uploads (id, user_id, title, artist, duration_seconds, mime, size, path, chunks, created_at) VALUES ('f', ?, 'T', 'A', 1, 'audio/mpeg', 3, 'secret.mp3', NULL, 'x')")
            .bind(account.user_id)
            .execute(&db)
            .await
            .unwrap();
        let app = crate::app::router(state);
        let send = |method: &str, secret: &str| {
            let r = Request::builder().method(method).uri(if method == "GET" { "/internal/users/u-1/export" } else { "/internal/users/u-1" }).header("x-sona-internal", secret).body(Body::empty()).unwrap();
            let app = app.clone();
            async move {
                let resp = tower::ServiceExt::oneshot(app, r).await.unwrap();
                (resp.status(), String::from_utf8(to_bytes(resp.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap())
            }
        };
        assert_eq!(send("GET", "faux").await.0, StatusCode::UNAUTHORIZED);
        let (status, body) = send("GET", "s3cret").await;
        let data: Value = serde_json::from_str(&body).unwrap();
        assert_eq!((status, data["uploads"][0]["title"].as_str(), data["uploads"][0].get("path")), (StatusCode::OK, Some("T"), None));
        assert_eq!(send("DELETE", "s3cret").await.0, StatusCode::NO_CONTENT);
        let left: i64 = sqlx::query_scalar("SELECT (SELECT COUNT(*) FROM uploads) + (SELECT COUNT(*) FROM supabase_links WHERE uid='u-1')").fetch_one(&db).await.unwrap();
        assert_eq!(left, 0);
    }
}
