//! Petits plus de l'app : playlists intelligentes, « il y a un an », carte des écoutes, défis et badges
//! (`app/api/routers/extras.py` et ses services), et le Blend entre amis (`services/blend.py`).
//! Restent chez Python : DJ vocal, instrumentale,
//! reconnaissance (ils appellent des fournisseurs de musique).

use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};

use super::path_id;
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    models::Track,
    random_py::PyRandom,
    repo::{self, Play},
    stats::{self, minus_days, parse_iso, seconds_of, to_utc_iso, top_artists, top_tracks, wall},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/smart", get(smart_list))
        .route("/smart/{kind}", get(smart_one))
        .route("/memories", get(memories))
        .route("/map", get(map))
        .route("/challenges", get(challenges))
        .route("/friends/{account_id}/blend", get(blend))
        .route("/releases", get(releases))
        .route("/discover/radio/{source}/{artist_id}", get(discover_radio))
}

type Params = HashMap<String, String>;
type Key = (String, String);

const LIMIT: usize = 50;
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

const KINDS: [(&str, &str, &str, &str); 6] = [
    ("on_repeat", "En boucle", "Tes titres les plus écoutés ces 2 dernières semaines", "repeat"),
    ("forgotten", "Oubliés", "Des titres que tu adorais, pas écoutés depuis 3 mois", "clock.arrow.circlepath"),
    ("discoveries", "Découvertes du mois", "Les artistes que tu as découverts ce mois-ci", "sparkles"),
    ("nights", "Tes nuits", "Ce que tu écoutes entre 22 h et 5 h", "moon.stars.fill"),
    ("mornings", "Tes matins", "Ce que tu écoutes entre 5 h et 10 h", "sunrise.fill"),
    ("crushes", "Coups de cœur d'un jour", "Écoutés en boucle un jour… puis plus rien", "heart.circle.fill"),
];

fn key(p: &Play) -> Key {
    (p.title.to_lowercase(), p.artist.to_lowercase())
}

/// Compte par clé, dans l'ordre de première apparition ; `most_common` : plus grand compte d'abord, à égalité le premier vu.
fn counted(keys: impl Iterator<Item = Key>) -> Vec<(Key, i64)> {
    let mut order: Vec<Key> = Vec::new();
    let mut counts: HashMap<Key, i64> = HashMap::new();
    for k in keys {
        *counts.entry(k.clone()).or_insert_with(|| {
            order.push(k);
            0
        }) += 1;
    }
    let mut out: Vec<(Key, i64)> = order.into_iter().map(|k| { let c = counts[&k]; (k, c) }).collect();
    out.sort_by_key(|(_, c)| -c);
    out
}

/// Titres (dans l'ordre de `keys`) sous forme lisible par l'app : la dernière écoute connue de chacun, avec sa source.
pub fn playable(plays: &[&Play], keys: &[Key]) -> Vec<Value> {
    let mut latest: HashMap<Key, &Play> = HashMap::new();
    for p in plays {
        if p.source.as_deref().is_some_and(|s| !s.is_empty()) && p.source_id.as_deref().is_some_and(|s| !s.is_empty()) {
            latest.insert(key(p), p);
        }
    }
    keys.iter()
        .filter_map(|k| latest.get(k))
        .map(|p| json!({"source": p.source, "source_id": p.source_id, "title": p.title, "artist": p.artist, "album": p.album, "cover_url": p.cover_url, "duration_seconds": p.duration_seconds, "artist_source_id": p.artist_source_id, "album_source_id": p.album_source_id}))
        .collect()
}

fn ranked<'a>(plays: impl Iterator<Item = &'a Play>) -> Vec<Key> {
    counted(plays.map(key)).into_iter().take(LIMIT).map(|(k, _)| k).collect()
}

