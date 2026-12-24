use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Path, RawQuery, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

use super::{
    Page,
    catalog::{album_info, artist_info, provider, src, track_info},
    decode_body, int_param,
    share::request_base,
};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    proxy,
    repo::{self, LibraryItem, NewItem, VALID_KINDS},
};

// `/library/lastfm-loved/import` : voir `lastfm_import.rs`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/library/{kind}", get(list).post(add))
        .route("/library/{kind}/{source}/{source_id}", delete(remove))
}

fn check_kind(kind: &str) -> Result<(), ApiError> {
    if VALID_KINDS.contains(&kind) {
        return Ok(());
    }
    Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Type inconnu : {kind} (attendu : ('track', 'album', 'artist'))")))
}

async fn list(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path(kind): Path<String>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
) -> Result<Json<Page<Value>>, ApiError> {
    check_kind(&kind)?;
    let offset = int_param(q.as_deref(), "offset", 0, 0, None)?;
    let limit = int_param(q.as_deref(), "limit", 20, 1, Some(500))?;
    let (items, total) = repo::library_list(&s.db, c.user_id, &kind, offset, limit).await.map_err(ApiError::internal)?;
    Ok(Json(Page { total, items: with_exclusives(&s, &headers, items).await? }))
}

/// Un exclu garde sa fiche complète (étiquette, qualité, pochette du jour), comme dans une playlist.
async fn with_exclusives(s: &AppState, headers: &HeaderMap, items: Vec<LibraryItem>) -> Result<Vec<Value>, ApiError> {
    let ids: HashSet<String> = items.iter().filter(|i| i.source == "exclusive").map(|i| i.source_id.clone()).collect();
    let known = super::exclusives::tracks_by_id(s, &request_base(headers), &ids).await?;
    items
        .into_iter()
        .map(|i| {
            let fresh = known.get(&i.source_id).filter(|_| i.source == "exclusive").map(serde_json::to_value).transpose()?;
            let mut out = serde_json::to_value(i)?;
            if let Some(track) = fresh.filter(|_| out["kind"] == "track") {
                out["title"] = track["title"].clone();
                out["cover_url"] = track["cover_url"].clone();
                out["track"] = track;
            }
            Ok(out)
        })
        .collect::<Result<_, serde_json::Error>>()
        .map_err(ApiError::internal)
}

/// Clé Last.fm du compte, si les titres aimés doivent y être reportés (même réglage que le scrobbling).
fn lastfm_session(s: &AppState, c: &crate::auth::Caller) -> Option<String> {
    let a = c.account.as_ref()?;
    s.lastfm.as_ref()?;
    a.scrobble_to_lastfm.then(|| a.lastfm_session_key.clone()).flatten().filter(|k| !k.is_empty())
}

/// ♥ sur Last.fm en arrière-plan : un échec est seulement journalisé.
fn sync_love(s: &AppState, session_key: String, title: String, artist: String, loved: bool) {
    let Some(lastfm) = s.lastfm.clone() else { return };
    tokio::spawn(async move {
        if let Err(e) = lastfm.love(&session_key, &title, &artist, loved).await {
            tracing::info!("♥ Last.fm impossible pour « {title} » : {e}");
        }
    });
}

#[derive(Deserialize)]
struct AddBody {
    source: String,
    source_id: String,
}

/// Titre, playlist ou artiste d'une plateforme de vidéo / de sons, comme `lookup` côté Python ; `None` : pas de ce ressort.
async fn video_item(s: &AppState, kind: &str, source: &str, id: &str) -> Result<Option<NewItem>, ApiError> {
    Ok(match (kind, source, &s.playback.ytdlp) {
        ("track", "youtube", Some(y)) => Some(NewItem::Track(crate::media::youtube_video_info(y, id).await.map_err(provider)?)),
        ("track", "soundcloud", _) => Some(NewItem::Track(s.playback.soundcloud.track(id).await.map_err(provider)?)),
        ("album", "youtube", Some(y)) => Some(NewItem::Album(crate::media::youtube_playlist_info(y, id).await.map_err(provider)?)),
        ("artist", "youtube", _) => {
            let page = s.playback.ytmusic.artist(id).await.map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "Artiste YouTube Music introuvable."))?;
            Some(NewItem::Artist(crate::models::ArtistInfo { source: "youtube".into(), source_id: id.to_owned(), name: page.name, picture_url: page.picture_url, fans: None }))
        }
        _ => None,
    })
}

async fn add(State(s): State<AppState>, Approved(c): Approved, Path(kind): Path<String>, req: Request) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.map_err(ApiError::internal)?;
    let b: AddBody = decode_body(&bytes)?;
    check_kind(&kind)?;
    let item = match video_item(&s, &kind, &b.source, &b.source_id).await? {
        Some(item) => item,
        None if kind == "track" && b.source == "exclusive" => {
            NewItem::Track(super::exclusives::api_track(&s, &parts.headers, &b.source_id).await?.into())
        }
        None => {
            let Some(v) = src(&s, &b.source) else {
                return Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await);
            };
            match kind.as_str() {
                "track" => NewItem::Track(track_info(&s, v, &b.source_id).await?),
                "album" => NewItem::Album(album_info(&s, v, &b.source_id).await?),
                _ => NewItem::Artist(artist_info(&s, v, &b.source_id).await?),
            }
        }
    };
    let love = match &item {
        NewItem::Track(t) => Some((t.title.clone(), t.artist.clone())),
        _ => None,
    };
    let added = repo::library_add(&s.db, c.user_id, &kind, &item).await.map_err(ApiError::internal)?;
    if let (true, Some((title, artist)), Some(key)) = (added, love, lastfm_session(&s, &c)) {
        // Titre ajouté = titre aimé ♥ sur Last.fm.
        sync_love(&s, key, title, artist, true);
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn remove(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path((kind, source, source_id)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    check_kind(&kind)?;
    let item = repo::library_get(&s.db, c.user_id, &kind, &source, &source_id).await.map_err(ApiError::internal)?;
    repo::library_remove(&s.db, c.user_id, &kind, &source, &source_id).await.map_err(ApiError::internal)?;
    if let (Some(item), "track", Some(key)) = (item, kind.as_str(), lastfm_session(&s, &c)) {
        // Le sous-titre d'un titre vaut « Artiste • Album ».
        let artist = item.subtitle().unwrap_or("").split(" • ").next().unwrap_or("").trim().to_owned();
        if !artist.is_empty() {
            sync_love(&s, key, item.title().to_owned(), artist, false);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}
