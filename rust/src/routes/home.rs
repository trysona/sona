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
    extract::{Query, RawQuery, State},
    routing::get,
};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;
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
    stats::{self, to_utc_iso, top_artists},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/home/mixes", get(mixes)).route("/home/daily", get(daily)).route("/home/mood", get(mood))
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
            TrackInfo { source: k.0, source_id: k.1, title: p.title.clone(), artist: p.artist.clone(), album: p.album.clone(), year: None, duration_seconds: p.duration_seconds, cover_url: p.cover_url.clone(), artist_source_id: p.artist_source_id.clone(), album_source_id: p.album_source_id.clone(), preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: Vec::new() }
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

/// Titre du jour : une découverte d'après tes goûts, sinon ton mix du jour ; le même toute la journée.
async fn daily(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Value>, ApiError> {
    let mixes = get_mixes(&s, c.user_id, false).await?;
    for (id, reason) in [("discoveries", "Un artiste proche de tes favoris, que tu n'as jamais écouté"), ("daily", "D'après tes artistes du moment")] {
        if let Some(mix) = mixes.iter().find(|m| m.id == id && !m.tracks.is_empty()) {
            let mut rng = PyRandom::seeded(&format!("{}-{}-titre", c.user_id, Local::now().date_naive()));
            let pick = rng.choice(&mix.tracks).cloned().expect("mix non vide");
            return Ok(Json(json!({"track": Track::from(pick), "reason": reason})));
        }
    }
    Ok(Json(json!({"track": null, "reason": "Écoute un peu de musique : ton titre du jour arrivera vite."})))
}

// -- Humeur / météo ------------------------------------------------------------

const MOODS: [(&str, &str, &str, &str, [&str; 3]); 8] = [
    ("pluie", "Jour de pluie", "🌧️", "Du doux pour regarder la pluie tomber", ["38435", "39051", "39031"]),
    ("neige", "Il neige", "❄️", "Au chaud, avec un plaid", ["39031", "38435", "39101"]),
    ("nuit", "Nuit", "🌙", "Pour les heures calmes", ["42924", "36891", "38225"]),
    ("soiree", "Soirée", "🎉", "Vendredi, samedi : on monte le son", ["37151", "30951", "648"]),
    ("matin", "Bon réveil", "☀️", "De quoi bien commencer la journée", ["31061", "39604", "38435"]),
    ("soleil", "Grand soleil", "😎", "Ça sent l'été", ["30941", "36791", "37151"]),
    ("gris", "Ciel gris", "☁️", "Indé et mélancolie légère", ["30771", "30781", "39051"]),
    ("journee", "Pour ta journée", "🎧", "Ce qui donne de l'élan", ["44784", "37151", "31061"]),
];

fn weather_label(code: Option<i64>) -> Option<&'static str> {
    Some(match code? {
        0 | 1 => "Ensoleillé",
        2 => "Éclaircies",
        3 | 45 | 48 => "Couvert",
        51..=67 | 80..=82 => "Pluie",
        71..=77 | 85 | 86 => "Neige",
        c if c >= 95 => "Orage",
        _ => return None,
    })
}

/// L'humeur du moment, d'après l'heure, le jour et (si connue) la météo.
fn pick_mood(now: DateTime<Tz>, code: Option<i64>, temperature: Option<f64>, is_day: bool) -> &'static str {
    let (hour, weekday) = (now.hour(), now.weekday().num_days_from_monday());
    if hour >= 23 || hour < 5 {
        return "nuit";
    }
    if matches!(weekday, 4 | 5) && hour >= 19 {
        return "soiree";
    }
    if let Some(code) = code {
        if matches!(code, 51..=67 | 80..=82) || code >= 95 {
            return "pluie";
        }
        if matches!(code, 71..=77 | 85 | 86) {
            return "neige";
        }
        if matches!(code, 0..=2) && is_day && temperature.unwrap_or(0.0) >= 20.0 {
            return "soleil";
        }
        if matches!(code, 3 | 45 | 48) {
            return "gris";
        }
    }
    if (5..10).contains(&hour) { "matin" } else { "journee" }
}

