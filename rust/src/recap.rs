//! Récap façon Wrapped d'une période, présenté en story dans l'app (`app/services/recap.py`) : les chiffres des
//! stats, plus ce qui fait une bonne story — ta « personnalité » d'écoute, ton plus gros jour, ton premier son,
//! ta place parmi tes amis.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};

use crate::{
    social::{self, Permission},
    app::AppState,
    artist_photos,
    repo::{self, Play},
    sonadump,
    stats::{self, seconds_of},
};

const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const WEEKDAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

fn is_night(h: u32) -> bool {
    matches!(h, 22 | 23 | 0..=4)
}

fn is_morning(h: u32) -> bool {
    matches!(h, 5..=9)
}

/// Quand sort le récap de la période en cours.
pub fn available_message(period: &str) -> String {
    match period {
        "week" => "Le récap de la semaine sera disponible lundi, une fois la semaine terminée.".into(),
        "year" => "Le récap de l'année sera disponible le 1er janvier.".into(),
        _ => format!("Le récap du mois sera disponible le 1er {}, une fois le mois terminé.", MONTHS_FR[Utc::now().month() as usize % 12]),
    }
}

/// `round(x, 2)` de Python : arrondi exact de la valeur binaire.
fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

/// Compte par clé, dans l'ordre de première apparition (comme `Counter`).
fn count<K: Eq + std::hash::Hash + Clone>(items: impl Iterator<Item = K>) -> (Vec<K>, HashMap<K, i64>) {
    let (mut order, mut counts) = (Vec::new(), HashMap::new());
    for k in items {
        let e = counts.entry(k.clone()).or_insert_with(|| {
            order.push(k);
            0
        });
        *e += 1;
    }
    (order, counts)
}

/// `Counter.most_common(1)[0]` : le premier à avoir le plus grand compte.
fn top<K: Clone>(order: &[K], counts: &HashMap<K, i64>) -> Option<(K, i64)>
where
    K: Eq + std::hash::Hash,
{
    let mut best: Option<(&K, i64)> = None;
    for k in order {
        if best.is_none_or(|(_, c)| counts[k] > c) {
            best = Some((k, counts[k]));
        }
    }
    best.map(|(k, c)| (k.clone(), c))
}

fn track_key(p: &Play) -> (String, String) {
    (p.title.to_lowercase(), p.artist.to_lowercase())
}

/// Un profil parmi quelques-uns, d'après la façon d'écouter.
pub fn personality(plays: &[Play], new_artists: usize, tz: Tz) -> Value {
    let total = plays.len() as f64;
    let (a_order, artists) = count(plays.iter().map(|p| p.artist.to_lowercase()));
    let (t_order, tracks) = count(plays.iter().map(track_key));
    let hours: Vec<u32> = plays.iter().map(|p| stats::parse_iso(&p.played_at).with_timezone(&tz).hour()).collect();
    let top_artist_share = top(&a_order, &artists).map_or(0.0, |(_, c)| c as f64) / total;
    let top_track_plays = top(&t_order, &tracks).map_or(0, |(_, c)| c);
    let variety = artists.len() as f64 / total;
    let night = hours.iter().filter(|h| is_night(**h)).count() as f64 / total;
    let morning = hours.iter().filter(|h| is_morning(**h)).count() as f64 / total;
    let discovery = new_artists as f64 / 1.max(artists.len()) as f64;
    let (title, emoji, description) = if top_artist_share >= 0.3 {
        ("Le fan absolu", "💘", "Un artiste a régné sur ta période. Tu ne fais pas les choses à moitié.".to_owned())
    } else if top_track_plays >= 25 {
        ("L'obsessionnel", "🔁", format!("Un titre écouté {top_track_plays} fois. Quand tu aimes, tu repasses en boucle."))
    } else if night >= 0.35 {
        ("L'oiseau de nuit", "🌙", "Ta musique vit surtout après 22 h.".to_owned())
    } else if discovery >= 0.35 && artists.len() >= 10 {
        ("L'explorateur", "🧭", "Toujours à la recherche de nouveaux sons : beaucoup d'artistes découverts.".to_owned())
    } else if variety >= 0.4 {
        ("Le touche-à-tout", "🎨", "Beaucoup d'artistes différents, jamais deux fois la même ambiance.".to_owned())
    } else if morning >= 0.3 {
        ("Le lève-tôt", "🌅", "La musique t'accompagne dès le matin.".to_owned())
    } else {
        ("Le fidèle", "🎧", "Tes classiques, tes habitudes, ta bande-son.".to_owned())
    };
    json!({
        "title": title, "emoji": emoji, "description": description,
        "traits": {"fidélité": round2(top_artist_share), "variété": round2(variety), "découverte": round2(discovery), "nuit": round2(night)},
    })
}

fn biggest_day(plays: &[Play], tz: Tz) -> Value {
    let (order, seconds) = {
        let mut order: Vec<NaiveDate> = Vec::new();
        let mut secs: HashMap<NaiveDate, i64> = HashMap::new();
        for p in plays {
            let d = stats::parse_iso(&p.played_at).with_timezone(&tz).date_naive();
            *secs.entry(d).or_insert_with(|| {
                order.push(d);
                0
            }) += seconds_of(p);
        }
        (order, secs)
    };
    match top(&order, &seconds) {
        None => Value::Null,
        Some((day, s)) => json!({"label": format!("{} {} {}", WEEKDAYS_FR[day.weekday().num_days_from_monday() as usize], day.day(), MONTHS_FR[day.month0() as usize]), "minutes": s / 60}),
    }
}

