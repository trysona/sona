//! Liens de partage d'un titre, d'un album ou d'une playlist (`app/api/routers/share.py`,
//! `app/services/share.py`) : lister, créer, révoquer, ouvrir dans Sona. La page publique est dans `share_page.rs` ; seul un contenu
//! Spotify avec identifiants d'API est relayé à Python.

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Duration, SecondsFormat, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{
    catalog::{any_album, any_track, needs_python},
    check_len, decode_body, invalid,
};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    models::Track,
    proxy,
    repo::{self, ShareLink},
};

const KINDS: [&str; 3] = ["track", "album", "playlist"];
/// Titres montrés sur la page d'un album ou d'une playlist.
const MAX_PUBLIC_TRACKS: usize = 50;
/// Durée maximale d'un lien qui expire (un an).
const MAX_HOURS: i64 = 24 * 365;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me/shares", get(list).post(create))
        .route("/me/shares/{token}", delete(revoke))
        .route("/shares/{token}", get(open))
}

#[derive(Serialize)]
struct ShareOut {
    token: String,
    url: String,
    kind: String,
    source: String,
    id: String,
    title: String,
    subtitle: Option<String>,
    cover_url: Option<String>,
    created_at: String,
    expires_at: Option<String>,
    views: i64,
    active: bool,
}

/// Adresse de la requête (`request.base_url`) : l'en-tête `Host`, et le schéma transmis par le
/// reverse proxy local.
pub(super) fn request_base(h: &HeaderMap) -> String {
    let get = |n: &str| h.get(n).and_then(|v| v.to_str().ok());
    let scheme = get("x-forwarded-proto").and_then(|p| p.split(',').next()).map_or("http", str::trim);
    format!("{scheme}://{}", get("host").unwrap_or(""))
}

fn public_url(s: &AppState, base: &str, token: &str) -> String {
    let base = s.settings.share_base_url.clone().unwrap_or_else(|| base.trim_end_matches('/').to_owned());
    format!("{base}/s/{token}")
}

fn out(s: &AppState, base: &str, l: ShareLink) -> ShareOut {
    ShareOut {
        url: public_url(s, base, &l.token),
        active: l.active(),
        token: l.token,
        kind: l.kind,
        source: l.source,
        id: l.ref_,
        title: l.title,
        subtitle: l.subtitle,
        cover_url: l.cover_url,
        created_at: l.created_at,
        expires_at: l.expires_at,
        views: l.views,
    }
}

async fn list(State(s): State<AppState>, Approved(c): Approved, req: Request) -> Result<Json<Vec<ShareOut>>, ApiError> {
    let base = request_base(req.headers());
    let links = repo::share_list(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    Ok(Json(links.into_iter().map(|l| out(&s, &base, l)).collect()))
}

#[derive(Deserialize)]
struct ShareCreate {
    kind: String,
    #[serde(default = "deezer")]
    source: String,
    id: String,
    expires_in_hours: Option<i64>,
}

fn deezer() -> String {
    "deezer".into()
}

fn shared_error(detail: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, detail)
}

/// Titre, sous-titre et pochette du contenu partagé (vérifie qu'il existe et, pour une playlist,
/// que le compte y a accès).
async fn describe(s: &AppState, c: &crate::auth::Caller, kind: &str, source: &str, id: &str) -> Result<(String, Option<String>, Option<String>), ApiError> {
    let unavailable = |_| shared_error("Contenu introuvable : impossible de le partager.");
    match kind {
        "track" => {
            let t = any_track(s, source, id).await.map_err(unavailable)?;
            Ok((t.title, Some(t.artist), t.cover_url))
        }
        "album" => {
            let a = any_album(s, source, id).await.map_err(unavailable)?;
            Ok((a.title, Some(a.artist), a.cover_url))
        }
        _ => {
            let playlist = match id.bytes().all(|b| b.is_ascii_digit()) && !id.is_empty() {
                true => repo::playlist_by_id(&s.db, id.parse().unwrap_or(-1)).await.map_err(ApiError::internal)?,
                false => None,
            };
            let readable = match &playlist {
                Some(p) if p.user_id == c.user_id => true,
                Some(p) if matches!(p.visibility.as_str(), "friends" | "collaborative") => {
                    crate::social::playlist_owners(s, c.account.as_ref()).await.contains(&p.user_id)
                }
                _ => false,
            };
            let Some(p) = playlist.filter(|_| readable) else {
                return Err(shared_error("Playlist introuvable."));
            };
            let owner = repo::account_by_user_id(&s.db, p.user_id).await.map_err(ApiError::internal)?;
            let by = owner.map(|o| o.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| o.username()));
            let count = format!("{} titre{}", p.track_count, if p.track_count > 1 { "s" } else { "" });
            let subtitle = match by {
                Some(by) => format!("Playlist de {by} · {count}"),
                None => count,
            };
            let cover = p.cover_url.filter(|c| !c.is_empty()).or_else(|| p.covers.first().cloned());
            Ok((p.name, Some(subtitle), cover))
        }
    }
}

fn first_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