async fn build(s: &AppState, user_id: i64, kind: &str, tz_name: Option<&str>, now: Option<DateTime<Utc>>) -> Result<Vec<Value>, ApiError> {
    let tz = stats::resolve_tz(tz_name);
    let now = now.unwrap_or_else(Utc::now).with_timezone(&tz);
    let plays = repo::plays_between(&s.db, user_id, Some(&to_utc_iso(&minus_days(now, 730))), None).await.map_err(ApiError::internal)?;
    let hour = |p: &Play| parse_iso(&p.played_at).with_timezone(&tz).hour();
    let keys: Vec<Key> = match kind {
        "on_repeat" => {
            let since = to_utc_iso(&minus_days(now, 14));
            ranked(plays.iter().filter(|p| p.played_at >= since))
        }
        "forgotten" => {
            let cutoff = to_utc_iso(&minus_days(now, 90));
            let recent: HashSet<Key> = plays.iter().filter(|p| p.played_at >= cutoff).map(key).collect();
            counted(plays.iter().filter(|p| p.played_at < cutoff).map(key)).into_iter().filter(|(k, n)| *n >= 3 && !recent.contains(k)).map(|(k, _)| k).take(LIMIT).collect()
        }
        "discoveries" => {
            let month_start = to_utc_iso(&wall(tz, now.date_naive().with_day(1).expect("jour 1").and_hms_opt(0, 0, 0).expect("minuit")));
            let first_seen = repo::plays_first_by_artist(&s.db, user_id).await.map_err(ApiError::internal)?;
            let new_artists: HashSet<&String> = first_seen.iter().filter(|(_, first)| **first >= month_start).map(|(a, _)| a).collect();
            ranked(plays.iter().filter(|p| p.played_at >= month_start && new_artists.contains(&p.artist.to_lowercase())))
        }
        "nights" => ranked(plays.iter().filter(|p| hour(p) >= 22 || hour(p) < 5)),
        "mornings" => ranked(plays.iter().filter(|p| (5..10).contains(&hour(p)))),
        "crushes" => {
            let cutoff = to_utc_iso(&minus_days(now, 30));
            let mut order: Vec<Key> = Vec::new();
            let mut per_day: HashMap<Key, HashMap<NaiveDate, i64>> = HashMap::new();
            for p in &plays {
                let day = parse_iso(&p.played_at).with_timezone(&tz).date_naive();
                *per_day.entry(key(p)).or_insert_with(|| {
                    order.push(key(p));
                    HashMap::new()
                }).entry(day).or_default() += 1;
            }
            let recent: HashSet<Key> = plays.iter().filter(|p| p.played_at >= cutoff).map(key).collect();
            let mut crushes: Vec<(i64, Key)> = order.into_iter().filter_map(|k| { let best = per_day[&k].values().copied().max().unwrap_or(0); (best >= 3 && !recent.contains(&k)).then_some((best, k)) }).collect();
            crushes.sort_by(|a, b| b.cmp(a));
            crushes.into_iter().map(|(_, k)| k).take(LIMIT).collect()
        }
        _ => return Ok(vec![]),
    };
    Ok(playable(&plays.iter().collect::<Vec<_>>(), &keys))
}

fn tz_of(q: &Params) -> Option<&str> {
    q.get("tz").map(String::as_str)
}

/// Playlists intelligentes non vides, avec quelques pochettes.
async fn smart_list(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<Params>) -> Result<Json<Vec<Value>>, ApiError> {
    let mut out = Vec::new();
    for (kind, title, subtitle, icon) in KINDS {
        let tracks = build(&s, c.user_id, kind, tz_of(&q), None).await?;
        if !tracks.is_empty() {
            let mut covers: Vec<&str> = Vec::new();
            for t in &tracks {
                if let Some(u) = t["cover_url"].as_str().filter(|u| !u.is_empty()) {
                    if !covers.contains(&u) {
                        covers.push(u);
                    }
                }
            }
            covers.truncate(4);
            out.push(json!({"id": kind, "title": title, "subtitle": subtitle, "icon": icon, "count": tracks.len(), "covers": covers}));
        }
    }
    Ok(Json(out))
}

/// Un objet-titre de l'app avec tous les champs de `Track` (valeurs par défaut comprises).
fn full_track(v: Value) -> Value {
    serde_json::from_value::<Track>(v).ok().and_then(|t| serde_json::to_value(t).ok()).unwrap_or(Value::Null)
}

async fn smart_one(State(s): State<AppState>, Approved(c): Approved, Path(kind): Path<String>, Query(q): Query<Params>) -> Result<Json<Vec<Value>>, ApiError> {
    if !KINDS.iter().any(|k| k.0 == kind) {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Playlist intelligente inconnue."));
    }
    Ok(Json(build(&s, c.user_id, &kind, tz_of(&q), None).await?.into_iter().map(full_track).collect()))
}

