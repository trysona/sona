//! Accueil : mixes « Faits pour toi », titre du jour et mix selon l'humeur/la météo
//! (`app/api/routers/home.py`, `extras.py::mood`, `services/{mixes,discover}.py`).
//!
//! Mixes recalculés une fois par jour et par compte (le « du jour » ne change pas à chaque ouverture), ou à la demande.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use chrono::{Local, NaiveDate, Utc};
use serde_json::{Value, json};

use super::{invalid, parse_bool};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    deezer::artist_key,
    models::{Track, TrackInfo},
    random_py::PyRandom,
    repo::{self, Play},
    search::rank_artists,
    stats::{to_utc_iso, top_artists},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/home/mixes", get(mixes))
}

const WINDOW_DAYS: i64 = 30;
const MIX_SIZE: usize = 50;
const SEED_ARTISTS: usize = 4;
const DISCOVERY_ARTISTS: usize = 12;
const DISCOVERY_TRACKS_PER_ARTIST: usize = 2;

#[derive(Clone)]
pub struct Mix {
    id: &'static str,
    title: String,
    subtitle: String,
    tracks: Vec<TrackInfo>,
}

impl Mix {
    fn covers(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for t in &self.tracks {
            if let Some(c) = t.cover_url.as_deref().filter(|c| !c.is_empty()) {
                if !seen.iter().any(|s| s == c) {
                    seen.push(c.to_owned());
                }
            }
            if seen.len() == 4 {
                break;
            }
        }
        seen
    }

    fn view(&self) -> Value {
        json!({"id": self.id, "title": self.title, "subtitle": self.subtitle, "covers": self.covers(),
               "tracks": self.tracks.iter().cloned().map(Track::from).collect::<Vec<_>>()})
    }
}

/// Un jour de mixes par compte, et un verrou par compte : un seul calcul à la fois.
#[derive(Default)]
pub struct MixCache {
    days: Mutex<HashMap<i64, (NaiveDate, Vec<Mix>)>>,
    locks: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
}

fn track_key(t: &TrackInfo) -> (String, String) {
    (t.title.to_lowercase(), artist_key(&t.artist))
}

fn uid(t: &TrackInfo) -> String {
    format!("{}:{}", t.source, t.source_id)
}

fn dedupe(tracks: Vec<TrackInfo>, limit: usize) -> Vec<TrackInfo> {
    let (mut ids, mut keys, mut kept) = (HashSet::new(), HashSet::new(), Vec::new());
    for t in tracks {
        if ids.contains(&uid(&t)) || keys.contains(&track_key(&t)) {
            continue;
        }
        ids.insert(uid(&t));
        keys.insert(track_key(&t));
        kept.push(t);
        if kept.len() >= limit {
            break;
        }
    }
    kept
}

/// A1 B1 C1 A2 B2 C2… : aucun artiste ne monopolise le début du mix.
fn interleave(groups: &[Vec<TrackInfo>]) -> Vec<TrackInfo> {
    let mut out = Vec::new();
    for i in 0..groups.iter().map(Vec::len).max().unwrap_or(0) {
        out.extend(groups.iter().filter_map(|g| g.get(i)).cloned());
    }
    out
}

/// Titres les plus écoutés (ceux qu'on sait relire : source connue).
fn on_repeat(plays: &[Play], limit: usize) -> Vec<TrackInfo> {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut counts: HashMap<(String, String), (i64, &Play)> = HashMap::new();
    for p in plays {
        let (Some(src), Some(id)) = (p.source.clone().filter(|s| !s.is_empty()), p.source_id.clone().filter(|s| !s.is_empty())) else { continue };
        let e = counts.entry((src.clone(), id.clone())).or_insert_with(|| {
            order.push((src, id));
            (0, p)
        });
        e.0 += 1;
        e.1 = p;
    }
    order.sort_by_key(|k| -counts[k].0);
    order
        .into_iter()
        .filter(|k| counts[k].0 >= 2)
        .take(limit)
        .map(|k| {
            let p = counts[&k].1;
            TrackInfo { release_date: None, popularity: None, source: k.0, source_id: k.1, title: p.title.clone(), artist: p.artist.clone(), album: p.album.clone(), year: None, duration_seconds: p.duration_seconds, cover_url: p.cover_url.clone(), artist_source_id: p.artist_source_id.clone(), album_source_id: p.album_source_id.clone(), preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: Vec::new() }
        })
        .collect()
}

async fn deezer_artist_id(s: &AppState, name: &str, source: Option<&str>, source_id: Option<&str>) -> Option<String> {
    if let (Some("deezer"), Some(id)) = (source, source_id.filter(|i| !i.is_empty())) {
        return Some(id.to_owned());
    }
    let found = s.deezer.search_artists(name, 10).await.ok()?;
    // Homonymes : le plus suivi l'emporte.
    let wanted = artist_key(name);
    rank_artists(name, found).into_iter().find(|a| artist_key(&a.name) == wanted).map(|a| a.source_id)
}