/// Météo du moment (Open-Meteo : gratuit, sans clé ; la position n'est pas gardée).
async fn fetch_weather(s: &AppState, lat: f64, lon: f64) -> Option<Value> {
    let round2 = |x: f64| format!("{x:.2}").parse::<f64>().unwrap_or(x);
    let resp = s.http.get("https://api.open-meteo.com/v1/forecast").query(&[("latitude", round2(lat).to_string()), ("longitude", round2(lon).to_string()), ("current", "temperature_2m,weather_code,is_day".to_owned())]).timeout(std::time::Duration::from_secs(4)).send().await.ok()?.error_for_status().ok()?;
    let body: Value = resp.json().await.ok()?;
    let cur = body.get("current").filter(|c| c.is_object()).cloned().unwrap_or(Value::Null);
    let code = cur.get("weather_code").and_then(Value::as_i64);
    let is_day = cur.get("is_day").map_or(true, |v| v.as_i64().map_or(v.as_bool().unwrap_or(true), |n| n != 0));
    Some(json!({"code": cur.get("weather_code").cloned().unwrap_or(Value::Null), "temperature": cur.get("temperature_2m").cloned().unwrap_or(Value::Null), "is_day": is_day, "label": weather_label(code)}))
}

fn float_in(raw: Option<&str>, name: &str, bound: f64) -> Result<Option<f64>, ApiError> {
    let Some(v) = raw.unwrap_or("").split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=')) else { return Ok(None) };
    let n: f64 = v.parse().map_err(|_| invalid(["query", name], "float_parsing", "Input should be a valid number, unable to parse string as a number".into(), json!(v), Value::Null))?;
    if n < -bound {
        return Err(invalid(["query", name], "greater_than_equal", format!("Input should be greater than or equal to -{}", bound as i64), json!(v), json!({ "ge": -bound })));
    }
    if n > bound {
        return Err(invalid(["query", name], "less_than_equal", format!("Input should be less than or equal to {}", bound as i64), json!(v), json!({ "le": bound })));
    }
    Ok(Some(n))
}

/// Mix « selon la météo » : l'humeur du moment (heure, jour, météo si la position est donnée).
async fn mood(State(s): State<AppState>, _: Approved, RawQuery(raw): RawQuery, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let lat = float_in(raw.as_deref(), "lat", 90.0)?;
    let lon = float_in(raw.as_deref(), "lon", 180.0)?;
    let tz = stats::resolve_tz(q.get("tz").map(String::as_str));
    let now = Utc::now().with_timezone(&tz);
    let weather = match (lat, lon) {
        (Some(la), Some(lo)) => fetch_weather(&s, la, lo).await,
        _ => None,
    };
    let w = |k: &str| weather.as_ref().and_then(|w| w.get(k)).cloned();
    let picked = pick_mood(now, w("code").and_then(|v| v.as_i64()), w("temperature").and_then(|v| v.as_f64()), w("is_day").and_then(|v| v.as_bool()).unwrap_or(true));
    let (id, title, emoji, subtitle, radios) = MOODS.iter().find(|m| m.0 == picked).expect("humeur connue");
    let (a, b) = tokio::join!(s.deezer.radio_tracks(radios[0]), s.deezer.radio_tracks(radios[1]));
    let lists: Vec<Vec<TrackInfo>> = [a, b].into_iter().filter_map(Result::ok).collect();
    let mut tracks: Vec<TrackInfo> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for i in 0..lists.iter().map(Vec::len).max().unwrap_or(0) {
        for l in &lists {
            if let Some(t) = l.get(i) {
                if seen.insert((t.source.clone(), t.source_id.clone())) {
                    tracks.push(t.clone());
                }
            }
        }
    }
    PyRandom::seeded(&format!("{}-{}", now.date_naive(), now.hour())).shuffle(&mut tracks);
    tracks.truncate(30);
    Ok(Json(json!({"mood": id, "title": title, "emoji": emoji, "subtitle": subtitle, "weather": weather, "tracks": tracks.into_iter().map(Track::from).collect::<Vec<_>>()})))
}
