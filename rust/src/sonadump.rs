//! Sonadump, le récap de l'année : miroir de `app/services/sonadump.py` (mêmes champs, mêmes règles) et lecture
//! du sosie musical (`app/services/sosie.py`). Le calcul des sosies reste à la tâche de fond Python : ici on relit
//! le cache et on revérifie les règles de confidentialité.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use chrono::{DateTime, Datelike, NaiveDate, Timelike};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::{
    accounts::Relation,
    app::AppState,
    auth::Account,
    repo::{self, Play},
    stats::{self, seconds_of},
};

pub const EDITION_NAME: &str = "Sonadump26";
pub const EDITION_YEAR: i32 = 2026;
const LADDER_SCALE: [i64; 12] = [100, 500, 1000, 5000, 10000, 20000, 30000, 40000, 50000, 75000, 100000, 150000];
const LADDER_STEPS: usize = 6;
const SESSION_GAP_SECONDS: i64 = 30 * 60;
const MIN_ACCOUNTS: usize = 20;
const MIN_COMMON_ARTISTS: usize = 8;
const TOP_ARTISTS: usize = 300;
pub const NOT_ENOUGH: &str = "Pas encore assez de monde sur Sona pour trouver ton sosie. Reviens quand plus de monde l'aura activé.";

/// Le Sonadump de l'année en cours est-il consultable ?
pub fn is_open(open_from: NaiveDate, today: NaiveDate, is_admin: bool) -> bool {
    today.year() == EDITION_YEAR && (today >= open_from || is_admin)
}

fn duration_parts(minutes: i64) -> Value {
    json!({"days": minutes / 1440, "hours": minutes % 1440 / 60, "minutes": minutes % 60})
}

fn duration_label(minutes: i64) -> String {
    let (days, hours, mins) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    if days == 0 && hours == 0 {
        return format!("{mins} min");
    }
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days} j"));
    }
    if hours > 0 || mins > 0 {
        parts.push(if mins > 0 { format!("{hours} h {mins:02}") } else { format!("{hours} h") });
    }
    parts.join(" ")
}

fn phrase_for(minutes: i64, last: bool) -> String {
    let days = minutes as f64 / 1440.0;
    let label = duration_label(minutes);
    if last {
        return if days >= 30.0 {
            format!("{label}. T’es pas normal.")
        } else if days >= 20.0 {
            format!("{label}. Quelle année, respect.")
        } else if days >= 6.0 {
            format!("{label}. La musique ne t’a pas quitté.")
        } else if days >= 1.0 {
            format!("{label}. Une belle année en musique.")
        } else {
            format!("{label} de son. Chaque minute compte.")
        };
    }
    for (threshold, text) in [
        (60.0, "Plus de deux mois non-stop."),
        (30.0, "Plus d’un mois non-stop."),
        (27.0, "Presque un mois non-stop !"),
        (20.0, "Là, c’est plus un hobby."),
        (13.0, "Deux semaines, 24 h sur 24."),
        (7.0, "Plus d’une semaine sans couper."),
        (6.0, "Presque une semaine sans couper."),
        (3.0, "Un long week-end entier."),
    ] {
        if days >= threshold {
            return format!("{label}. {text}");
        }
    }
    if days >= 1.0 { "Un jour entier de musique.".into() } else { format!("{label} de son. Ça commence.") }
}

pub fn minutes_ladder(total: i64) -> Vec<Value> {
    let mut values: Vec<i64> = if total >= 100 { LADDER_SCALE.iter().copied().filter(|v| *v < total).collect() } else { Vec::new() };
    values.drain(..values.len().saturating_sub(LADDER_STEPS));
    values.push(total);
    let cap = (total as f64 / 40000.0).clamp(0.35, 1.0);
    let n = values.len();
    values
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            let intensity: f64 = format!("{:.3}", (i + 1) as f64 / n as f64 * cap).parse().unwrap_or(cap);
            json!({"minutes": v, "duration": duration_parts(v), "label": duration_label(v), "phrase": phrase_for(v, i == n - 1), "intensity": intensity})
        })
        .collect()
}