async fn build_mixes(s: &AppState, user_id: i64, today: NaiveDate) -> Result<Vec<Mix>, ApiError> {
    let since = to_utc_iso(&(Utc::now() - chrono::Duration::days(WINDOW_DAYS)));
    let mut plays = repo::plays_between(&s.db, user_id, Some(&since), None).await.map_err(ApiError::internal)?;
    if plays.len() < 5 {
        // Peu d'écoutes récentes : on part de tout l'historique.
        plays = repo::plays_between(&s.db, user_id, None, None).await.map_err(ApiError::internal)?;
    }
    if plays.is_empty() {
        return Ok(vec![]);
    }
    let mut rng = PyRandom::seeded(&format!("{user_id}-{today}"));
    let mut seeds: Vec<(String, String)> = Vec::new();
    for artist in top_artists(&plays, SEED_ARTISTS * 2) {
        if let Some(id) = deezer_artist_id(s, &artist.name, artist.source.as_deref(), artist.source_id.as_deref()).await {
            seeds.push((artist.name, id));
        }
        if seeds.len() >= SEED_ARTISTS {
            break;
        }
    }
    let mut mixes = Vec::new();

    // Mix du jour
    let mut radios = Vec::new();
    for (_, id) in &seeds {
        match s.deezer.artist_radio(id).await {
            Ok(r) => radios.push(r),
            Err(e) => tracing::info!("Radio Deezer de l'artiste {id} indisponible : {e}"),
        }
    }
    let daily = dedupe(interleave(&radios), MIX_SIZE);
    if !daily.is_empty() {
        let names: Vec<&str> = seeds.iter().take(3).map(|(n, _)| n.as_str()).collect();
        mixes.push(Mix { id: "daily", title: "Mix du jour".into(), subtitle: names.join(", ") + if seeds.len() > 3 { " et plus" } else { "" }, tracks: daily });
    }

    // Découvertes : artistes proches, jamais écoutés
    let known: HashSet<String> = repo::plays_first_by_artist(&s.db, user_id).await.map_err(ApiError::internal)?.into_keys().collect();
    let mut new_artists: Vec<crate::models::ArtistInfo> = Vec::new();
    for (_, id) in &seeds {
        let Ok(related) = s.deezer.related_artists_n(id, 15).await else { continue };
        for a in related {
            if known.contains(&a.name.to_lowercase()) || new_artists.iter().any(|n| n.source_id == a.source_id) {
                continue;
            }
            new_artists.push(a);
        }
    }
    rng.shuffle(&mut new_artists);
    let mut groups = Vec::new();
    for a in new_artists.iter().take(DISCOVERY_ARTISTS) {
        if let Ok(top) = s.deezer.top_tracks(&a.source_id, 5).await {
            groups.push(top.into_iter().take(DISCOVERY_TRACKS_PER_ARTIST).collect());
        }
    }
    let discoveries = dedupe(interleave(&groups), MIX_SIZE);
    if !discoveries.is_empty() {
        mixes.push(Mix { id: "discoveries", title: "Découvertes".into(), subtitle: "Des artistes proches de tes favoris, jamais écoutés".into(), tracks: discoveries });
    }

    // En boucle
    let repeat = on_repeat(&plays, MIX_SIZE);
    if repeat.len() >= 5 {
        mixes.push(Mix { id: "repeat", title: "En boucle".into(), subtitle: "Tes titres les plus écoutés ces derniers temps".into(), tracks: repeat });
    }
    Ok(mixes)
}

async fn get_mixes(s: &AppState, user_id: i64, refresh: bool) -> Result<Vec<Mix>, ApiError> {
    let today = Local::now().date_naive();
    let lock = s.mixes.locks.lock().unwrap().entry(user_id).or_default().clone();
    let _guard = lock.lock().await;
    if !refresh {
        if let Some((_, mixes)) = s.mixes.days.lock().unwrap().get(&user_id).filter(|(d, _)| *d == today) {
            return Ok(mixes.clone());
        }
    }
    let built = build_mixes(s, user_id, today).await?;
    s.mixes.days.lock().unwrap().insert(user_id, (today, built.clone()));
    Ok(built)
}

async fn mixes(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<HashMap<String, String>>) -> Result<Json<Vec<Value>>, ApiError> {
    let refresh = match q.get("refresh") {
        None => false,
        Some(raw) => parse_bool(raw).ok_or_else(|| invalid(["query", "refresh"], "bool_parsing", "Input should be a valid boolean, unable to interpret input".into(), json!(raw), Value::Null))?,
    };
    Ok(Json(get_mixes(&s, c.user_id, refresh).await?.iter().map(Mix::view).collect()))
}

// -- Humeur / météo ------------------------------------------------------------

