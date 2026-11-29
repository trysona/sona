//! Radios construites sur de vraies playlists (`app/services/radio_mix.py`) : playlists des éditeurs Deezer du thème, station Deezer et
//! classement Apple Music du genre. Un titre pèse d'autant plus que plusieurs sources le retiennent ; le réservoir est gardé 6 h et
//! chaque appel en tire une sélection différente.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use rand::RngExt;
use regex::Regex;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::{app::AppState, models::TrackInfo};

const TTL: Duration = Duration::from_secs(6 * 3600);
const PLAYLISTS: usize = 6;
const POOL: usize = 320;

/// Radio → (ce qu'on cherche chez les éditeurs Deezer, classement Apple (pays, genre ; 0 : tous genres)).
type Theme = (&'static str, &'static str, Option<(&'static str, u32)>);
const THEMES: [Theme; 47] = [
    ("39021", "rap français", Some(("fr", 18))), ("30991", "hip hop", Some(("us", 18))), ("31021", "rap us", Some(("us", 18))),
    ("37101", "old school hip hop", None), ("40622", "grime", None),
    ("37151", "hits du moment", Some(("fr", 0))), ("31061", "pop", Some(("fr", 14))), ("39604", "chanson francophone", Some(("fr", 50000064))),
    ("38305", "80s hits", None), ("30771", "indie", Some(("fr", 20))), ("44784", "energy", None),
    ("30881", "r&b", Some(("us", 15))), ("30811", "old school r&b", None), ("38445", "motown", None),
    ("30861", "soul", None), ("30831", "funk", None), ("30841", "disco", None),
    ("36891", "deep house", None), ("648", "edm", Some(("fr", 7))), ("30951", "dance hits", Some(("fr", 17))),
    ("30851", "techno", None), ("30621", "electronic", Some(("fr", 7))), ("37635", "electro swing", None),
    ("42182", "rock", Some(("fr", 21))), ("37765", "classic rock", None), ("30931", "pop rock", None),
    ("37031", "hard rock", None), ("30781", "alternative", Some(("fr", 20))), ("30901", "metal", Some(("fr", 1153))),
    ("38435", "acoustic chill", None), ("39051", "mélancolie", None), ("39031", "cosy", None),
    ("38225", "concentration", None), ("42924", "chill", None), ("45104", "road trip", None),
    ("38405", "nouvelle scène française", None), ("38395", "chanson française", Some(("fr", 50000064))),
    ("42522", "variété française", Some(("fr", 50000064))),
    ("30941", "reggaeton", Some(("fr", 12))), ("36791", "latino", Some(("fr", 12))), ("31091", "reggae", Some(("fr", 24))),
    ("39101", "bossa nova", None), ("87", "world music", Some(("fr", 19))),
    ("31031", "jazz", Some(("fr", 11))), ("31051", "vocal jazz", None), ("30661", "classical", Some(("fr", 5))),
    ("30701", "film soundtrack", Some(("fr", 16))),
];

type Scored = Vec<(f64, TrackInfo)>;
type Slot = Arc<tokio::sync::Mutex<Option<(Instant, Scored)>>>;
static POOLS: LazyLock<Mutex<HashMap<&'static str, Slot>>> = LazyLock::new(Default::default);
static NOISE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[].*?[)\]]|\s(feat|ft)\.? .*$| - .*$").unwrap());
static ARTISTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",|&| et | x ").unwrap());

/// Le même morceau d'un service à l'autre : sans accents, parenthèses, invités ni ponctuation.
fn key(title: &str, artist: &str) -> String {
    let flat = |text: &str| {
        let ascii = text.nfkd().filter(char::is_ascii).collect::<String>().to_lowercase();
        NOISE.replace_all(&ascii, "").chars().filter(char::is_ascii_alphanumeric).collect::<String>()
    };
    format!("{}|{}", flat(title), flat(ARTISTS.split(artist).next().unwrap_or("")))
}

