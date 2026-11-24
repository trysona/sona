//! Stats d'écoute, recalculées pour n'importe quelle période depuis `plays` (`app/services/stats.py`).
//! Les découpages (jour, heure, semaine) se font dans le fuseau de l'utilisateur, pas en UTC.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::repo::{self, Play};

pub const PERIODS: [&str; 5] = ["day", "week", "month", "year", "all"];
/// Durée retenue quand ni le temps écouté ni la durée du titre ne sont connus (imports Last.fm).
const DEFAULT_TRACK_SECONDS: i64 = 210;
pub const TOP_LIMIT: usize = 25;

const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const MONTHS_SHORT_FR: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
const WEEKDAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const WEEKDAYS_SHORT_FR: [&str; 7] = ["Lun", "Mar", "Mer", "Jeu", "Ven", "Sam", "Dim"];

/// Format unique des horodatages en base : comparables comme chaînes.
pub fn to_utc_iso<T: TimeZone>(moment: &DateTime<T>) -> String {
    moment.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

pub fn parse_iso(value: &str) -> DateTime<Utc> {
    let v = value.replace('Z', "+00:00");
    DateTime::parse_from_rfc3339(&v)
        .map(|d| d.with_timezone(&Utc))
        .or_else(|_| NaiveDateTime::parse_from_str(&v, "%Y-%m-%dT%H:%M:%S%.f").map(|n| n.and_utc()))
        .unwrap_or(DateTime::UNIX_EPOCH)
}

pub fn resolve_tz(name: Option<&str>) -> Tz {
    name.filter(|n| !n.is_empty()).and_then(|n| n.parse().ok()).unwrap_or(chrono_tz::Europe::Paris)
}

/// `str.capitalize()` : première lettre en majuscule, le reste en minuscules.
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase())
}

pub struct Range {
    pub period: &'static str,
    pub start: Option<DateTime<Tz>>,
    pub end: Option<DateTime<Tz>>,
    pub label: String,
}

/// Heure locale `naive` dans le fuseau, comme un `datetime` Python aware (`fold=0` : la première occurrence ; un instant
/// qui n'existe pas, dans le saut de l'heure d'été, est repris tel quel en UTC).
pub fn wall(tz: Tz, naive: NaiveDateTime) -> DateTime<Tz> {
    tz.from_local_datetime(&naive).earliest().or_else(|| tz.from_local_datetime(&naive).latest()).unwrap_or_else(|| tz.from_utc_datetime(&naive))
}

fn at(tz: Tz, d: NaiveDate) -> DateTime<Tz> {
    wall(tz, d.and_hms_opt(0, 0, 0).expect("minuit"))
}

/// `now - timedelta(days=n)` sur un `datetime` Python aware : l'écart se fait sur l'heure locale.
pub fn minus_days(now: DateTime<Tz>, days: i64) -> DateTime<Tz> {
    wall(now.timezone(), now.naive_local() - Duration::days(days))
}