/// « Il y a un an… » : ce que tu écoutais à la même date les années passées.
async fn memories(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<Params>) -> Result<Json<Vec<Value>>, ApiError> {
    let tz = stats::resolve_tz(tz_of(&q));
    let today = Utc::now().with_timezone(&tz).date_naive();
    let mut out = Vec::new();
    for years in 1..=5 {
        let day = today.with_year(today.year() - years).unwrap_or_else(|| NaiveDate::from_ymd_opt(today.year() - years, today.month(), 28).expect("28"));
        // Le jour même, à un jour près : un souvenir plus facile à trouver.
        let start = wall(tz, (day - Duration::days(1)).and_hms_opt(0, 0, 0).expect("minuit"));
        let end = wall(tz, (day + Duration::days(2)).and_hms_opt(0, 0, 0).expect("minuit"));
        let plays = repo::plays_between(&s.db, c.user_id, Some(&to_utc_iso(&start)), Some(&to_utc_iso(&end))).await.map_err(ApiError::internal)?;
        if plays.is_empty() {
            continue;
        }
        let mut tracks = Vec::new();
        for item in top_tracks(&plays, 10) {
            let sample = plays.iter().rev().find(|p| p.title == item.name && Some(&p.artist) == item.subtitle.as_ref());
            if let Some(p) = sample.filter(|p| p.source.as_deref().is_some_and(|s| !s.is_empty()) && p.source_id.as_deref().is_some_and(|s| !s.is_empty())) {
                tracks.push(json!({"source": p.source, "source_id": p.source_id, "title": p.title, "artist": p.artist, "album": p.album, "cover_url": p.cover_url, "duration_seconds": p.duration_seconds, "artist_source_id": p.artist_source_id, "album_source_id": p.album_source_id}));
            }
        }
        if !tracks.is_empty() {
            let label = if years == 1 { "Il y a un an".to_owned() } else { format!("Il y a {years} ans") };
            out.push(json!({"years_ago": years, "label": label, "date_label": format!("{} {} {}", day.day(), MONTHS_FR[day.month0() as usize], day.year()), "plays": plays.len(), "tracks": tracks}));
        }
    }
    Ok(Json(out))
}

/// `round(x, n)` de Python : arrondi exact de la valeur binaire.
fn round_to(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap_or(x)
}

