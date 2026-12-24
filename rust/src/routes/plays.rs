//! Écoutes, « en train d'écouter » et stats (`app/api/routers/stats.py`). La présence vit en mémoire
//! (`presence.rs`) et est lue par `/friends`, `/p/{token}/now` et `/stats/live` : ces routes vont ensemble.
//! L'import de l'historique Last.fm est dans `lastfm_import.rs`.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Query, RawQuery, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ApiJson, body_error, int_param};
use crate::{
    app::AppState,
    artist_photos,
    auth::{ApiError, Approved},
    models::TrackInfo,
    repo::{self, Play},
    stats,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/plays", post(add_plays))
        .route("/plays/now", post(now_playing))
        .route("/plays/now", delete(stop_playing))
        .route("/plays/recent", get(recent))
        .route("/stats/live", get(live))
        .route("/stats", get(get_stats))
        .route("/stats/sonadump", get(get_sonadump))
        .route("/stats/recap", get(get_recap))
}

/// Compte Sona : Last.fm passe par le service de comptes (clé chiffrée, file et réessais chez lui).
fn sona_link(s: &AppState, account: Option<&crate::auth::Account>) -> Option<(String, std::sync::Arc<crate::accounts::SonaAccounts>)> {
    Some((account?.supabase_uid.clone()?, s.accounts.clone()?))
}

/// (pseudo Last.fm, relié, scrobbling actif). Compte Sona : la liaison est chez le service de comptes, et son nom interne
/// `sb:<uuid>` n'est pas un pseudo. Ancien jeton unique : `LASTFM_USER`.
async fn lastfm_link(s: &AppState, account: Option<&crate::auth::Account>) -> (Option<String>, bool, bool) {
    let Some(a) = account else { return (s.settings.lastfm_user.clone(), false, false) };
    let own = Some(a.lastfm_username.clone()).filter(|u| !u.starts_with("sb:"));
    if let Some((uid, accounts)) = sona_link(s, account) {
        return match accounts.lastfm_link(&uid).await {
            (Some(username), scrobbling) => (Some(username), true, scrobbling),
            _ => (own, false, false),
        };
    }
    (own, a.lastfm_session_key.as_deref().is_some_and(|k| !k.is_empty()), a.scrobble_to_lastfm && s.lastfm.is_some())
}

#[derive(Deserialize)]
struct PlayIn {
    title: String,
    artist: String,
    album: Option<String>,
    source: Option<String>,
    source_id: Option<String>,
    artist_source_id: Option<String>,
    album_source_id: Option<String>,
    cover_url: Option<String>,
    duration_seconds: Option<i64>,
    listened_seconds: Option<i64>,
    played_at: Option<String>,
    lat: Option<serde_json::Number>,
    lon: Option<serde_json::Number>,
}

#[derive(Deserialize)]
struct PlaysIn {
    plays: Vec<PlayIn>,
}

#[derive(Deserialize)]
struct NowPlayingIn {
    title: String,
    artist: String,
    album: Option<String>,
    duration_seconds: Option<i64>,
    source: Option<String>,
    source_id: Option<String>,
    cover_url: Option<String>,
    artist_source_id: Option<String>,
    album_source_id: Option<String>,
    position_seconds: Option<serde_json::Number>,
}

/// 422 pydantic sur un champ du corps (`loc` = chemin complet).
fn field_error(loc: Vec<Value>, kind: &str, msg: String, input: Value, ctx: Value) -> ApiError {
    body_error(loc, kind, msg, input, ctx)
}

fn too_short(loc: Vec<Value>, input: &str) -> ApiError {
    field_error(loc, "string_too_short", "String should have at least 1 character".into(), json!(input), json!({ "min_length": 1 }))
}

fn at_least_zero(loc: Vec<Value>, input: Value) -> ApiError {
    field_error(loc, "greater_than_equal", "Input should be greater than or equal to 0".into(), input, json!({ "ge": 0 }))
}

fn check_play_fields(prefix: &[Value], title: &str, artist: &str, duration: Option<i64>, extra: &[(&str, Option<i64>)]) -> Result<(), ApiError> {
    let loc = |f: &str| {
        let mut l = prefix.to_vec();
        l.push(json!(f));
        l
    };
    if title.is_empty() {
        return Err(too_short(loc("title"), title));
    }
    if artist.is_empty() {
        return Err(too_short(loc("artist"), artist));
    }
    if let Some(d) = duration.filter(|d| *d < 0) {
        return Err(at_least_zero(loc("duration_seconds"), json!(d)));
    }
    for (name, v) in extra {
        if let Some(v) = v.filter(|v| *v < 0) {
            return Err(at_least_zero(loc(name), json!(v)));
        }
    }
    Ok(())
}