fn local(plays: &[Play], tz: Tz) -> impl Iterator<Item = (DateTime<Tz>, &Play)> {
    plays.iter().map(move |p| (stats::parse_iso(&p.played_at).with_timezone(&tz), p))
}

pub fn daily_minutes(plays: &[Play], tz: Tz, first: NaiveDate, last: NaiveDate) -> Vec<Value> {
    let mut seconds: HashMap<NaiveDate, i64> = HashMap::new();
    for (m, p) in local(plays, tz) {
        *seconds.entry(m.date_naive()).or_default() += seconds_of(p);
    }
    first.iter_days().take_while(|d| *d <= last).map(|d| json!({"date": d.to_string(), "minutes": seconds.get(&d).copied().unwrap_or(0) / 60})).collect()
}

pub fn longest_streak(plays: &[Play], tz: Tz) -> Value {
    let mut days: Vec<NaiveDate> = local(plays, tz).map(|(m, _)| m.date_naive()).collect();
    days.sort_unstable();
    days.dedup();
    let (mut best, mut start, mut previous): (Option<(i64, NaiveDate, NaiveDate)>, Option<NaiveDate>, Option<NaiveDate>) = (None, None, None);
    for day in days {
        if previous.is_none_or(|p| (day - p).num_days() != 1) {
            start = Some(day);
        }
        previous = Some(day);
        let from = start.unwrap_or(day);
        let length = (day - from).num_days() + 1;
        if best.is_none_or(|(l, _, _)| length > l) {
            best = Some((length, from, day));
        }
    }
    match best {
        Some((days, start, end)) => json!({"days": days, "start": start.to_string(), "end": end.to_string()}),
        None => json!({"days": 0, "start": null, "end": null}),
    }
}

pub fn hour_histogram(plays: &[Play], tz: Tz) -> Vec<i64> {
    let mut seconds = [0i64; 24];
    for (m, p) in local(plays, tz) {
        seconds[m.hour() as usize] += seconds_of(p);
    }
    seconds.iter().map(|s| s / 60).collect()
}

pub fn longest_session(plays: &[Play], tz: Tz) -> Value {
    let mut rows: Vec<(DateTime<Tz>, &Play)> = local(plays, tz).collect();
    rows.sort_by_key(|(m, _)| *m);
    let mut best: Option<(i64, DateTime<Tz>)> = None;
    let (mut seconds, mut start, mut previous): (i64, Option<DateTime<Tz>>, Option<DateTime<Tz>>) = (0, None, None);
    for (moment, p) in rows {
        if previous.is_none_or(|prev| (moment - prev).num_seconds() >= SESSION_GAP_SECONDS) {
            seconds = 0;
            start = Some(moment);
        }
        previous = Some(moment);
        seconds += seconds_of(p);
        if best.is_none_or(|(s, _)| seconds > s) {
            best = Some((seconds, start.unwrap_or(moment)));
        }
    }
    best.map_or(Value::Null, |(s, at)| json!({"minutes": s / 60, "date": at.date_naive().to_string()}))
}

pub fn monthly_tracks(plays: &[Play], tz: Tz) -> Vec<Value> {
    struct Entry<'a> {
        count: i64,
        seconds: i64,
        play: &'a Play,
        cover: Option<&'a String>,
    }
    // Par mois : les titres dans l'ordre de première écoute (à égalité, le premier gagne).
    let mut months: BTreeMap<u32, (Vec<Entry>, HashMap<(String, String), usize>)> = BTreeMap::new();
    for (m, p) in local(plays, tz) {
        let (list, index) = months.entry(m.month()).or_default();
        let i = *index.entry((p.title.to_lowercase(), p.artist.to_lowercase())).or_insert_with(|| {
            list.push(Entry { count: 0, seconds: 0, play: p, cover: None });
            list.len() - 1
        });
        let e = &mut list[i];
        e.count += 1;
        e.seconds += seconds_of(p);
        e.play = p;
        e.cover = p.cover_url.as_ref().filter(|c| !c.is_empty()).or(e.cover);
    }
    months
        .into_iter()
        .filter_map(|(month, (list, _))| {
            let mut best: Option<&Entry> = None;
            for e in &list {
                if best.is_none_or(|b| (e.count, e.seconds) > (b.count, b.seconds)) {
                    best = Some(e);
                }
            }
            best.map(|e| json!({"month": month, "title": e.play.title, "artist": e.play.artist, "cover_url": e.cover, "plays": e.count}))
        })
        .collect()
}