/// Carte des écoutes : où tu as écouté quoi, par zone de ~5 km.
async fn map(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Value>>, ApiError> {
    const CELL: f64 = 0.05;
    let plays: Vec<Play> = repo::plays_between(&s.db, c.user_id, None, None).await.map_err(ApiError::internal)?.into_iter().filter(|p| p.lat.is_some() && p.lon.is_some()).collect();
    let mut order: Vec<(i64, i64)> = Vec::new();
    let mut groups: HashMap<(i64, i64), Vec<Play>> = HashMap::new();
    for p in plays {
        let cell = ((p.lat.unwrap_or(0.0) / CELL).round_ties_even() as i64, (p.lon.unwrap_or(0.0) / CELL).round_ties_even() as i64);
        groups.entry(cell).or_insert_with(|| {
            order.push(cell);
            Vec::new()
        }).push(p);
    }
    let mut out: Vec<(usize, Value)> = Vec::new();
    for cell in order {
        let group = &groups[&cell];
        let top = top_tracks(group, 5);
        let artists = top_artists(group, 1);
        let has_source = |p: &&Play| p.source.as_deref().is_some_and(|s| !s.is_empty()) && p.source_id.as_deref().is_some_and(|s| !s.is_empty());
        let sample = group.iter().rev().find(has_source).or(group.last()).expect("groupe non vide");
        let n = group.len() as f64;
        out.push((group.len(), json!({
            "lat": round_to(group.iter().map(|p| p.lat.unwrap_or(0.0)).sum::<f64>() / n, 3),
            "lon": round_to(group.iter().map(|p| p.lon.unwrap_or(0.0)).sum::<f64>() / n, 3),
            "plays": group.len(),
            "top_artist": artists.first().map(|a| a.name.clone()),
            "top_tracks": top.iter().map(|t| json!({"title": t.name, "artist": t.subtitle, "plays": t.plays})).collect::<Vec<_>>(),
            "cover_url": top.first().map_or_else(|| sample.cover_url.clone(), |t| t.cover_url.clone()),
            "first": group[0].played_at,
            "last": group[group.len() - 1].played_at,
            "track": has_source(&sample).then(|| json!({"source": sample.source, "source_id": sample.source_id, "title": sample.title, "artist": sample.artist, "cover_url": sample.cover_url})),
        })));
    }
    out.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    Ok(Json(out.into_iter().map(|(_, v)| v).collect()))
}

fn challenge(id: &str, title: &str, icon: &str, value: i64, goal: i64, unit: &str) -> Value {
    json!({"id": id, "title": title, "icon": icon, "value": value.min(goal), "goal": goal, "unit": unit, "done": value >= goal})
}

async fn week_scores(s: &AppState, user_id: i64, tz_name: Option<&str>, offset: i64, now: DateTime<Utc>) -> Result<[i64; 4], ApiError> {
    let tz = stats::resolve_tz(tz_name);
    let report = stats::compute(&s.db, user_id, "week", offset, tz_name, Some(now)).await.map_err(ApiError::internal)?;
    let plays = repo::plays_between(&s.db, user_id, report.start.as_deref(), report.end.as_deref()).await.map_err(ApiError::internal)?;
    let night = plays.iter().filter(|p| parse_iso(&p.played_at).with_timezone(&tz).hour() < 5).count() as i64;
    Ok([report.minutes, report.discoveries.len() as i64, report.artists as i64, night])
}

/// Classements de la semaine entre amis, et le champion de la semaine dernière (le plus de musique).
async fn friends_boards(s: &AppState, user_id: i64, tz_name: Option<&str>, now: DateTime<Utc>) -> Result<Value, ApiError> {
    const BOARDS: [(&str, &str, &str, &str); 4] = [
        ("minutes", "Le plus de musique", "headphones", "min"),
        ("discoveries", "Le plus de découvertes", "sparkle.magnifyingglass", "artistes"),
        ("artists", "Le plus éclectique", "person.3.fill", "artistes"),
        ("night", "Oiseau de nuit (minuit – 5 h)", "moon.stars.fill", "écoutes"),
    ];
    let people: Vec<_> = repo::list_accounts(&s.db).await.map_err(ApiError::internal)?.into_iter().filter(|a| a.status == "approved" && (a.share_listening || a.user_id == user_id)).collect();
    if !people.iter().any(|a| a.user_id != user_id) {
        return Ok(json!({"boards": [], "champion": null}));
    }
    let mut scores: HashMap<i64, [i64; 4]> = HashMap::new();
    for a in &people {
        scores.insert(a.user_id, week_scores(s, a.user_id, tz_name, 0, now).await?);
    }
    let name = |a: &crate::auth::Account| a.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| a.lastfm_username.clone());
    let mut boards = Vec::new();
    for (i, (id, title, icon, unit)) in BOARDS.iter().enumerate() {
        let mut ranking: Vec<&crate::auth::Account> = people.iter().collect();
        ranking.sort_by_key(|a| (-scores[&a.user_id][i], name(a).to_lowercase()));
        let rows: Vec<Value> = ranking.into_iter().filter(|a| scores[&a.user_id][i] > 0 || a.user_id == user_id).take(10).map(|a| json!({"name": name(a), "avatar_url": a.avatar_url, "value": scores[&a.user_id][i], "me": a.user_id == user_id})).collect();
        boards.push(json!({"id": id, "title": title, "icon": icon, "unit": unit, "ranking": rows}));
    }
    let mut last: Vec<(i64, i64)> = Vec::new();
    for a in &people {
        last.push((a.user_id, week_scores(s, a.user_id, tz_name, -1, now).await?[0]));
    }
    let best = last.iter().fold(None::<&(i64, i64)>, |b, x| if b.is_none_or(|b| x.1 > b.1) { Some(x) } else { b }).expect("au moins un compte");
    let champion = (best.1 > 0).then(|| {
        let a = people.iter().find(|a| a.user_id == best.0).expect("compte");
        json!({"name": name(a), "avatar_url": a.avatar_url, "minutes": best.1, "me": a.user_id == user_id})
    });
    Ok(json!({"boards": boards, "champion": champion}))
}