/// `datetime` pydantic (le cas courant : ISO 8601, avec ou sans fuseau).
fn parse_played_at(raw: &str) -> Option<DateTime<Utc>> {
    let v = raw.trim().replace(' ', "T").replace('Z', "+00:00");
    DateTime::parse_from_rfc3339(&v)
        .map(|d| d.with_timezone(&Utc))
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(&v, "%Y-%m-%dT%H:%M:%S%.f").map(|n| n.and_utc()))
        .ok()
}

/// `round(x, 2)` de Python : arrondi exact de la valeur binaire.
fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty())
}

async fn add_plays(State(s): State<AppState>, Approved(c): Approved, ApiJson(body): ApiJson<PlaysIn>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let mut plays = Vec::with_capacity(body.plays.len());
    for (i, p) in body.plays.into_iter().enumerate() {
        let prefix = vec![json!("body"), json!("plays"), json!(i)];
        check_play_fields(&prefix, &p.title, &p.artist, p.duration_seconds, &[("listened_seconds", p.listened_seconds)])?;
        for (name, v, bound) in [("lat", p.lat.as_ref(), 90), ("lon", p.lon.as_ref(), 180)] {
            if let Some(n) = v {
                let (x, mut loc) = (n.as_f64().unwrap_or(0.0), prefix.clone());
                loc.push(json!(name));
                if x < -f64::from(bound) {
                    return Err(field_error(loc, "greater_than_equal", format!("Input should be greater than or equal to -{bound}"), json!(n), json!({ "ge": -f64::from(bound) })));
                }
                if x > f64::from(bound) {
                    return Err(field_error(loc, "less_than_equal", format!("Input should be less than or equal to {bound}"), json!(n), json!({ "le": f64::from(bound) })));
                }
            }
        }
        let played_at = match p.played_at.as_deref() {
            None => Utc::now(),
            Some(raw) => parse_played_at(raw).ok_or_else(|| {
                let mut loc = prefix.clone();
                loc.push(json!("played_at"));
                {
                    // Texte de pydantic/speedate pour le cas courant (ce n'est pas une date).
                    let reason = if raw.chars().take(4).all(|c| c.is_ascii_digit()) && raw.chars().count() >= 4 { "invalid datetime separator, expected `T`, `t`, `_` or space" } else { "invalid character in year" };
                    field_error(loc, "datetime_from_date_parsing", format!("Input should be a valid datetime or date, {reason}"), json!(raw), json!({ "error": reason }))
                }
            })?,
        };
        plays.push(Play {
            played_at: stats::to_utc_iso(&played_at),
            title: p.title.trim().to_owned(),
            artist: p.artist.trim().to_owned(),
            album: clean(p.album),
            source: p.source,
            source_id: p.source_id,
            artist_source_id: p.artist_source_id,
            album_source_id: p.album_source_id,
            cover_url: p.cover_url,
            duration_seconds: p.duration_seconds,
            listened_seconds: p.listened_seconds,
            origin: "sona".into(),
            lat: p.lat.as_ref().and_then(|n| n.as_f64()).map(round2),
            lon: p.lon.as_ref().and_then(|n| n.as_f64()).map(round2),
        });
    }
    let mut added = repo::plays_add(&s.db, c.user_id, &plays).await.map_err(ApiError::internal)?;
    let count = added.len();
    // Un artiste privé ne part jamais vers Last.fm : le profil y est public.
    let hidden = crate::privacy::Hidden::load(&s.db).await.map_err(ApiError::internal)?;
    added.retain(|p| !hidden.has(p.source.as_deref(), p.source_id.as_deref(), &p.artist));
    // Aussi sur le profil Last.fm : en arrière-plan, un Last.fm lent ou en panne ne retarde pas l'app.
    if let Some((uid, accounts)) = sona_link(&s, c.account.as_ref()) {
        tokio::spawn(async move {
            for p in added {
                let at = stats::parse_iso(&p.played_at).timestamp();
                accounts.scrobble(&uid, "scrobble", &p.artist, &p.title, p.album.as_deref(), p.duration_seconds, at).await;
            }
        });
    } else if let (Some(account), Some(lastfm)) = (c.account.as_ref(), s.lastfm.clone()) {
        if !added.is_empty() && account.scrobble_to_lastfm {
            if let Some(key) = account.lastfm_session_key.clone() {
                let (state, user_id) = (s.clone(), c.user_id);
                tokio::spawn(async move {
                    let result = lastfm.scrobble(&key, &added).await;
                    let mut all = state.lastfm_sync.lock().unwrap();
                    let sync = all.entry(user_id).or_default();
                    match result {
                        Ok(()) => {
                            sync.scrobbled_at = Some(now_iso());
                            sync.scrobbled_count += added.len() as i64;
                            sync.last_title = added.last().map(|p| p.title.clone());
                            sync.error = None;
                        }
                        Err(e) => {
                            tracing::info!("Scrobbling Last.fm impossible : {e}");
                            sync.error = Some(e.to_string());
                            sync.error_at = Some(now_iso());
                        }
                    }
                });
            }
        }
    }
    Ok((StatusCode::CREATED, Json(json!({ "added": count }))))
}