pub fn sonotype(personality: &Value) -> Value {
    let Some(title) = personality["title"].as_str() else { return Value::Null };
    let name = match title {
        "Le fan absolu" => "Le Fan absolu",
        "L'obsessionnel" => "L'Obsessionnel",
        "L'oiseau de nuit" => "Le Noctambule",
        "L'explorateur" => "L'Explorateur",
        "Le touche-à-tout" => "Le Touche-à-tout",
        "Le lève-tôt" => "Le Lève-tôt",
        _ => "Le Fidèle",
    };
    let (mut above, mut below) = (Vec::new(), Vec::new());
    for (key, limit, high, low) in [
        ("nuit", 0.25, "Nocturne", "Diurne"),
        ("fidélité", 0.2, "Fidèle", "Éclectique"),
        ("découverte", 0.25, "Explorateur", "Attaché à ses repères"),
        ("variété", 0.3, "Curieux", "Habitué"),
    ] {
        if personality["traits"][key].as_f64().unwrap_or(0.0) >= limit { above.push(high) } else { below.push(low) }
    }
    let tags: Vec<&str> = if above.len() >= 2 { above.into_iter().take(3).collect() } else { above.into_iter().chain(below).take(2).collect() };
    json!({"name": name, "description": personality["description"], "traits": personality["traits"], "tags": tags})
}

/// (pionnier, centile) : `mine` = artiste découvert → ma première écoute ; `others` = artiste → comptes et dates.
pub fn best_pioneer(user_id: i64, mine: &BTreeMap<String, String>, others: &HashMap<String, HashMap<i64, String>>, names: &HashMap<String, String>) -> (Value, Value) {
    let mut best: Option<((f64, i64), i64, i64, &String, &String)> = None;
    for (artist, first) in mine {
        let listeners: Vec<&String> = others.get(artist).map(|m| m.iter().filter(|(u, _)| **u != user_id).map(|(_, f)| f).collect()).unwrap_or_default();
        let total = listeners.len() as i64 + 1;
        let Some(name) = names.get(artist) else { continue };
        if total < 5 {
            continue;
        }
        let rank = 1 + listeners.iter().filter(|f| ***f < *first).count() as i64;
        if rank > 1 && rank * 4 > total {
            continue; // « bien avant les autres » doit rester vrai
        }
        let key = (rank as f64 / total as f64, -total);
        if best.as_ref().is_none_or(|b| key.0 < b.0.0 || (key.0 == b.0.0 && key.1 < b.0.1)) {
            best = Some((key, rank, total, name, first));
        }
    }
    let Some((_, rank, total, name, first)) = best else { return (Value::Null, Value::Null) };
    let percentile = if total >= 20 { json!((100 * rank + total - 1) / total) } else { Value::Null };
    (json!({"artist": name, "rank": rank, "listeners_now": total, "first_play": first}), percentile)
}

pub fn listeners_percentile(user_id: i64, seconds: &HashMap<i64, i64>) -> Value {
    if seconds.len() < 10 {
        return Value::Null;
    }
    let mine = seconds.get(&user_id).copied().unwrap_or(0);
    let below = seconds.iter().filter(|(u, s)| **u != user_id && **s < mine).count();
    match 100 * below / seconds.len() {
        0 => Value::Null,
        z => json!(z),
    }
}