async fn challenges(State(s): State<AppState>, Approved(c): Approved, Query(q): Query<Params>) -> Result<Json<Value>, ApiError> {
    let tz_name = tz_of(&q);
    let tz = stats::resolve_tz(tz_name);
    let now_utc = Utc::now();
    let now = now_utc.with_timezone(&tz);
    let week = stats::compute(&s.db, c.user_id, "week", 0, tz_name, Some(now_utc)).await.map_err(ApiError::internal)?;
    let week_plays = repo::plays_between(&s.db, c.user_id, week.start.as_deref(), week.end.as_deref()).await.map_err(ApiError::internal)?;
    // Album écouté en entier (ou presque) : le plus de titres différents d'un album.
    let mut per_album: HashMap<Key, HashSet<String>> = HashMap::new();
    for p in &week_plays {
        if let Some(a) = p.album.as_deref().filter(|a| !a.is_empty()) {
            per_album.entry((a.to_lowercase(), p.artist.to_lowercase())).or_default().insert(p.title.to_lowercase());
        }
    }
    let best_album = per_album.values().map(HashSet::len).max().unwrap_or(0) as i64;
    let challenges = vec![
        challenge("discover", "Découvre 5 nouveaux artistes", "sparkle.magnifyingglass", week.discoveries.len() as i64, 5, "artistes"),
        challenge("marathon", "3 heures de musique", "timer", week.minutes, 180, "min"),
        challenge("variety", "20 artistes différents", "person.3.fill", week.artists as i64, 20, "artistes"),
        challenge("album", "Un album en entier (8 titres)", "square.stack.fill", best_album, 8, "titres"),
        challenge("streak", "Écoute 7 jours d'affilée", "flame.fill", week.streak_days, 7, "jours"),
    ];
    // Badges : sur tout l'historique.
    let plays = repo::plays_between(&s.db, c.user_id, None, None).await.map_err(ApiError::internal)?;
    let mut hours = [0i64; 24];
    let mut artists: HashMap<String, i64> = HashMap::new();
    for p in &plays {
        hours[parse_iso(&p.played_at).with_timezone(&tz).hour() as usize] += 1;
        *artists.entry(p.artist.to_lowercase()).or_default() += 1;
    }
    let top_artist_plays = artists.values().copied().max().unwrap_or(0);
    let minutes = plays.iter().map(seconds_of).sum::<i64>() / 60;
    let n = plays.len();
    let tiers = [
        ("plays100", "Premiers pas", "100 écoutes", "music.note", n >= 100),
        ("plays1000", "Mélomane", "1 000 écoutes", "music.note.list", n >= 1000),
        ("plays10000", "Légende", "10 000 écoutes", "crown.fill", n >= 10000),
        ("artists50", "Explorateur", "50 artistes différents", "globe.europe.africa.fill", artists.len() >= 50),
        ("artists250", "Encyclopédie", "250 artistes différents", "books.vertical.fill", artists.len() >= 250),
        ("night", "Oiseau de nuit", "100 écoutes entre minuit et 5 h", "moon.stars.fill", hours[0..5].iter().sum::<i64>() >= 100),
        ("morning", "Lève-tôt", "100 écoutes entre 5 h et 8 h", "sunrise.fill", hours[5..8].iter().sum::<i64>() >= 100),
        ("fan", "Fan absolu", "200 écoutes d'un même artiste", "heart.fill", top_artist_plays >= 200),
        ("hours100", "100 heures", "100 heures de musique", "headphones", minutes >= 6000),
        ("streak30", "Inarrêtable", "30 jours d'écoute d'affilée", "flame.fill", week.streak_days >= 30),
    ];
    let badges: Vec<Value> = tiers.iter().map(|(id, t, d, i, e)| json!({"id": id, "title": t, "description": d, "icon": i, "earned": e})).collect();
    let week_end: DateTime<Tz> = week.end.as_deref().map_or_else(|| now + Duration::days(7), |e| parse_iso(e).with_timezone(&tz));
    Ok(Json(json!({
        "week_label": week.label,
        "ends_in_days": (week_end.date_naive() - now.date_naive()).num_days().max(0),
        "challenges": challenges,
        "badges": badges,
        "friends": friends_boards(&s, c.user_id, tz_name, now_utc).await?,
    })))
}

// -- Blend ---------------------------------------------------------------------

