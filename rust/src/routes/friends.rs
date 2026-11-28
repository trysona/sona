//! Onglet Amis (`app/api/routers/friends.py`) : ce qu'écoutent les autres comptes, leurs goûts comparés aux
//! siens, leurs playlists partagées. « Amis » = tous les comptes acceptés qui partagent leur écoute.
//! Le « Blend » (`/friends/{id}/blend`) reste chez Python : il ne lit aucun état en mémoire.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use chrono::Utc;
use serde::Serialize;

use super::{path_id, playlists::PlaylistOut};
use crate::{
    accounts::Relation,
    social::{self, Permission},
    app::AppState,
    auth::{Account, ApiError, Approved, Caller},
    models::Track,
    repo::{self, Play},
    stats::{self, RankedItem},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/friends", get(list_friends)).route("/friends/{account_id}", get(friend_profile))
}

const TASTE_WINDOW_DAYS: i64 = 90;
const MIN_PLAYS_FOR_TASTE: i64 = 10;
/// Goûts gardés 10 min : l'onglet Amis se rafraîchit toutes les 15 s.
const TASTE_CACHE: Duration = Duration::from_secs(600);

pub type Taste = HashMap<String, i64>;
#[derive(Default)]
pub struct TasteCache(std::sync::Mutex<HashMap<i64, (Instant, Taste)>>);

#[derive(Serialize)]
struct NowPlayingOut {
    track: Track,
    started_at: String,
}

#[derive(Serialize)]
struct FriendPlayOut {
    played_at: String,
    title: String,
    artist: String,
    album: Option<String>,
    cover_url: Option<String>,
    source: Option<String>,
    source_id: Option<String>,
    artist_source_id: Option<String>,
    album_source_id: Option<String>,
    duration_seconds: Option<i64>,
}

impl From<Play> for FriendPlayOut {
    fn from(p: Play) -> Self {
        FriendPlayOut { played_at: p.played_at, title: p.title, artist: p.artist, album: p.album, cover_url: p.cover_url, source: p.source, source_id: p.source_id, artist_source_id: p.artist_source_id, album_source_id: p.album_source_id, duration_seconds: p.duration_seconds }
    }
}

#[derive(Serialize)]
struct FriendRankedOut {
    name: String,
    subtitle: Option<String>,
    plays: i64,
    cover_url: Option<String>,
    source: Option<String>,
    source_id: Option<String>,
}

fn ranked(items: Vec<RankedItem>) -> Vec<FriendRankedOut> {
    items.into_iter().map(|i| FriendRankedOut { name: i.name, subtitle: i.subtitle, plays: i.plays, cover_url: i.cover_url, source: i.source, source_id: i.source_id }).collect()
}

#[derive(Serialize)]
struct FriendOut {
    account_id: i64,
    username: String,
    display_name: Option<String>,
    avatar_url: Option<String>,
    now_playing: Option<NowPlayingOut>,
    last_play: Option<FriendPlayOut>,
    /// Affinité musicale en % (artistes écoutés ces 90 derniers jours), ou `null` si trop peu d'écoutes.
    compatibility: Option<i64>,
}

#[derive(Serialize)]
struct FriendProfileOut {
    #[serde(flatten)]
    friend: FriendOut,
    shared_artists: Vec<String>,
    top_artists: Vec<FriendRankedOut>,
    top_tracks: Vec<FriendRankedOut>,
    recent: Vec<FriendPlayOut>,
    playlists: Vec<PlaylistOut>,
}

pub(super) fn taste_of_plays(plays: &[Play]) -> Taste {
    let mut t = Taste::new();
    for p in plays {
        *t.entry(p.artist.to_lowercase()).or_default() += 1;
    }
    t
}

/// Similarité cosinus des écoutes par artiste, en pourcentage (arrondi au pair le plus proche, comme `round`).
pub(super) fn compatibility(mine: &Taste, theirs: &Taste) -> Option<i64> {
    if mine.values().sum::<i64>() < MIN_PLAYS_FOR_TASTE || theirs.values().sum::<i64>() < MIN_PLAYS_FOR_TASTE {
        return None;
    }
    let dot: i64 = mine.iter().map(|(a, c)| c * theirs.get(a).copied().unwrap_or(0)).sum();
    let norm = (mine.values().map(|c| (c * c) as f64).sum::<f64>()).sqrt() * (theirs.values().map(|c| (c * c) as f64).sum::<f64>()).sqrt();
    (norm != 0.0).then(|| (100.0 * dot as f64 / norm).round_ties_even() as i64)
}

async fn recent_plays(s: &AppState, user_id: i64, days: i64) -> Result<Vec<Play>, ApiError> {
    let start = stats::to_utc_iso(&(Utc::now() - chrono::Duration::days(days)));
    repo::plays_between(&s.db, user_id, Some(&start), None).await.map_err(ApiError::internal)
}