async fn artist_first_plays(db: &SqlitePool, artists: &[String], user_id: i64) -> Result<HashMap<String, HashMap<i64, String>>, sqlx::Error> {
    let mut out: HashMap<String, HashMap<i64, String>> = HashMap::new();
    for chunk in artists.chunks(400) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT lower(artist) AS k, user_id, MIN(played_at) AS first FROM plays WHERE lower(artist) IN ({marks}) AND (user_id = ? OR user_id IN (SELECT user_id FROM app_accounts WHERE status='approved' AND share_listening=1)) GROUP BY lower(artist), user_id"
        );
        let mut query = sqlx::query_as::<_, (String, i64, String)>(sqlx::AssertSqlSafe(sql));
        for artist in chunk {
            query = query.bind(artist);
        }
        for (artist, user, first) in query.bind(user_id).fetch_all(db).await? {
            out.entry(artist).or_default().insert(user, first);
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub async fn build(
    s: &AppState,
    user_id: i64,
    viewer: Option<&Account>,
    plays: &[Play],
    tz: Tz,
    first_day: NaiveDate,
    last_day: NaiveDate,
    start: &str,
    end: &str,
    minutes: i64,
    personality: &Value,
) -> Result<Value, sqlx::Error> {
    let discovered: BTreeMap<String, String> =
        repo::plays_first_by_artist(&s.db, user_id).await?.into_iter().filter(|(_, f)| f.as_str() >= start && f.as_str() < end).collect();
    let names: HashMap<String, String> = plays.iter().map(|p| (p.artist.to_ascii_lowercase(), p.artist.clone())).collect();
    let others = artist_first_plays(&s.db, &discovered.keys().cloned().collect::<Vec<_>>(), user_id).await?;
    let (pioneer, pioneer_percentile) = best_pioneer(user_id, &discovered, &others, &names);
    let by_user: HashMap<i64, i64> = sqlx::query_as::<_, (i64, i64)>(
        "SELECT user_id, SUM(COALESCE(NULLIF(listened_seconds, 0), NULLIF(duration_seconds, 0), 210)) AS s FROM plays WHERE played_at >= ? AND played_at < ? GROUP BY user_id",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&s.db)
    .await?
    .into_iter()
    .collect();
    let histogram = hour_histogram(plays, tz);
    // Comme `max(range(24), key=…)` : la première heure du maximum.
    let top_hour = (!plays.is_empty()).then(|| (0..24).rev().max_by_key(|h| histogram[*h]).unwrap_or(0));
    let days = (last_day - first_day).num_days().max(0) + 1;
    let (sosie, status) = sosie_for(s, user_id, viewer).await;
    Ok(json!({
        "name": EDITION_NAME,
        "year": EDITION_YEAR,
        "minutes_ladder": minutes_ladder(minutes),
        "minutes_per_day": minutes / days,
        "listeners_percentile": listeners_percentile(user_id, &by_user),
        "daily_minutes": daily_minutes(plays, tz, first_day, last_day),
        "streak": longest_streak(plays, tz),
        "hour_histogram": histogram,
        "top_hour": top_hour,
        "longest_session": longest_session(plays, tz),
        "discovered_count": discovered.len(),
        "pioneer": pioneer,
        "pioneer_percentile": pioneer_percentile,
        "monthly_tracks": monthly_tracks(plays, tz),
        "sonotype": sonotype(personality),
        "sosie": sosie,
        "sosie_status": status,
        "sosie_message": (status == "not_enough_people").then_some(NOT_ENOUGH),
    }))
}

// -- Sosie musical (lecture) ----------------------------------------------

/// (clés d'artistes par temps d'écoute décroissant, nom de chacune).
fn artists_of(plays: &[Play]) -> (Vec<String>, HashMap<String, (String, i64)>) {
    let ids: HashMap<String, &String> =
        plays.iter().filter_map(|p| p.artist_source_id.as_ref().filter(|i| !i.is_empty()).map(|i| (p.artist.to_lowercase(), i))).collect();
    let (mut order, mut seen): (Vec<String>, HashMap<String, (String, i64)>) = (Vec::new(), HashMap::new());
    for p in plays {
        let name = p.artist.to_lowercase();
        let key = ids.get(&name).map(|i| (*i).clone()).unwrap_or_else(|| format!("n:{}", name.split_whitespace().collect::<Vec<_>>().join(" ")));
        let entry = seen.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            (String::new(), 0)
        });
        entry.0 = p.artist.clone();
        entry.1 += seconds_of(p);
    }
    order.sort_by_key(|k| -seen[k].1); // tri stable : à égalité, le premier écouté
    order.truncate(TOP_ARTISTS);
    (order, seen)
}

