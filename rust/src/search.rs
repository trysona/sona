//! Recherche : `app/services/search.py`, `artist_search.py`, `query_cache.py`.
//! Seule la partie Deezer est portée ; iTunes et YouTube Music restent à Python.

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::Rng;
use regex::Regex;
use sqlx::SqlitePool;

use crate::{
    deezer::artist_key,
    models::{ArtistInfo, TrackInfo},
};

/// Ressemblance minimale entre la saisie et un nom d'artiste (« eiak » → Ziak = 0,75).
pub const ARTIST_MATCH_RATIO: f64 = 0.7;
/// Titres populaires lus pour paginer dedans quand la saisie est un nom d'artiste.
pub const FALLBACK_POOL: usize = 40;

// -- difflib.SequenceMatcher(None, a, b).ratio() --------------------------------

/// Plus long bloc commun, à égalité le premier dans `a` puis dans `b` (règle de difflib).
fn longest_match(a: &[char], b: &[char], (alo, ahi): (usize, usize), (blo, bhi): (usize, usize)) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0);
    let mut prev = vec![0usize; bhi + 1];
    for i in alo..ahi {
        let mut cur = vec![0usize; bhi + 1];
        for j in blo..bhi {
            if a[i] == b[j] {
                let k = prev[j] + 1;
                cur[j + 1] = k;
                if k > bestsize {
                    (besti, bestj, bestsize) = (i + 1 - k, j + 1 - k, k);
                }
            }
        }
        prev = cur;
    }
    (besti, bestj, bestsize)
}

fn matching(a: &[char], b: &[char], arange: (usize, usize), brange: (usize, usize)) -> usize {
    let (i, j, k) = longest_match(a, b, arange, brange);
    if k == 0 {
        return 0;
    }
    k + matching(a, b, (arange.0, i), (brange.0, j)) + matching(a, b, (i + k, arange.1), (j + k, brange.1))
}

/// `SequenceMatcher(None, a, b).ratio()` (sans « autojunk » : les noms font moins de 200 caractères).
pub fn ratio(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    2.0 * matching(&a, &b, (0, a.len()), (0, b.len())) as f64 / total as f64
}

pub fn name_similarity(query: &str, name: &str) -> f64 {
    let (a, b) = (artist_key(query), artist_key(name));
    if a.is_empty() || b.is_empty() { 0.0 } else { ratio(&a, &b) }
}

/// Homonymes exacts d'abord, du plus suivi au moins suivi ; le reste garde l'ordre de la source.
pub fn rank_artists(query: &str, artists: Vec<ArtistInfo>) -> Vec<ArtistInfo> {
    let wanted = artist_key(query);
    if wanted.is_empty() {
        return artists;
    }
    let (mut exact, others): (Vec<_>, Vec<_>) = artists.into_iter().partition(|a| artist_key(&a.name) == wanted);
    exact.sort_by_key(|a| std::cmp::Reverse(a.fans.unwrap_or(0)));
    exact.extend(others);
    exact
}

// -- Résultats plus propres ------------------------------------------------------

static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(live|remix|rmx|acoustic|acoustique|unplugged|instrumental|karaoke|cover|sped\s*up|slowed|nightcore|extended|a\s*cappella|acapella|demo)\b",
    )
    .unwrap()
});
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[].*?[)\]]").unwrap());
static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[-–—]\s").unwrap());
static FEAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:feat|ft)\.?\s.*$").unwrap());

/// Le titre sans « (feat. X) », « [Remastered] » ni « - Radio Edit ».
fn core_title(title: &str) -> String {
    let text = BRACKETS.replace_all(title, " ");
    let text = DASH.split(&text).next().unwrap_or("").to_owned();
    artist_key(&FEAT.replace_all(&text, " "))
}

fn versions(title: &str) -> Vec<String> {
    let mut v: Vec<String> =
        VERSION.captures_iter(title).map(|c| c[1].to_lowercase().split_whitespace().collect()).collect();
    v.sort();
    v.dedup();
    v
}