const BLEND_SIZE: usize = 40;

/// Playlist commune du jour : les titres qu'ils écoutent tous les deux d'abord, puis leurs favoris en alternance.
fn mix(mine: &[Play], theirs: &[Play], seed: &str) -> (Vec<Value>, usize, usize) {
    let mut rng = PyRandom::seeded(seed);
    let my_counts = counted(mine.iter().map(key));
    let their_counts = counted(theirs.iter().map(key));
    let mine_map: HashMap<&Key, i64> = my_counts.iter().map(|(k, c)| (k, *c)).collect();
    let their_map: HashMap<&Key, i64> = their_counts.iter().map(|(k, c)| (k, *c)).collect();
    // L'ordre des égalités dépend du hachage chez Python (ensemble) : ici, l'ordre d'arrivée.
    let mut shared: Vec<Key> = my_counts.iter().filter(|(k, _)| their_map.contains_key(k)).map(|(k, _)| k.clone()).collect();
    shared.sort_by_key(|k| -(mine_map[k] + their_map[k]));
    let mut my_top: Vec<Key> = my_counts.iter().take(60).map(|(k, _)| k.clone()).filter(|k| !shared.contains(k)).collect();
    let mut their_top: Vec<Key> = their_counts.iter().take(60).map(|(k, _)| k.clone()).filter(|k| !shared.contains(k)).collect();
    rng.shuffle(&mut my_top);
    rng.shuffle(&mut their_top);
    let head = BLEND_SIZE / 3;
    let mut keys: Vec<Key> = shared.iter().take(head).cloned().collect();
    let head_len = keys.len();
    let (mut from_me, mut from_them) = (0, 0);
    while keys.len() < BLEND_SIZE && (!my_top.is_empty() || !their_top.is_empty()) {
        if !my_top.is_empty() && (from_me <= from_them || their_top.is_empty()) {
            keys.push(my_top.pop().expect("non vide"));
            from_me += 1;
        } else if let Some(k) = their_top.pop() {
            keys.push(k);
            from_them += 1;
        }
    }
    let mut rest = keys.split_off(head_len);
    rng.shuffle(&mut rest);
    keys.extend(rest);
    let all: Vec<&Play> = mine.iter().chain(theirs.iter()).collect();
    (playable(&all, &keys), shared.len(), keys.len())
}

async fn blend(State(s): State<AppState>, Approved(c): Approved, Path(account_id): Path<String>) -> Result<Json<Value>, ApiError> {
    use super::friends::{compatibility, taste_of_plays};
    let account_id = path_id(&account_id, "account_id")?;
    let friend = repo::list_accounts(&s.db).await.map_err(ApiError::internal)?.into_iter().find(|a| a.id == account_id && a.status == "approved" && a.share_listening && a.user_id != c.user_id);
    let Some(friend) = friend else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Profil introuvable ou privé.")) };
    let since = to_utc_iso(&(Utc::now() - Duration::days(90)));
    let mine = repo::plays_between(&s.db, c.user_id, Some(&since), None).await.map_err(ApiError::internal)?;
    let theirs = repo::plays_between(&s.db, friend.user_id, Some(&since), None).await.map_err(ApiError::internal)?;
    let (low, high) = (c.user_id.min(friend.user_id), c.user_id.max(friend.user_id));
    let seed = format!("blend-{low}-{high}-{}", chrono::Local::now().date_naive());
    let (tracks, shared, _) = mix(&mine, &theirs, &seed);
    let my_top: HashSet<String> = top_artists(&mine, 50).into_iter().map(|a| a.name.to_lowercase()).collect();
    let shared_artists: Vec<String> = top_artists(&theirs, 50).into_iter().filter(|a| my_top.contains(&a.name.to_lowercase())).map(|a| a.name).take(8).collect();
    let name = friend.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| friend.lastfm_username.clone());
    let me = c.account.as_ref().map_or_else(|| "Toi".to_owned(), |a| a.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| a.lastfm_username.clone()));
    Ok(Json(json!({
        "title": format!("Blend {me} + {name}"),
        "friend_name": name,
        "friend_avatar_url": friend.avatar_url,
        "compatibility": compatibility(&taste_of_plays(&mine), &taste_of_plays(&theirs)),
        "shared_tracks": shared,
        "shared_artists": shared_artists,
        "tracks": tracks.into_iter().map(full_track).collect::<Vec<_>>(),
    })))
}