type City = (&'static str, &'static str, f64, f64, &'static str);

fn cities() -> &'static [City] {
    static CITIES: OnceLock<Vec<City>> = OnceLock::new();
    CITIES.get_or_init(|| {
        include_str!("../../app/data/cities_100k.csv")
            .lines()
            .skip(1)
            .filter_map(|line| {
                // Lu depuis la droite : seul le nom peut contenir des virgules (entre guillemets).
                let mut f = line.rsplitn(5, ',');
                let (country_name, lon, lat, country, name) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
                Some((name.trim_matches('"'), country, lat.parse().ok()?, lon.parse().ok()?, country_name.trim()))
            })
            .collect()
    })
}

fn km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let h = ((p2 - p1) / 2.0).sin().powi(2) + p1.cos() * p2.cos() * ((lon2 - lon1).to_radians() / 2.0).sin().powi(2);
    12742.0 * h.sqrt().min(1.0).asin()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// (code pays, « Près de Ville, Pays ») d'après la médiane des lieux d'écoute. Jamais plus précis.
pub fn location(plays: &[Play]) -> (Option<&'static str>, Option<String>) {
    let points: Vec<(f64, f64)> = plays.iter().filter_map(|p| Some((p.lat?, p.lon?))).collect();
    if points.len() < 5 {
        return (None, None);
    }
    let lat = median(points.iter().map(|p| p.0).collect());
    let lon = median(points.iter().map(|p| p.1).collect());
    let Some((distance, city)) = cities().iter().map(|c| (km(lat, lon, c.2, c.3), c)).min_by(|a, b| a.0.total_cmp(&b.0)) else { return (None, None) };
    if distance > 300.0 {
        return (None, None);
    }
    let area = (points.len() >= 20 && distance <= 150.0).then(|| format!("Près de {}, {}", city.0, city.4));
    (Some(city.1), area)
}

fn year_bounds() -> (String, String) {
    (format!("{EDITION_YEAR}-01-01T00:00:00+00:00"), format!("{}-01-01T00:00:00+00:00", EDITION_YEAR + 1))
}

/// Les autres comptes qui peuvent être mon sosie : user_id → (uid, montre sa zone, relation).
async fn eligible(s: &AppState, user_id: i64, uid: &str) -> Result<HashMap<i64, (String, bool, Relation)>, String> {
    let rows: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT u.user_id, l.uid, u.sosie_show_location FROM users u JOIN app_accounts a ON a.user_id = u.user_id JOIN supabase_links l ON l.account_id = a.id WHERE u.sosie_enabled = 1 AND a.status = 'approved' AND a.share_listening = 1 ORDER BY u.user_id, l.uid",
    )
    .fetch_all(&s.db)
    .await
    .map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let rows: Vec<_> = rows.into_iter().filter(|r| r.0 != user_id && r.1 != uid && seen.insert(r.0)).collect();
    let accounts = s.accounts.as_ref().ok_or("service de comptes absent")?;
    let mut relations = HashMap::new();
    for chunk in rows.chunks(500) {
        let uids: Vec<String> = chunk.iter().map(|r| r.1.clone()).collect();
        relations.extend(accounts.relations(uid, &uids).await?);
    }
    Ok(rows.into_iter().filter_map(|(user, other, show)| relations.get(&other).filter(|r| r.visible && !r.blocked).cloned().map(|r| (user, (other, show, r)))).collect())
}

async fn forget(db: &SqlitePool, user_id: i64) -> Result<(), String> {
    sqlx::query("DELETE FROM sosie_matches WHERE user_id = ?").bind(user_id).execute(db).await.map_err(|e| e.to_string())?;
    Ok(())
}