fn now_iso() -> String {
    stats::to_utc_iso(&Utc::now())
}

/// Derniers échanges avec Last.fm pour un compte : l'onglet Stats les montre.
#[derive(Default, Clone)]
pub struct LastfmSync {
    now_playing_at: Option<String>,
    now_playing_title: Option<String>,
    scrobbled_at: Option<String>,
    scrobbled_count: i64,
    last_title: Option<String>,
    error: Option<String>,
    error_at: Option<String>,
}

async fn now_playing(State(s): State<AppState>, Approved(c): Approved, ApiJson(p): ApiJson<NowPlayingIn>) -> Result<StatusCode, ApiError> {
    let loc = vec![json!("body")];
    check_play_fields(&loc, &p.title, &p.artist, p.duration_seconds, &[])?;
    if let Some(pos) = p.position_seconds.as_ref().filter(|v| v.as_f64().is_some_and(|x| x < 0.0)) {
        return Err(field_error(vec![json!("body"), json!("position_seconds")], "greater_than_equal", "Input should be greater than or equal to 0".into(), json!(pos), json!({ "ge": 0.0 })));
    }
    let (title, artist) = (p.title.trim().to_owned(), p.artist.trim().to_owned());
    if c.account.as_ref().is_none_or(|a| a.share_listening) {
        s.presence.set_playing(
            c.user_id,
            TrackInfo { release_date: None, popularity: None,
                source: p.source.clone().unwrap_or_default(),
                source_id: p.source_id.clone().unwrap_or_default(),
                title: title.clone(),
                artist: artist.clone(),
                album: p.album.clone(),
                year: None,
                duration_seconds: p.duration_seconds,
                cover_url: p.cover_url.clone(),
                artist_source_id: p.artist_source_id.clone(),
                album_source_id: p.album_source_id.clone(),
                preview_url: None,
                isrc: None,
                bpm: None,
                disc_number: None,
                track_number: None,
                artists: Vec::new(),
            },
            p.position_seconds.as_ref().and_then(|n| n.as_f64()).unwrap_or(0.0),
        );
    }
    if crate::privacy::Hidden::load(&s.db).await.map_err(ApiError::internal)?.has(p.source.as_deref(), p.source_id.as_deref(), &artist) {
        return Ok(StatusCode::NO_CONTENT);
    }
    if let Some((uid, accounts)) = sona_link(&s, c.account.as_ref()) {
        tokio::spawn(async move { accounts.scrobble(&uid, "now_playing", &artist, &title, p.album.as_deref(), p.duration_seconds, Utc::now().timestamp()).await });
    } else if let (Some(account), Some(lastfm)) = (c.account.as_ref(), s.lastfm.clone()) {
        if let (true, Some(key)) = (account.scrobble_to_lastfm, account.lastfm_session_key.clone()) {
            let (state, user_id) = (s.clone(), c.user_id);
            tokio::spawn(async move {
                let result = lastfm.update_now_playing(&key, &title, &artist, p.album.as_deref(), p.duration_seconds).await;
                let mut all = state.lastfm_sync.lock().unwrap();
                let sync = all.entry(user_id).or_default();
                match result {
                    Ok(()) => (sync.now_playing_at, sync.now_playing_title) = (Some(now_iso()), Some(title)),
                    Err(e) => {
                        tracing::info!("« En train d'écouter » Last.fm impossible : {e}");
                        sync.error = Some(e.to_string());
                        sync.error_at = Some(now_iso());
                    }
                }
            });
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn stop_playing(State(s): State<AppState>, Approved(c): Approved) -> StatusCode {
    s.presence.clear(c.user_id);
    StatusCode::NO_CONTENT
}

#[derive(Serialize)]
struct PlayOut {
    played_at: String,
    title: String,
    artist: String,
    album: Option<String>,
    source: Option<String>,
    source_id: Option<String>,
    artist_source_id: Option<String>,
    album_source_id: Option<String>,
    cover_url: Option<String>,
    duration_seconds: Option<i64>,
    origin: String,
}

impl From<Play> for PlayOut {
    fn from(p: Play) -> Self {
        PlayOut { played_at: p.played_at, title: p.title, artist: p.artist, album: p.album, source: p.source, source_id: p.source_id, artist_source_id: p.artist_source_id, album_source_id: p.album_source_id, cover_url: p.cover_url, duration_seconds: p.duration_seconds, origin: p.origin }
    }
}

async fn recent(State(s): State<AppState>, Approved(c): Approved, RawQuery(q): RawQuery) -> Result<Json<Vec<PlayOut>>, ApiError> {
    let limit = int_param(q.as_deref(), "limit", 50, 1, Some(200))?;
    Ok(Json(repo::plays_recent(&s.db, c.user_id, limit).await.map_err(ApiError::internal)?.into_iter().map(Into::into).collect()))
}

async fn live(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let zone = stats::resolve_tz(q.get("tz").map(String::as_str));
    let now = Utc::now().with_timezone(&zone);
    let midnight = now.date_naive().and_hms_opt(0, 0, 0).expect("minuit");
    let start = chrono::TimeZone::from_local_datetime(&zone, &midnight).earliest().unwrap_or(now);
    let today = repo::plays_between(&s.db, c.user_id, Some(&stats::to_utc_iso(&start)), None).await.map_err(ApiError::internal)?;
    let recent = repo::plays_recent(&s.db, c.user_id, 8).await.map_err(ApiError::internal)?;
    let playing = s.presence.get(c.user_id);
    let sync = s.lastfm_sync.lock().unwrap().get(&c.user_id).cloned().unwrap_or_default();
    let account = c.account.as_ref();
    let (username, connected, enabled) = lastfm_link(&s, account).await;
    Ok(Json(json!({
        "now_playing": playing.map(|p| json!({"title": p.track.title, "artist": p.track.artist, "cover_url": p.track.cover_url, "started_at": stats::to_utc_iso(&p.started_at)})),
        "today_plays": today.len(),
        "today_minutes": today.iter().map(stats::seconds_of).sum::<i64>() / 60,
        "recent": recent.into_iter().map(PlayOut::from).collect::<Vec<_>>(),
        "lastfm": {
            "connected": connected,
            "enabled": enabled,
            "username": username,
            "now_playing_at": sync.now_playing_at,
            "now_playing_title": sync.now_playing_title,
            "scrobbled_at": sync.scrobbled_at,
            "scrobbled_count": sync.scrobbled_count,
            "last_title": sync.last_title,
            "error": sync.error,
            "error_at": sync.error_at,
        },
    })))
}

async fn get_stats(State(s): State<AppState>, Approved(c): Approved, RawQuery(raw): RawQuery, Query(q): Query<HashMap<String, String>>) -> Result<Json<stats::StatsReport>, ApiError> {
    let period = q.get("period").map_or("week", String::as_str);
    let offset = int_param(raw.as_deref(), "offset", 0, -600, Some(0))?;
    if !stats::PERIODS.contains(&period) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Période inconnue : {period}")));
    }
    let mut report = stats::compute(&s.db, c.user_id, period, offset, q.get("tz").map(String::as_str), None).await.map_err(ApiError::internal)?;
    artist_photos::fix(&s, &mut report.top_artists, 12).await;
    artist_photos::fix(&s, &mut report.discoveries, 6).await;
    Ok(Json(report))
}

/// Le Sonadump est-il consultable, et avec quel `offset` demander le récap de l'année.
async fn get_sonadump(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    use chrono::Datelike;
    let today = chrono::Utc::now().with_timezone(&crate::stats::resolve_tz(q.get("tz").map(String::as_str))).date_naive();
    let offset = crate::sonadump::EDITION_YEAR - today.year();
    let available = offset < 0 || crate::sonadump::is_open(s.settings.sonadump_open_from, today, c.is_admin);
    Json(serde_json::json!({"available": available, "name": crate::sonadump::EDITION_NAME, "year": crate::sonadump::EDITION_YEAR, "offset": offset.min(0)}))
}

/// Récap en story : le récap d'une période sort quand elle est finie.
async fn get_recap(State(s): State<AppState>, Approved(c): Approved, RawQuery(raw): RawQuery, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let period = q.get("period").map_or("month", String::as_str);
    let offset = int_param(raw.as_deref(), "offset", 0, -600, Some(0))?;
    if !["week", "month", "year"].contains(&period) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Période inconnue : {period}")));
    }
    // Le Sonadump de l'année en cours sort en décembre (les admins le voient avant).
    let today = chrono::Utc::now().with_timezone(&crate::stats::resolve_tz(q.get("tz").map(String::as_str))).date_naive();
    let early = period == "year" && crate::sonadump::is_open(s.settings.sonadump_open_from, today, c.is_admin);
    if offset >= 0 && !early {
        return Err(ApiError::new(StatusCode::CONFLICT, &crate::recap::available_message(period)));
    }
    Ok(Json(crate::recap::compute(&s, c.user_id, c.account.as_ref(), period, offset, q.get("tz").map(String::as_str), None).await.map_err(ApiError::internal)?))
}