fn editorial(playlist: &Value) -> bool {
    let maker = playlist["user"]["name"].as_str().unwrap_or("").to_lowercase();
    maker.contains("deezer") && (maker.contains("edit") || maker.contains("édit")) && playlist["nb_tracks"].as_i64().unwrap_or(0) >= 20
}

/// (poids, titres) par source → réservoir noté, du plus plébiscité au moins.
fn merge(sources: Vec<(f64, Vec<TrackInfo>)>, chart: &HashSet<String>) -> Scored {
    let mut order: Vec<String> = Vec::new();
    let mut found: HashMap<String, (f64, TrackInfo)> = HashMap::new();
    for (weight, tracks) in sources {
        let mut seen = HashSet::new();
        for track in tracks {
            let k = key(&track.title, &track.artist);
            // Une fois par source.
            if !seen.insert(k.clone()) {
                continue;
            }
            found.entry(k.clone()).and_modify(|e| e.0 += weight).or_insert_with(|| {
                order.push(k);
                (weight, track)
            });
        }
    }
    let mut ranked: Scored = order.into_iter().filter_map(|k| found.remove(&k).map(|(score, t)| (score + if chart.contains(&k) { 1.5 } else { 0.0 }, t))).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.truncate(POOL);
    ranked
}

/// Tirage pondéré par la note : au plus 2 titres par artiste, jamais deux à la suite.
fn draw(pool: &Scored, limit: usize) -> Vec<TrackInfo> {
    let mut rng = rand::rng();
    let mut shuffled: Vec<(f64, &TrackInfo)> = pool.iter().map(|(score, t)| (rng.random::<f64>().powf(1.0 / (score * score)), t)).collect();
    shuffled.sort_by(|a, b| b.0.total_cmp(&a.0));
    let who = |t: &TrackInfo| t.artist_source_id.clone().filter(|i| !i.is_empty()).unwrap_or_else(|| t.artist.clone());
    let (mut picked, mut waiting, mut seen) = (Vec::<TrackInfo>::new(), VecDeque::<&TrackInfo>::new(), HashMap::<String, usize>::new());
    for (_, track) in shuffled {
        let artist = who(track);
        let count = seen.entry(artist.clone()).or_insert(0);
        if *count >= 2 {
            continue;
        }
        *count += 1;
        if picked.last().is_some_and(|last| who(last) == artist) {
            waiting.push_back(track);
            continue;
        }
        picked.push(track.clone());
        if waiting.front().is_some_and(|w| who(w) != artist) {
            picked.extend(waiting.pop_front().cloned());
        }
        if picked.len() >= limit {
            break;
        }
    }
    picked.truncate(limit);
    picked
}

async fn chart(s: &AppState, chart: Option<(&str, u32)>) -> HashSet<String> {
    let Some((country, genre)) = chart else { return HashSet::new() };
    let genre = if genre == 0 { String::new() } else { format!("/genre={genre}") };
    let url = format!("https://itunes.apple.com/{country}/rss/topsongs/limit=100{genre}/json");
    let found = async { s.http.get(&url).timeout(Duration::from_secs(8)).send().await?.error_for_status()?.json::<Value>().await }.await;
    match found {
        Ok(data) => data["feed"]["entry"].as_array().into_iter().flatten().filter_map(|e| Some(key(e["im:name"]["label"].as_str()?, e["im:artist"]["label"].as_str()?))).collect(),
        Err(e) => {
            tracing::info!("Classement Apple indisponible ({country} {genre}) : {e}");
            HashSet::new()
        }
    }
}