fn track_out(p: &Play) -> Value {
    json!({
        "source": p.source.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "deezer".into()),
        "source_id": p.source_id.clone().unwrap_or_default(), "title": p.title, "artist": p.artist,
        "album": p.album, "cover_url": p.cover_url, "duration_seconds": p.duration_seconds,
        "artist_source_id": p.artist_source_id, "album_source_id": p.album_source_id,
    })
}

/// L'écoute la plus récente du titre le plus écouté (de quoi le relancer).
fn most_played(plays: &[Play]) -> Option<&Play> {
    let (order, counts) = count(plays.iter().map(track_key));
    let (best, _) = top(&order, &counts)?;
    let candidates: Vec<&Play> = plays.iter().filter(|p| track_key(p) == best).collect();
    candidates.iter().rev().find(|p| p.source_id.as_deref().is_some_and(|s| !s.is_empty())).or(candidates.last()).copied()
}

pub async fn compute(s: &AppState, user_id: i64, viewer: Option<&crate::auth::Account>, period: &str, offset: i64, tz_name: Option<&str>, now: Option<DateTime<Utc>>) -> Result<Value, sqlx::Error> {
    let mut report = stats::compute(&s.db, user_id, period, offset, tz_name, now).await?;
    let tz = stats::resolve_tz(tz_name);
    let plays = repo::plays_between(&s.db, user_id, report.start.as_deref(), report.end.as_deref()).await?;
    let mut previous_minutes = 0;
    if period != "all" {
        let moment = now.unwrap_or_else(Utc::now).with_timezone(&tz);
        let prev = stats::period_range(period, offset - 1, moment);
        let previous = repo::plays_between(&s.db, user_id, prev.start.as_ref().map(stats::to_utc_iso).as_deref(), prev.end.as_ref().map(stats::to_utc_iso).as_deref()).await?;
        previous_minutes = previous.iter().map(seconds_of).sum::<i64>() / 60;
    }
    // Classement parmi les amis dont les statistiques te sont visibles (règle du service de comptes), au temps d'écoute.
    let mut board: Vec<(i64, i64)> = Vec::new();
    for a in social::friend_accounts(s, viewer, Permission::Stats).await {
        if a.user_id == user_id {
            continue;
        }
        let theirs = repo::plays_between(&s.db, a.user_id, report.start.as_deref(), report.end.as_deref()).await?;
        board.push((a.user_id, theirs.iter().map(seconds_of).sum::<i64>() / 60));
    }
    if board.iter().all(|(uid, _)| *uid != user_id) {
        board.push((user_id, report.minutes));
    }
    board.sort_by_key(|(_, m)| -m);
    let rank = board.iter().position(|(uid, _)| *uid == user_id).map_or(1, |i| i + 1);

    artist_photos::fix(s, &mut report.top_artists, 5).await;
    artist_photos::fix(s, &mut report.discoveries, 5).await;
    let head = |v: &[stats::RankedItem], n: usize| serde_json::to_value(&v[..v.len().min(n)]).unwrap_or(Value::Null);
    let personality = if plays.is_empty() { Value::Null } else { personality(&plays, report.discoveries.len(), tz) };
    let mut out = json!({
        "period": report.period,
        "offset": report.offset,
        "label": report.label,
        "plays": report.plays,
        "minutes": report.minutes,
        "previous_minutes": previous_minutes,
        "artists": report.artists,
        "tracks": report.tracks,
        "top_artists": head(&report.top_artists, 5),
        "top_tracks": head(&report.top_tracks, 5),
        "top_albums": head(&report.top_albums, 3),
        "discoveries": head(&report.discoveries, 5),
        "discovered_count": report.discoveries.len(),
        "top_hour": report.top_hour,
        "top_weekday": report.top_weekday,
        "streak_days": report.streak_days,
        "biggest_day": biggest_day(&plays, tz),
        "first_track": plays.first().map(track_out),
        "favourite_track": most_played(&plays).map(track_out),
        "personality": personality,
        "friends_rank": if board.len() > 1 { json!({"rank": rank, "total": board.len()}) } else { Value::Null },
    });
    let moment = now.unwrap_or_else(Utc::now).with_timezone(&tz);
    let range = stats::period_range(period, offset, moment);
    if period == "year" && range.start.as_ref().is_some_and(|d| d.year() == sonadump::EDITION_YEAR) {
        let first_day = range.start.as_ref().map_or_else(|| moment.date_naive(), |d| d.date_naive());
        let last_day = range.end.as_ref().and_then(|d| d.date_naive().pred_opt()).map_or_else(|| moment.date_naive(), |d| d.min(moment.date_naive()));
        let (start, end) = (report.start.clone().unwrap_or_default(), report.end.clone().unwrap_or_default());
        out["sonadump"] = sonadump::build(s, user_id, viewer, &plays, tz, first_day, last_day, &start, &end, report.minutes, &out["personality"].clone()).await?;
    }
    Ok(out)
}