async fn taste_of(s: &AppState, user_id: i64) -> Result<Taste, ApiError> {
    if let Some((until, t)) = s.tastes.0.lock().unwrap().get(&user_id).filter(|(until, _)| *until > Instant::now()) {
        let _ = until;
        return Ok(t.clone());
    }
    let taste = taste_of_plays(&recent_plays(s, user_id, TASTE_WINDOW_DAYS).await?);
    s.tastes.0.lock().unwrap().insert(user_id, (Instant::now() + TASTE_CACHE, taste.clone()));
    Ok(taste)
}

/// Amis acceptés, visibles, avec ce que chacun autorise.
pub(super) async fn friends(s: &AppState, c: &Caller) -> Vec<(Account, Relation)> {
    social::circle(s, c.account.as_ref(), Permission::Profile).await
}

async fn friend_out(s: &AppState, friend: &Account, rel: &Relation, mine: &Taste, their_plays: Option<&[Play]>) -> Result<FriendOut, ApiError> {
    let playing = rel.presence.then(|| s.presence.get(friend.user_id)).flatten();
    let last = match rel.history {
        true => repo::plays_recent(&s.db, friend.user_id, 1).await.map_err(ApiError::internal)?.into_iter().next(),
        false => None,
    };
    let theirs = match their_plays {
        _ if !rel.stats => Taste::default(),
        Some(p) => taste_of_plays(p),
        None => taste_of(s, friend.user_id).await?,
    };
    Ok(FriendOut {
        account_id: friend.id,
        username: friend.username(),
        display_name: friend.display_name.clone(),
        avatar_url: friend.avatar_url.clone(),
        now_playing: playing.map(|p| NowPlayingOut { started_at: stats::to_utc_iso(&p.started_at), track: p.track.into() }),
        last_play: last.map(Into::into),
        compatibility: compatibility(mine, &theirs),
    })
}

async fn list_friends(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<FriendOut>>, ApiError> {
    let mine = taste_of(&s, c.user_id).await?;
    let mut out = Vec::new();
    for (f, rel) in friends(&s, &c).await {
        out.push(friend_out(&s, &f, &rel, &mine, None).await?);
    }
    // En train d'écouter d'abord, puis par écoute la plus récente (tris stables).
    out.sort_by(|a, b| b.last_play.as_ref().map(|p| p.played_at.as_str()).unwrap_or("").cmp(a.last_play.as_ref().map(|p| p.played_at.as_str()).unwrap_or("")));
    out.sort_by_key(|f| f.now_playing.is_none());
    Ok(Json(out))
}

async fn friend_profile(State(s): State<AppState>, Approved(c): Approved, Path(account_id): Path<String>) -> Result<Json<FriendProfileOut>, ApiError> {
    let account_id = path_id(&account_id, "account_id")?;
    let Some((friend, rel)) = friends(&s, &c).await.into_iter().find(|(f, _)| f.id == account_id) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Profil introuvable ou privé."));
    };
    let my_plays = recent_plays(&s, c.user_id, TASTE_WINDOW_DAYS).await?;
    let their_plays = if rel.stats { recent_plays(&s, friend.user_id, TASTE_WINDOW_DAYS).await? } else { Vec::new() };
    let my_top: std::collections::HashSet<String> = stats::top_artists(&my_plays, 50).into_iter().map(|a| a.name.to_lowercase()).collect();
    let shared: Vec<String> = stats::top_artists(&their_plays, 50).into_iter().filter(|a| my_top.contains(&a.name.to_lowercase())).map(|a| a.name).take(12).collect();
    let month = if rel.stats { recent_plays(&s, friend.user_id, 30).await? } else { Vec::new() };
    let playlists = match rel.playlists {
        true => repo::playlists_shared_by(&s.db, friend.user_id).await.map_err(ApiError::internal)?,
        false => Vec::new(),
    };
    let recent = match rel.history {
        true => repo::plays_recent(&s.db, friend.user_id, 20).await.map_err(ApiError::internal)?,
        false => Vec::new(),
    };
    let owner = friend.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| friend.username());
    let out = friend_out(&s, &friend, &rel, &taste_of_plays(&my_plays), Some(&their_plays)).await?;
    Ok(Json(FriendProfileOut {
        friend: out,
        shared_artists: shared,
        top_artists: ranked(stats::top_artists(&month, 10)),
        top_tracks: ranked(stats::top_tracks(&month, 10)),
        recent: recent.into_iter().map(Into::into).collect(),
        playlists: playlists.into_iter().map(|p| PlaylistOut::new(p, c.user_id, Some(owner.clone()))).collect(),
    }))
}