/// Une même chanson (album, single, compilation) ne sort qu'une fois ; le titre qui porte
/// exactement le nom cherché passe devant (l'ordre de popularité est conservé).
pub fn tidy_results(query: &str, tracks: Vec<TrackInfo>) -> Vec<TrackInfo> {
    let mut seen = HashSet::new();
    let kept: Vec<TrackInfo> = tracks
        .into_iter()
        .filter(|t| {
            let first = t.artist.split(',').next().unwrap_or("");
            seen.insert((core_title(&t.title), artist_key(first), versions(&t.title)))
        })
        .collect();
    let wanted = artist_key(query);
    if wanted.is_empty() {
        return kept;
    }
    let is_exact = |t: &TrackInfo| core_title(&t.title) == wanted && versions(&t.title).is_empty();
    let (mut exact, mut rest): (Vec<_>, Vec<_>) = kept.into_iter().partition(is_exact);
    // Le titre exact passe devant, sauf s'il est au moins deux fois moins écouté que le titre qui commence par la saisie :
    // « music sounds » mène au tube de Stardust et non à un « Music Sounds » obscur.
    let tube = match (rest.first(), exact.first()) {
        (Some(lead), Some(anchor)) => {
            matches!((lead.popularity, anchor.popularity), (Some(l), Some(a)) if l >= 2 * a) && core_title(&lead.title).starts_with(&wanted)
        }
        _ => false,
    };
    if tube {
        exact.insert(0, rest.remove(0));
    }
    exact.extend(rest);
    exact
}

// -- Artistes d'archive ----------------------------------------------------------

/// Artistes à identités (leur fiche ne vient que des fichiers ajoutés) et tous leurs noms.
pub struct Archives {
    ids: HashSet<(String, String)>,
    names: HashSet<String>,
}

impl Archives {
    pub async fn load(db: &SqlitePool) -> Result<Self, sqlx::Error> {
        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT source, source_id, name FROM artist_personas").fetch_all(db).await?;
        Ok(Archives {
            names: rows.iter().map(|r| artist_key(&r.2)).collect(),
            ids: rows.into_iter().map(|r| (r.0, r.1)).collect(),
        })
    }

    pub fn keep_tracks(&self, tracks: Vec<TrackInfo>) -> Vec<TrackInfo> {
        if self.ids.is_empty() && self.names.is_empty() {
            return tracks;
        }
        tracks
            .into_iter()
            .filter(|t| {
                t.source == "exclusive"
                    || !(self.ids.contains(&(t.source.clone(), t.artist_source_id.clone().unwrap_or_default()))
                        || t.artist.split(',').any(|p| self.names.contains(&artist_key(p))))
            })
            .collect()
    }

    pub fn keep_artists(&self, artists: Vec<ArtistInfo>) -> Vec<ArtistInfo> {
        artists
            .into_iter()
            .filter(|a| !self.ids.contains(&(a.source.clone(), a.source_id.clone())) && !self.names.contains(&artist_key(&a.name)))
            .collect()
    }

    pub fn keep_album_artist(&self, artist: &str) -> bool {
        !self.names.contains(&artist_key(artist))
    }
}

// -- Cache des recherches (query_id) ---------------------------------------------

const QUERY_TTL: Duration = Duration::from_secs(3600);

#[derive(Clone)]
pub struct CachedQuery {
    pub text: String,
    /// Source qui a répondu : renseignée à la première page pour que la pagination reste au même catalogue.
    pub provider: Option<&'static str>,
}

#[derive(Default)]
pub struct QueryCache(Mutex<HashMap<String, (Instant, CachedQuery)>>);

impl QueryCache {
    pub fn put(&self, query: CachedQuery) -> String {
        let mut store = self.0.lock().unwrap();
        let now = Instant::now();
        store.retain(|_, (exp, _)| *exp >= now);
        let mut bytes = [0u8; 6];
        rand::rng().fill_bytes(&mut bytes);
        let id = URL_SAFE_NO_PAD.encode(bytes);
        store.insert(id.clone(), (now + QUERY_TTL, query));
        id
    }