// ── Sorties et radio de découverte (appellent Deezer) ───────────────────────

const RELEASE_WINDOW_DAYS: i64 = 21;

async fn releases(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Value>>, ApiError> {
    let since = to_utc_iso(&(Utc::now() - Duration::days(90)));
    let plays = repo::plays_between(&s.db, c.user_id, Some(&since), None).await.map_err(ApiError::internal)?;
    let mut ranked = top_artists(&plays, 15);
    crate::artist_photos::fix(&s, &mut ranked, 15).await;
    let artists: Vec<(String, String)> = ranked.into_iter().filter(|a| a.source.as_deref() == Some("deezer")).filter_map(|a| a.source_id.filter(|i| !i.is_empty()).map(|i| (a.name, i))).collect();

    let today = chrono::Local::now().date_naive();
    let oldest = today - Duration::days(RELEASE_WINDOW_DAYS);
    let gate = tokio::sync::Semaphore::new(4);
    let groups = futures_util::future::join_all(artists.iter().map(|(name, id)| {
        let (s, gate) = (&s, &gate);
        async move {
            let Ok((albums, singles)) = ({
                let _permit = gate.acquire().await;
                s.deezer.artist_albums(id, Some(name)).await
            }) else {
                return Vec::new();
            };
            albums
                .into_iter()
                .chain(singles)
                .filter_map(|a| {
                    let date = a.release_date.clone().unwrap_or_default();
                    let released = NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok().filter(|d| date.len() == 10 && (oldest..=today).contains(d))?;
                    let _ = released;
                    let kind = match a.record_type.as_deref().unwrap_or("").to_lowercase().as_str() {
                        "album" => "Album",
                        "ep" => "EP",
                        "single" => "Single",
                        _ => "Sortie",
                    };
                    Some((a.source_id.clone(), date, json!({
                        "source": a.source, "source_id": a.source_id, "title": a.title,
                        "artist": if a.artist.is_empty() { name.clone() } else { a.artist },
                        "artist_source_id": a.artist_source_id.filter(|i| !i.is_empty()).unwrap_or_else(|| id.clone()),
                        "cover_url": a.cover_url, "release_date": a.release_date, "kind": kind, "track_count": a.track_count,
                    })))
                })
                .collect::<Vec<_>>()
        }
    }))
    .await;
    // Dictionnaire Python : la 1re position gagne, la dernière valeur écrase.
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, (String, Value)> = HashMap::new();
    for (id, date, v) in groups.into_iter().flatten() {
        if by_id.insert(id.clone(), (date, v)).is_none() {
            order.push(id);
        }
    }
    let mut out: Vec<(String, Value)> = order.into_iter().filter_map(|id| by_id.remove(&id)).collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(Json(out.into_iter().map(|(_, v)| v).collect()))
}

async fn discover_radio(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path((source, artist_id)): Path<(String, String)>,
    Query(q): Query<Params>,
) -> Result<Json<Vec<Track>>, ApiError> {
    match source.as_str() {
        "deezer" => {}
        "apple" | "spotify" | "youtube" => return Ok(Json(Vec::new())),
        _ => return Err(ApiError::new(StatusCode::BAD_REQUEST, &source)),
    }
    let related = s.deezer.related_artists(&artist_id).await.map_err(super::catalog::provider)?;
    let plays = repo::plays_between(&s.db, c.user_id, None, None).await.map_err(ApiError::internal)?;
    let mut known: HashSet<String> = plays.iter().map(|p| p.artist.to_lowercase()).collect();
    known.insert(q.get("artist").map(|a| a.to_lowercase()).unwrap_or_default());
    let fresh: Vec<_> = related.into_iter().filter(|a| !known.contains(&a.name.to_lowercase())).take(10).collect();
    let batches = futures_util::future::join_all(fresh.iter().map(|a| async { s.deezer.artist_top_tracks(&a.source_id).await.map(|t| t.into_iter().take(3).collect::<Vec<_>>()).unwrap_or_default() })).await;
    let mut out = Vec::new();
    for i in 0..3 {
        out.extend(batches.iter().filter_map(|b| b.get(i)).cloned().map(Track::from));
    }
    Ok(Json(out))
}