/// (bloc public ou null, état). L'identité du sosie ne sort pas d'ici tant que vous n'êtes pas amis.
async fn sosie_for(s: &AppState, user_id: i64, viewer: Option<&Account>) -> (Value, &'static str) {
    let Some(accounts) = &s.accounts else { return (Value::Null, "unavailable") };
    let Some(uid) = viewer.and_then(|a| a.supabase_uid.as_deref()) else { return (Value::Null, "unavailable") };
    let found: Result<(Value, &'static str), String> = async {
        let enabled: Option<bool> = sqlx::query_scalar("SELECT sosie_enabled FROM users WHERE user_id = ?").bind(user_id).fetch_optional(&s.db).await.map_err(|e| e.to_string())?;
        if enabled != Some(true) {
            return Ok((Value::Null, "disabled"));
        }
        let others = eligible(s, user_id, uid).await?;
        if others.len() + 1 < MIN_ACCOUNTS {
            return Ok((Value::Null, "not_enough_people"));
        }
        let row: Option<(Option<i64>, f64)> = sqlx::query_as("SELECT match_user_id, score FROM sosie_matches WHERE user_id = ?").bind(user_id).fetch_optional(&s.db).await.map_err(|e| e.to_string())?;
        let Some((matched, score)) = row else { return Ok((Value::Null, "computing")) };
        let Some(matched) = matched else { return Ok((Value::Null, "no_match")) };
        let Some((other, show_location, relation)) = others.get(&matched) else {
            forget(&s.db, user_id).await?; // retiré, bloqué ou banni depuis le calcul
            return Ok((Value::Null, "computing"));
        };
        let (from, to) = year_bounds();
        let mine = repo::plays_between(&s.db, user_id, Some(&from), Some(&to)).await.map_err(|e| e.to_string())?;
        let theirs = repo::plays_between(&s.db, matched, Some(&from), Some(&to)).await.map_err(|e| e.to_string())?;
        let (my_order, names) = artists_of(&mine);
        let their_keys: HashSet<String> = artists_of(&theirs).0.into_iter().collect();
        let mut common: Vec<&String> = my_order.iter().filter(|k| their_keys.contains(*k)).collect();
        if common.len() < MIN_COMMON_ARTISTS {
            forget(&s.db, user_id).await?;
            return Ok((Value::Null, "computing"));
        }
        common.sort_by(|a, b| names[*b].1.cmp(&names[*a].1).then_with(|| a.cmp(b)));
        let shared: Vec<&String> = common.iter().take(3).map(|k| &names[*k].0).collect();
        let (country, area) = if *show_location { location(&theirs) } else { (None, None) };
        let state = if relation.friend { "friends".to_owned() } else { accounts.sosie_state(uid, other).await? };
        let mut block = json!({
            "percent": ((score * 100.0 + 0.5) as i64).clamp(1, 99),
            "shared_artists": shared,
            "country": country,
            "area": area,
            "can_say_hello": state == "none",
            "state": state,
        });
        if state == "friends" {
            let profile = accounts.profile(other).await;
            let name = profile["display_name"].as_str().filter(|n| !n.is_empty()).or(profile["username"].as_str());
            block["display_name"] = json!(name);
        }
        Ok((block, "ready"))
    }
    .await;
    found.unwrap_or_else(|e| {
        tracing::warn!("Sosie indisponible : {e}");
        (Value::Null, "unavailable")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porte_de_date() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert!(!is_open(day(12, 1), day(11, 30), false));
        assert!(is_open(day(12, 1), day(11, 30), true));
        assert!(is_open(day(12, 1), day(12, 1), false));
        assert!(!is_open(day(12, 1), NaiveDate::from_ymd_opt(2027, 12, 1).unwrap(), true));
    }

    /// La route : mêmes champs que Python, réglages du sosie désactivés par défaut puis purgés au retrait.
    #[tokio::test]
    async fn route_et_reglages() {
        use crate::app::{router, tests::{call, fake_python, json as parse, state}};
        if chrono::Utc::now().year() != EDITION_YEAR {
            return;
        }
        let state = state(&fake_python().await).await;
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string();
        sqlx::query("INSERT INTO plays (user_id, played_at, title, artist, listened_seconds) VALUES (90, ?, 'T', 'A', 120)").bind(now).execute(&state.db).await.unwrap();
        let db = state.db.clone();
        let app = router(state);
        let (status, raw) = call(&app, "GET", "tok-admin", "/stats/recap?period=year&offset=0", None).await;
        assert_eq!(status, axum::http::StatusCode::OK, "{raw}");
        let sd = parse(&raw)["sonadump"].clone();
        let mut keys: Vec<&str> = sd.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["daily_minutes", "discovered_count", "hour_histogram", "listeners_percentile", "longest_session", "minutes_ladder", "minutes_per_day", "monthly_tracks", "name", "pioneer", "pioneer_percentile", "sonotype", "sosie", "sosie_message", "sosie_status", "streak", "top_hour", "year"]
        );
        assert_eq!((sd["name"].as_str(), sd["minutes_ladder"][0]["minutes"].as_i64(), sd["sosie_status"].as_str()), (Some(EDITION_NAME), Some(2), Some("unavailable")));
        assert_eq!(parse(&call(&app, "GET", "tok-admin", "/stats/sonadump", None).await.1)["available"], json!(true));

        let settings = parse(&call(&app, "GET", "tok-admin", "/settings", None).await.1);
        assert_eq!((&settings["sosie_enabled"], &settings["sosie_show_location"]), (&json!(false), &json!(false)));
        call(&app, "PUT", "tok-admin", "/settings", Some(r#"{"sosie_enabled":true}"#)).await;
        sqlx::query("INSERT INTO sosie_matches VALUES (80, 90, 0.5, 60, '2026-01-01T00:00:00+00:00')").execute(&db).await.unwrap();
        call(&app, "PUT", "tok-admin", "/settings", Some(r#"{"sosie_enabled":false}"#)).await;
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sosie_matches").fetch_one(&db).await.unwrap();
        assert_eq!(left, 0);
    }

    /// Même jeu de données que `rust/tests/gen_sonadump_fixture.py` : les résultats doivent être ceux de Python.
    #[test]
    fn parite_avec_python() {
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/sonadump_cases.json")).unwrap();
        let tz = stats::resolve_tz(Some("Europe/Paris"));
        let plays: Vec<Play> = f["plays"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| Play {
                played_at: p["played_at"].as_str().unwrap().into(),
                title: p["title"].as_str().unwrap().into(),
                artist: p["artist"].as_str().unwrap().into(),
                album: None,
                source: None,
                source_id: None,
                artist_source_id: None,
                album_source_id: None,
                cover_url: p["cover_url"].as_str().map(Into::into),
                duration_seconds: p["duration_seconds"].as_i64(),
                listened_seconds: p["listened_seconds"].as_i64(),
                origin: "sona".into(),
                lat: p["lat"].as_f64(),
                lon: p["lon"].as_f64(),
            })
            .collect();
        let expected = &f["expected"];
        for (total, ladder) in expected["ladders"].as_object().unwrap() {
            assert_eq!(&json!(minutes_ladder(total.parse().unwrap())), ladder, "paliers {total}");
        }
        let (first, last) = (NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 3, 31).unwrap());
        assert_eq!(json!(daily_minutes(&plays, tz, first, last)), expected["daily_minutes"]);
        assert_eq!(longest_streak(&plays, tz), expected["streak"]);
        assert_eq!(json!(hour_histogram(&plays, tz)), expected["hour_histogram"]);
        assert_eq!(longest_session(&plays, tz), expected["longest_session"]);
        assert_eq!(json!(monthly_tracks(&plays, tz)), expected["monthly_tracks"]);
        let personality = crate::recap::personality(&plays, 3, tz);
        assert_eq!(sonotype(&personality), expected["sonotype"]);
        let (country, area) = location(&plays);
        assert_eq!(json!([country, area]), expected["location"]);

        let mine: BTreeMap<String, String> = serde_json::from_value(f["pioneer"]["mine"].clone()).unwrap();
        let others: HashMap<String, HashMap<i64, String>> = f["pioneer"]["others"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(a, m)| (a.clone(), m.as_object().unwrap().iter().map(|(u, d)| (u.parse().unwrap(), d.as_str().unwrap().to_owned())).collect()))
            .collect();
        let names: HashMap<String, String> = serde_json::from_value(f["pioneer"]["names"].clone()).unwrap();
        let (pioneer, percentile) = best_pioneer(1, &mine, &others, &names);
        assert_eq!(json!([pioneer, percentile]), expected["pioneer"]);
    }
}