async fn build(s: &AppState, radio_id: &str, query: &str, apple: Option<(&str, u32)>) -> Result<Scored, String> {
    let found = s.deezer.search_playlists_raw(query).await.map_err(|e| e.to_string())?;
    let chosen: Vec<String> = found.iter().filter(|p| editorial(p)).filter_map(|p| p["id"].as_i64().map(|i| i.to_string())).take(PLAYLISTS).collect();
    let mut paths: Vec<(f64, String)> = chosen.iter().map(|id| (1.0, format!("/playlist/{id}/tracks"))).collect();
    paths.push((0.7, format!("/radio/{radio_id}/tracks")));
    let results = futures_util::future::join_all(paths.iter().map(|(_, path)| s.deezer.readable_tracks(path))).await;
    // Une source en panne n'empêche pas la radio.
    let sources = paths.iter().zip(results).filter_map(|((weight, _), r)| Some((*weight, r.ok()?))).collect();
    let pool = merge(sources, &chart(s, apple).await);
    tracing::info!("Radio {radio_id} : {} playlists d'éditeurs, {} titres", chosen.len(), pool.len());
    Ok(pool)
}

/// Une sélection de `limit` titres du réservoir de la radio ; `None` : pas de thème, ou réservoir trop maigre.
pub async fn tracks(s: &AppState, radio_id: &str, limit: usize) -> Option<Vec<TrackInfo>> {
    pooled(s, radio_id, |pool| (pool.len() >= limit).then(|| draw(pool, limit))).await
}

/// Les `limit` titres les mieux notés du réservoir (covers des radios).
pub async fn best(s: &AppState, radio_id: &str, limit: usize) -> Option<Vec<TrackInfo>> {
    pooled(s, radio_id, |pool| (!pool.is_empty()).then(|| pool.iter().take(limit).map(|(_, t)| t.clone()).collect())).await
}

/// Le réservoir de la radio, bâti au besoin ; `None` : pas de thème, ou rien à en tirer.
async fn pooled(s: &AppState, radio_id: &str, pick: impl FnOnce(&Scored) -> Option<Vec<TrackInfo>>) -> Option<Vec<TrackInfo>> {
    let (id, query, apple) = THEMES.iter().copied().find(|t| t.0 == radio_id)?;
    let slot: Slot = POOLS.lock().unwrap().entry(id).or_default().clone();
    let mut held = slot.lock().await;
    if held.as_ref().is_none_or(|(at, _)| at.elapsed() >= TTL) {
        match build(s, id, query, apple).await {
            Ok(pool) if !pool.is_empty() => *held = Some((Instant::now(), pool)),
            Ok(_) => {}
            Err(e) => tracing::warn!("Radio {id} : playlists indisponibles ({e})"),
        }
    }
    let (_, pool) = held.as_ref()?;
    pick(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str) -> TrackInfo {
        serde_json::from_value(serde_json::json!({"source": "deezer", "source_id": title, "title": title, "artist": artist})).unwrap()
    }

    #[test]
    fn notes_et_tirage() {
        assert_eq!(key("Héros (feat. X) - Remix", "PNL & Co"), "heros|pnl");
        let pool = merge(vec![(1.0, vec![t("A", "x"), t("B", "y"), t("A", "x")]), (0.7, vec![t("B (Live)", "y")])], &HashSet::from([key("A", "x")]));
        assert_eq!(pool.iter().map(|(s, t)| (t.title.as_str(), *s)).collect::<Vec<_>>(), [("A", 2.5), ("B", 1.7)]);
        // Trois titres d'un même artiste : deux au plus, jamais à la suite quand un autre est disponible.
        let pool: Scored = ["1", "2", "3"].iter().map(|n| (1.0, t(n, "x"))).chain([(1.0, t("4", "y")), (1.0, t("5", "z"))]).collect();
        for _ in 0..50 {
            let drawn = draw(&pool, 25);
            assert!(drawn.iter().filter(|t| t.artist == "x").count() <= 2);
            assert!(drawn.windows(2).all(|w| w[0].artist != w[1].artist), "{:?}", drawn.iter().map(|t| &t.artist).collect::<Vec<_>>());
        }
    }
}