async fn create(State(s): State<AppState>, Approved(c): Approved, req: Request) -> Result<Response, ApiError> {
    let base = request_base(req.headers());
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.map_err(ApiError::internal)?;
    let b: ShareCreate = decode_body(&bytes)?;
    check_len("source", &b.source, 0, 20)?;
    check_len("id", &b.id, 1, 200)?;
    if let Some(h) = b.expires_in_hours {
        if h < 1 {
            return Err(invalid(["body", "expires_in_hours"], "greater_than_equal", "Input should be greater than or equal to 1".into(), json!(h), json!({"ge": 1})));
        }
        if h > MAX_HOURS {
            return Err(invalid(["body", "expires_in_hours"], "less_than_equal", format!("Input should be less than or equal to {MAX_HOURS}"), json!(h), json!({"le": MAX_HOURS})));
        }
    }
    if !KINDS.contains(&b.kind.as_str()) {
        return Err(shared_error("On ne partage qu'un titre, un album ou une playlist."));
    }
    let source = if b.kind == "playlist" { "sona".to_owned() } else { b.source.clone() };
    if b.expires_in_hours.is_none() {
        // Le lien permanent déjà créé pour ce contenu : on le redonne plutôt que d'en multiplier.
        if let Some(existing) = repo::share_find_active(&s.db, c.user_id, &b.kind, &source, &b.id).await.map_err(ApiError::internal)? {
            return Ok((StatusCode::CREATED, Json(out(&s, &base, existing))).into_response());
        }
    }
    if b.kind != "playlist" && needs_python(&s, &source) {
        // Source non portée : Python décrit le contenu.
        return Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await);
    }
    let (title, subtitle, cover) = describe(&s, &c, &b.kind, &source, &b.id).await?;
    let now = Utc::now();
    let mut token = [0u8; 16];
    rand::rng().fill_bytes(&mut token);
    let link = ShareLink {
        token: URL_SAFE_NO_PAD.encode(token),
        user_id: c.user_id,
        kind: b.kind,
        source,
        ref_: b.id,
        title: first_chars(&title, 300),
        subtitle: subtitle.filter(|t| !t.is_empty()).map(|t| first_chars(&t, 300)),
        cover_url: cover,
        created_at: now.to_rfc3339_opts(SecondsFormat::Micros, false),
        expires_at: b.expires_in_hours.map(|h| (now + Duration::hours(h)).to_rfc3339_opts(SecondsFormat::Micros, false)),
        revoked: 0,
        views: 0,
    };
    repo::share_create(&s.db, &link).await.map_err(ApiError::internal)?;
    tracing::info!("Lien de partage créé ({} {}:{}) par {}", link.kind, link.source, link.ref_, c.user_id);
    Ok((StatusCode::CREATED, Json(out(&s, &base, link))).into_response())
}

/// Révoque un lien : la page publique dit aussitôt qu'il n'existe plus.
async fn revoke(State(s): State<AppState>, Approved(c): Approved, Path(token): Path<String>) -> Result<StatusCode, ApiError> {
    if repo::share_revoke(&s.db, c.user_id, &token).await.map_err(ApiError::internal)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::new(StatusCode::NOT_FOUND, "Lien introuvable."))
    }
}

#[derive(Serialize)]
struct ShareContentOut {
    kind: String,
    source: String,
    id: String,
    title: String,
    subtitle: Option<String>,
    cover_url: Option<String>,
    tracks: Vec<Track>,
}

/// Titres du contenu partagé (les 50 premiers) ; illisible : liste vide, comme côté Python.
async fn tracks_of(s: &AppState, link: &ShareLink) -> Vec<Track> {
    let found: Result<Vec<Track>, String> = async {
        match link.kind.as_str() {
            "track" => Ok(vec![any_track(s, &link.source, &link.ref_).await.map_err(|e| e.1.to_string())?.into()]),
            "album" => Ok(any_album(s, &link.source, &link.ref_).await.map_err(|e| e.1.to_string())?.tracks.into_iter().map(Into::into).collect()),
            "playlist" => {
                let id: i64 = link.ref_.parse().map_err(|_| "identifiant illisible".to_owned())?;
                Ok(repo::playlist_tracks(&s.db, id).await.map_err(|e| e.to_string())?.into_iter().map(|e| e.track).collect())
            }
            _ => Ok(Vec::new()),
        }
    }
    .await;
    let mut found = found.unwrap_or_else(|e| {
        tracing::info!("Contenu du lien {} indisponible : {e}", first_chars(&link.token, 6));
        Vec::new()
    });
    found.truncate(MAX_PUBLIC_TRACKS);
    found
}

/// « Ouvrir dans Sona » : ce que le lien partage, pour un membre.
async fn open(State(s): State<AppState>, _: Approved, Path(token): Path<String>, req: Request) -> Result<Response, ApiError> {
    let link = if (16..=64).contains(&token.chars().count()) {
        repo::share_get(&s.db, &token).await.map_err(ApiError::internal)?.filter(ShareLink::active)
    } else {
        None
    };
    let Some(link) = link else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Ce lien n'existe pas, a expiré ou a été révoqué."));
    };
    if link.kind != "playlist" && needs_python(&s, &link.source) {
        return Ok(proxy::fallback(State(s), req).await);
    }
    let tracks = tracks_of(&s, &link).await;
    Ok(Json(ShareContentOut {
        kind: link.kind,
        source: link.source,
        id: link.ref_,
        title: link.title,
        subtitle: link.subtitle,
        cover_url: link.cover_url,
        tracks,
    })
    .into_response())
}