    pub fn get(&self, id: &str) -> Option<CachedQuery> {
        let mut store = self.0.lock().unwrap();
        match store.get(id) {
            Some((exp, q)) if *exp >= Instant::now() => Some(q.clone()),
            Some(_) => {
                store.remove(id);
                None
            }
            None => None,
        }
    }

    pub fn set_provider(&self, id: &str, provider: &'static str) {
        if let Some((_, q)) = self.0.lock().unwrap().get_mut(id) {
            q.provider.get_or_insert(provider);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str) -> TrackInfo {
        serde_json::from_value(serde_json::json!({
            "source": "deezer", "source_id": title, "title": title, "artist": artist, "album": null, "year": null,
            "duration_seconds": null, "cover_url": null, "artist_source_id": null, "album_source_id": null,
            "preview_url": null, "isrc": null, "bpm": null, "disc_number": null, "track_number": null,
        }))
        .unwrap()
    }

    #[test]
    fn ratio_comme_difflib() {
        // Valeurs lues sur Python : SequenceMatcher(None, a, b).ratio()
        assert_eq!(ratio("eiak", "ziak"), 0.75);
        assert_eq!(ratio("abcd", "abcd"), 1.0);
        assert_eq!(ratio("", ""), 1.0);
        assert!((ratio("ninho", "nino") - 8.0 / 9.0).abs() < 1e-12);
        assert!((ratio("wikipedia", "wikimedia") - 16.0 / 18.0).abs() < 1e-12);
        assert_eq!(name_similarity("Ziak", "ZIAK!"), 1.0);
    }

    #[test]
    fn titres_propres() {
        let out = tidy_results(
            "Alors on danse",
            vec![
                track("Alors on danse (Remix)", "Stromae"),
                track("Alors on danse - Radio Edit", "Stromae"),
                track("Alors on danse", "Stromae"),
                track("Alors on danse [Remastered]", "Stromae, X"),
                track("Autre", "Stromae"),
            ],
        );
        let titles: Vec<&str> = out.iter().map(|t| t.title.as_str()).collect();
        // « Radio Edit » = même chanson que la première version non remixée ; l'exact passe devant.
        assert_eq!(titles, ["Alors on danse - Radio Edit", "Alors on danse (Remix)", "Autre"]);
    }
}

// -- Suggestions pendant la frappe -----------------------------------------------

const SUGGEST_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, serde::Serialize)]
pub struct Suggestion {
    pub kind: &'static str,
    pub text: String,
    pub subtitle: Option<String>,
    pub picture_url: Option<String>,
    pub source: String,
    pub source_id: String,
    pub artist_source_id: Option<String>,
}

/// Suggestions gardées 1 min (la liste se redemande à chaque frappe).
#[derive(Default)]
pub struct SuggestCache(Mutex<HashMap<String, (Instant, Vec<Suggestion>)>>);

impl SuggestCache {
    pub fn get(&self, key: &str) -> Option<Vec<Suggestion>> {
        self.0.lock().unwrap().get(key).filter(|(t, _)| t.elapsed() < SUGGEST_TTL).map(|(_, v)| v.clone())
    }

    pub fn put(&self, key: String, value: Vec<Suggestion>) {
        let mut store = self.0.lock().unwrap();
        if store.len() > 300 {
            store.clear();
        }
        store.insert(key, (Instant::now(), value));
    }
}

#[cfg(test)]
mod tests_tube {
    use super::*;

    #[test]
    fn le_tube_passe_devant_un_titre_exact_obscur() {
        let track = |title: &str, popularity: i64| {
            let mut t: TrackInfo = serde_json::from_value(serde_json::json!({"source": "deezer", "source_id": title, "title": title, "artist": title})).unwrap();
            t.popularity = Some(popularity);
            t
        };
        let titles = |v: Vec<TrackInfo>| v.into_iter().map(|t| t.title).collect::<Vec<_>>();
        let results = |exact: i64| vec![track("Music Sounds Better With You", 800), track("Music Sounds", exact)];
        assert_eq!(titles(tidy_results("music sounds", results(100))), ["Music Sounds Better With You", "Music Sounds"]);
        assert_eq!(titles(tidy_results("music sounds", results(500))), ["Music Sounds", "Music Sounds Better With You"]);
    }
}