/// Période décalée de `offset` (0 = en cours, -1 = précédente), bornes dans le fuseau de `now`.
pub fn period_range(period: &str, offset: i64, now: DateTime<Tz>) -> Range {
    let tz = now.timezone();
    let today = now.date_naive();
    match period {
        "day" => {
            let d = today + Duration::days(offset);
            let label = match offset {
                0 => "Aujourd'hui".to_owned(),
                -1 => "Hier".to_owned(),
                _ => format!("{} {} {}", WEEKDAYS_FR[d.weekday().num_days_from_monday() as usize], d.day(), MONTHS_FR[d.month0() as usize]),
            };
            Range { period: "day", start: Some(at(tz, d)), end: Some(at(tz, d + Duration::days(1))), label: capitalize(&label) }
        }
        "week" => {
            let monday = today - Duration::days(i64::from(today.weekday().num_days_from_monday())) + Duration::weeks(offset);
            let sunday = monday + Duration::days(6);
            let label = match offset {
                0 => "Cette semaine".to_owned(),
                -1 => "La semaine dernière".to_owned(),
                _ => format!("Du {} {} au {} {}", monday.day(), MONTHS_SHORT_FR[monday.month0() as usize], sunday.day(), MONTHS_SHORT_FR[sunday.month0() as usize]),
            };
            Range { period: "week", start: Some(at(tz, monday)), end: Some(at(tz, monday + Duration::days(7))), label }
        }
        "month" => {
            let index = i64::from(today.year()) * 12 + i64::from(today.month0()) + offset;
            let (year, month) = (index.div_euclid(12) as i32, index.rem_euclid(12) as u32);
            let first = NaiveDate::from_ymd_opt(year, month + 1, 1).expect("mois");
            let next = NaiveDate::from_ymd_opt(year + ((month + 1) / 12) as i32, (month + 1) % 12 + 1, 1).expect("mois suivant");
            let label = capitalize(&format!("{} {}", MONTHS_FR[first.month0() as usize], first.year()));
            Range { period: "month", start: Some(at(tz, first)), end: Some(at(tz, next)), label }
        }
        "year" => {
            let year = today.year() + offset as i32;
            let first = |y| NaiveDate::from_ymd_opt(y, 1, 1).expect("année");
            Range { period: "year", start: Some(at(tz, first(year))), end: Some(at(tz, first(year + 1))), label: year.to_string() }
        }
        _ => Range { period: "all", start: None, end: None, label: "Depuis toujours".into() },
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct RankedItem {
    pub name: String,
    pub subtitle: Option<String>,
    pub plays: i64,
    pub minutes: i64,
    pub cover_url: Option<String>,
    pub source: Option<String>,
    pub source_id: Option<String>,
    pub picture_url: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Bucket {
    pub label: String,
    pub plays: i64,
    pub minutes: i64,
}

#[derive(Serialize, Debug)]
pub struct StatsReport {
    pub period: String,
    pub offset: i64,
    pub label: String,
    pub start: Option<String>,
    pub end: Option<String>,
    pub plays: usize,
    pub minutes: i64,
    pub artists: usize,
    pub tracks: usize,
    pub albums: usize,
    pub previous_plays: usize,
    pub top_artists: Vec<RankedItem>,
    pub top_tracks: Vec<RankedItem>,
    pub top_albums: Vec<RankedItem>,
    pub timeline: Vec<Bucket>,
    pub hours: Vec<i64>,
    pub weekdays: Vec<i64>,
    pub discoveries: Vec<RankedItem>,
    pub top_hour: Option<usize>,
    pub top_weekday: Option<&'static str>,
    pub streak_days: i64,
    pub first_play: Option<String>,
}

pub fn seconds_of(p: &Play) -> i64 {
    p.listened_seconds.filter(|s| *s != 0).or(p.duration_seconds.filter(|s| *s != 0)).unwrap_or(DEFAULT_TRACK_SECONDS)
}

fn folded(s: &str) -> String {
    s.to_lowercase()
}

/// Classement : à égalité de lectures, le plus de temps écouté, puis le premier rencontré (tri stable comme `Counter`).
fn rank(plays: &[Play], key: impl Fn(&Play) -> Option<String>, name: impl Fn(&Play) -> String, subtitle: impl Fn(&Play) -> Option<String>, source_id: impl Fn(&Play) -> Option<String>, limit: usize) -> Vec<RankedItem> {
    struct Acc<'a> {
        count: i64,
        seconds: i64,
        sample: &'a Play,
        cover: Option<&'a str>,
    }
    let mut order: Vec<String> = Vec::new();
    let mut acc: HashMap<String, Acc> = HashMap::new();
    for p in plays {
        let Some(k) = key(p) else { continue };
        let e = acc.entry(k.clone()).or_insert_with(|| {
            order.push(k.clone());
            Acc { count: 0, seconds: 0, sample: p, cover: None }
        });
        e.count += 1;
        e.seconds += seconds_of(p);
        e.sample = p; // la plus récente (écoutes triées chronologiquement)
        if let Some(c) = p.cover_url.as_deref().filter(|c| !c.is_empty()) {
            e.cover = Some(c);
        }
    }
    order.sort_by_key(|k| (-acc[k].count, -acc[k].seconds));
    order
        .into_iter()
        .take(limit)
        .map(|k| {
            let a = &acc[&k];
            RankedItem { name: name(a.sample), subtitle: subtitle(a.sample), plays: a.count, minutes: a.seconds / 60, cover_url: a.cover.map(str::to_owned), source: a.sample.source.clone(), source_id: source_id(a.sample), picture_url: None }
        })
        .collect()
}

pub fn top_artists(plays: &[Play], limit: usize) -> Vec<RankedItem> {
    rank(plays, |p| Some(folded(&p.artist)), |p| p.artist.clone(), |_| None, |p| p.artist_source_id.clone(), limit)
}

pub fn top_tracks(plays: &[Play], limit: usize) -> Vec<RankedItem> {
    rank(plays, |p| Some(format!("{}\u{0}{}", folded(&p.title), folded(&p.artist))), |p| p.title.clone(), |p| Some(p.artist.clone()), |p| p.source_id.clone(), limit)
}

pub fn top_albums(plays: &[Play], limit: usize) -> Vec<RankedItem> {
    rank(plays, |p| p.album.as_deref().filter(|a| !a.is_empty()).map(|a| format!("{}\u{0}{}", folded(a), folded(&p.artist))), |p| p.album.clone().unwrap_or_default(), |p| Some(p.artist.clone()), |p| p.album_source_id.clone(), limit)
}

fn timeline(plays: &[Play], rng: &Range, tz: Tz, now: DateTime<Tz>) -> Vec<Bucket> {
    let local: Vec<(DateTime<Tz>, &Play)> = plays.iter().map(|p| (parse_iso(&p.played_at).with_timezone(&tz), p)).collect();
    let mut counts: HashMap<i64, (i64, i64)> = HashMap::new();
    let mut add = |key: i64, p: &Play| {
        let e = counts.entry(key).or_default();
        e.0 += 1;
        e.1 += seconds_of(p);
    };
    let day_key = |d: NaiveDate| i64::from(d.num_days_from_ce());
    let keys: Vec<(i64, String)> = match rng.period {
        "day" => {
            for (m, p) in &local {
                add(i64::from(m.hour()), p);
            }
            (0..24).map(|h| (h, format!("{h} h"))).collect()
        }
        "week" | "month" => {
            for (m, p) in &local {
                add(day_key(m.date_naive()), p);
            }
            let (mut day, end) = (rng.start.expect("début").date_naive(), rng.end.expect("fin").date_naive());
            let mut keys = Vec::new();
            while day < end {
                let label = if rng.period == "week" { WEEKDAYS_SHORT_FR[day.weekday().num_days_from_monday() as usize].to_owned() } else { day.day().to_string() };
                keys.push((day_key(day), label));
                day += Duration::days(1);
            }
            keys
        }
        "year" => {
            for (m, p) in &local {
                add(i64::from(m.month()), p);
            }
            (1..=12).map(|m| (m, MONTHS_SHORT_FR[m as usize - 1].to_owned())).collect()
        }
        _ => {
            for (m, p) in &local {
                add(i64::from(m.year()), p);
            }
            let mut years: Vec<i64> = counts.keys().copied().collect();
            years.sort_unstable();
            let first = years.first().copied().unwrap_or(i64::from(now.year()));
            let last = years.last().copied().unwrap_or(i64::from(now.year())).max(i64::from(now.year()));
            (first..=last).map(|y| (y, y.to_string())).collect()
        }
    };
    keys.into_iter().map(|(k, label)| { let (c, s) = counts.get(&k).copied().unwrap_or_default(); Bucket { label, plays: c, minutes: s / 60 } }).collect()
}

/// Jours consécutifs avec au moins une écoute, jusqu'à aujourd'hui (ou hier : la série tient avant la première écoute du jour).
pub fn streak_days(timestamps: &[String], tz: Tz, today: NaiveDate) -> i64 {
    let days: std::collections::HashSet<NaiveDate> = timestamps.iter().map(|t| parse_iso(t).with_timezone(&tz).date_naive()).collect();
    let mut cursor = if days.contains(&today) { today } else { today - Duration::days(1) };
    let mut streak = 0;
    while days.contains(&cursor) {
        streak += 1;
        cursor -= Duration::days(1);
    }
    streak
}

fn first_max(values: &[i64]) -> usize {
    // `max(range(n), key=...)` : le premier à égalité.
    let mut best = 0;
    for (i, v) in values.iter().enumerate() {
        if *v > values[best] {
            best = i;
        }
    }
    best
}

pub fn build_report(rng: &Range, offset: i64, plays: &[Play], previous_plays: usize, first_by_artist: &HashMap<String, String>, all_timestamps: &[String], now: DateTime<Tz>) -> StatsReport {
    let tz = now.timezone();
    let (mut hours, mut weekdays) = (vec![0i64; 24], vec![0i64; 7]);
    for p in plays {
        let m = parse_iso(&p.played_at).with_timezone(&tz);
        hours[m.hour() as usize] += 1;
        weekdays[m.weekday().num_days_from_monday() as usize] += 1;
    }
    let start_iso = rng.start.as_ref().map(to_utc_iso);
    let end_iso = rng.end.as_ref().map(to_utc_iso);
    let mut discovered = Vec::new();
    if let Some(start) = &start_iso {
        let new_keys: std::collections::HashSet<&String> = first_by_artist.iter().filter(|(_, first)| *first >= start && end_iso.as_ref().is_none_or(|e| *first < e)).map(|(k, _)| k).collect();
        discovered = top_artists(plays, 500).into_iter().filter(|a| new_keys.contains(&folded(&a.name))).take(15).collect();
    }
    let uniq = |f: &dyn Fn(&Play) -> Option<String>| plays.iter().filter_map(f).collect::<std::collections::HashSet<_>>().len();
    StatsReport {
        period: rng.period.to_owned(),
        offset,
        label: rng.label.clone(),
        start: start_iso,
        end: end_iso,
        plays: plays.len(),
        minutes: plays.iter().map(seconds_of).sum::<i64>() / 60,
        artists: uniq(&|p| Some(folded(&p.artist))),
        tracks: uniq(&|p| Some(format!("{}\u{0}{}", folded(&p.title), folded(&p.artist)))),
        albums: uniq(&|p| p.album.as_deref().filter(|a| !a.is_empty()).map(|a| format!("{}\u{0}{}", folded(a), folded(&p.artist)))),
        previous_plays,
        top_artists: top_artists(plays, TOP_LIMIT),
        top_tracks: top_tracks(plays, TOP_LIMIT),
        top_albums: top_albums(plays, TOP_LIMIT),
        timeline: timeline(plays, rng, tz, now),
        top_hour: (!plays.is_empty()).then(|| first_max(&hours)),
        top_weekday: (!plays.is_empty()).then(|| WEEKDAYS_FR[first_max(&weekdays)]),
        hours,
        weekdays,
        discoveries: discovered,
        streak_days: streak_days(all_timestamps, tz, now.date_naive()),
        first_play: all_timestamps.first().cloned(),
    }
}

pub async fn compute(db: &SqlitePool, user_id: i64, period: &str, offset: i64, tz_name: Option<&str>, now: Option<DateTime<Utc>>) -> Result<StatsReport, sqlx::Error> {
    let tz = resolve_tz(tz_name);
    let now = now.unwrap_or_else(Utc::now).with_timezone(&tz);
    let rng = period_range(period, offset, now);
    let start = rng.start.as_ref().map(to_utc_iso);
    let end = rng.end.as_ref().map(to_utc_iso);
    let plays = repo::plays_between(db, user_id, start.as_deref(), end.as_deref()).await?;
    let mut previous = 0;
    if rng.period != "all" {
        let prev = period_range(period, offset - 1, now);
        previous = repo::plays_between(db, user_id, prev.start.as_ref().map(to_utc_iso).as_deref(), prev.end.as_ref().map(to_utc_iso).as_deref()).await?.len();
    }
    let first_by_artist = repo::plays_first_by_artist(db, user_id).await?;
    let timestamps = repo::plays_days(db, user_id).await?;
    Ok(build_report(&rng, offset, &plays, previous, &first_by_artist, &timestamps, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paris(y: i32, m: u32, d: u32) -> DateTime<Tz> {
        chrono_tz::Europe::Paris.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap()
    }

    #[test]
    fn periodes_comme_python() {
        // Valeurs lues dans `period_range` de Python (voir docs/RUST_MIGRATION.md).
        let now = paris(2026, 11, 23); // lundi
        let r = period_range("week", -1, now);
        assert_eq!((r.label.as_str(), to_utc_iso(&r.start.unwrap()).as_str(), to_utc_iso(&r.end.unwrap()).as_str()), ("La semaine dernière", "2026-11-15T23:00:00+00:00", "2026-11-22T23:00:00+00:00"));
        assert_eq!(period_range("week", -2, now).label, "Du 9 nov. au 15 nov.");
        let r = period_range("month", -11, now); // décembre 2025
        assert_eq!((r.label.as_str(), to_utc_iso(&r.end.unwrap()).as_str()), ("Décembre 2025", "2025-12-31T23:00:00+00:00"));
        assert_eq!(period_range("day", -3, now).label, "Vendredi 20 novembre");
        assert_eq!(period_range("year", 0, now).label, "2026");
        assert_eq!(period_range("all", 0, now).label, "Depuis toujours");
        // Changement d'heure : la journée du 25 octobre 2026 dure 25 h.
        let r = period_range("day", 0, paris(2026, 10, 25));
        assert_eq!(r.end.unwrap().signed_duration_since(r.start.unwrap()).num_hours(), 25);
    }

    #[test]
    fn serie_de_jours() {
        let tz = chrono_tz::Europe::Paris;
        let days = ["2026-11-20T10:00:00+00:00", "2026-11-21T23:30:00+00:00", "2026-11-22T10:00:00+00:00"].map(String::from);
        // 21 à 23 h 30 UTC = 22 en heure de Paris : jours 20 et 22, le 21 manque : la série qui finit hier (22) vaut 1.
        assert_eq!(streak_days(&days, tz, NaiveDate::from_ymd_opt(2026, 11, 23).unwrap()), 1);
        assert_eq!(streak_days(&days, tz, NaiveDate::from_ymd_opt(2026, 11, 25).unwrap()), 0);
    }
}
