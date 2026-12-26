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
    models::{AlbumInfo, ArtistInfo, TrackInfo},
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

// -- Recherche façon Apple Music -------------------------------------------------
//
// Miroir de `app/services/search_rank.py` : mêmes seuils, mêmes tests.

/// Artistes demandés à la source avant le tri : les inconnus en partent, il doit rester de quoi remplir la liste.
pub const ARTIST_POOL: usize = 25;
/// Un artiste suivi par au moins autant de monde peut mener la recherche (ses titres et albums d'abord).
const LEAD_FANS: i64 = 100_000;

/// Le nom, mot à mot, commence par la saisie (« aya » → « Aya Nakamura », « schulz » → « Robin Schulz »).
fn word_prefix(query: &str, name: &str) -> bool {
    let wanted = artist_key(query);
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).map(artist_key).filter(|w| !w.is_empty()).collect();
    !wanted.is_empty() && (0..words.len()).any(|i| words[i..].concat().starts_with(&wanted))
}

/// Le nom entier figure dans la saisie (« ninho jefe » → Ninho).
fn named_in(query: &str, name: &str) -> bool {
    let wanted = artist_key(name);
    let words: Vec<String> = query.split(|c: char| !c.is_alphanumeric()).map(artist_key).filter(|w| !w.is_empty()).collect();
    wanted.chars().count() >= 3 && (0..words.len()).any(|i| (i + 1..=words.len()).any(|j| words[i..j].concat() == wanted))
}

/// Les artistes d'une recherche : le bon d'abord, sans les homonymes et inconnus que personne ne cherche.
///
/// - l'artiste du nom exact mène, sauf si un artiste cent fois plus suivi commence par la saisie (« aya » → Aya Nakamura) ;
/// - puis les noms qui commencent par la saisie, les noms ressemblants, et enfin les artistes proches donnés par la source,
///   seulement quand la saisie vise un artiste connu (« la mala est » est un titre : aucun artiste n'a à sortir) ;
/// - plus le nom est loin de la saisie, plus il faut être suivi pour rester. Un nom tapé (presque) en entier reste toujours :
///   un artiste confidentiel se trouve en écrivant son nom.
pub fn tidy_artists(query: &str, artists: Vec<ArtistInfo>) -> Vec<ArtistInfo> {
    let wanted = artist_key(query);
    if wanted.is_empty() {
        return artists;
    }
    let fans = |a: &ArtistInfo| a.fans.unwrap_or(0);
    let best = artists.iter().map(fans).max().unwrap_or(0);
    let exact = artists.iter().filter(|a| artist_key(&a.name) == wanted).map(fans).max();
    // Tapé en entier, un artiste très suivi éclipse ses quasi-homonymes (Gazo et « Gazoz »).
    let shade = exact.filter(|n| *n >= LEAD_FANS).unwrap_or(0);
    let mut seen_exact = false;
    let mut ranked: Vec<(u8, i64, ArtistInfo)> = Vec::new();
    for a in rank_artists(query, artists) {
        let (key, n) = (artist_key(&a.name), fans(&a));
        let near = name_similarity(query, &a.name);
        let (tier, floor) = if key == wanted {
            // Les homonymes : le plus suivi, et ceux qui comptent à côté de lui.
            let floor = if seen_exact { (exact.unwrap_or(0) / 20).max(1_000.min(best / 200)) } else { 0 };
            seen_exact = true;
            (0, floor)
        } else if near >= 0.9 {
            (1, shade / 20)
        } else if word_prefix(query, &a.name) {
            (1, (1_000.min(best / 200)).max(shade / if whole_words(query, &a.name) { 100 } else { 20 }))
        } else if near >= ARTIST_MATCH_RATIO || named_in(query, &a.name) {
            (2, (5_000.min(best / 200)).max(shade / 20))
        } else {
            (3, 20_000.min(best / 50))
        };
        if a.fans.is_none() || n >= floor {
            // Ressemblants et proches gardent l'ordre de la source.
            ranked.push((tier, if tier <= 1 { -n } else { 0 }, a));
        }
    }
    if !ranked.iter().any(|(tier, _, a)| *tier <= 2 && (a.fans.is_none() || fans(a) >= LEAD_FANS)) {
        ranked.retain(|(tier, _, _)| *tier <= 2);
    }
    ranked.sort_by_key(|(tier, n, _)| (*tier, *n));
    let star = ranked.iter().position(|(tier, n, _)| *tier == 1 && -n >= LEAD_FANS && exact.is_some_and(|e| -n >= 100 * e));
    if let Some(i) = star {
        let star = ranked.remove(i);
        ranked.insert(0, star);
        // L'homonyme exact presque inconnu ne garde pas la deuxième place.
        if ranked[1].0 == 0 && fans(&ranked[1].2) < 5_000 {
            let unknown = ranked.remove(1);
            ranked.push(unknown);
        }
    }
    ranked.into_iter().map(|(_, _, a)| a).collect()
}

/// La saisie est le début du nom, mots entiers (« nina » → « Nina Simone », pas « Ninajirachi »).
fn whole_words(query: &str, name: &str) -> bool {
    let (wanted, mut start) = (artist_key(query), String::new());
    name.split(|c: char| !c.is_alphanumeric()).any(|w| {
        start.push_str(&artist_key(w));
        start == wanted
    })
}

/// L'artiste que vise la saisie, s'il est connu : nom exact, presque exact, ou premier(s) mot(s) entier(s) de son nom.
pub fn lead_artist<'a>(query: &str, ranked: &'a [ArtistInfo]) -> Option<&'a ArtistInfo> {
    let first = ranked.first().filter(|a| a.fans.unwrap_or(0) >= LEAD_FANS)?;
    (whole_words(query, &first.name) || name_similarity(query, &first.name) >= ARTIST_MATCH_RATIO).then_some(first)
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).map(artist_key).filter(|w| !w.is_empty()).collect()
}

/// Une saisie de plusieurs mots dont un résultat au moins les porte tous (« la melo est gangx ») : ceux qui n'en ont pas la
/// moitié sont hors sujet et sortent, les complets passent devant. Sans résultat complet (faute de frappe) ou avec un artiste visé, rien ne bouge.
fn on_topic<T>(query: &str, lead: Option<&ArtistInfo>, items: Vec<T>, text: impl Fn(&T) -> String) -> Vec<T> {
    let wanted = words(query);
    if lead.is_some() || wanted.len() < 2 {
        return items;
    }
    let hits: Vec<usize> = items
        .iter()
        .map(|item| {
            let have = words(&text(item));
            // Le dernier mot est peut-être en cours de frappe : son début suffit. Les autres comptent entiers (« est » n'est pas « Estação »).
            wanted.iter().enumerate().filter(|(i, w)| have.iter().any(|h| h == *w || (i + 1 == wanted.len() && h.starts_with(w.as_str())))).count()
        })
        .collect();
    if !hits.contains(&wanted.len()) {
        return items;
    }
    let mut kept: Vec<(T, usize)> = items.into_iter().zip(hits).filter(|(_, n)| 2 * n >= wanted.len()).collect();
    kept.sort_by_key(|(_, n)| *n < wanted.len());
    kept.into_iter().map(|(item, _)| item).collect()
}

/// Les titres de l'artiste visé d'abord, puis les autres (ses featurings, les homonymes), et les titres presque jamais écoutés
/// à la fin. Un tube qui porte exactement le nom cherché
/// (« Genesis » de Justice, plus écouté que ceux du groupe) reste devant.
pub fn rank_tracks(query: &str, lead: Option<&ArtistInfo>, tracks: Vec<TrackInfo>) -> Vec<TrackInfo> {
    let tracks = on_topic(query, lead, tracks, |t| format!("{} {} {}", t.title, t.artist, t.album.as_deref().unwrap_or("")));
    let wanted = artist_key(query);
    let heard = |t: &TrackInfo| t.popularity.unwrap_or(0);
    let own = |t: &TrackInfo| lead.is_some_and(|a| t.artist_source_id.as_deref() == Some(a.source_id.as_str()));
    let best = tracks.iter().map(heard).max().unwrap_or(0);
    let own_best = tracks.iter().filter(|t| own(t)).map(heard).max().unwrap_or(0);
    let mut tracks: Vec<(u8, TrackInfo)> = tracks
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let exact = core_title(&t.title) == wanted;
            let unknown = t.popularity.is_some() && heard(&t) < best / 10;
            let tier = match lead {
                Some(_) if exact && heard(&t) >= own_best => 0,
                Some(_) if own(&t) => 1,
                // Sans artiste visé, le premier résultat est celui de `tidy_results` : on n'y touche pas.
                None if i == 0 || (exact && !unknown) => 0,
                _ if unknown => 3,
                _ => 2,
            };
            (tier, t)
        })
        .collect();
    tracks.sort_by_key(|(tier, _)| *tier);
    tracks.into_iter().map(|(_, t)| t).collect()
}

/// Les albums de l'artiste visé et ceux qui portent le nom cherché d'abord ; une même édition publiée deux fois ne sort
/// qu'une fois (la plus complète) ; les homonymes inconnus de l'artiste visé passent à la fin.
pub fn rank_albums(query: &str, lead: Option<&ArtistInfo>, albums: Vec<AlbumInfo>) -> Vec<AlbumInfo> {
    let albums = on_topic(query, lead, albums, |a| format!("{} {}", a.title, a.artist));
    let wanted = artist_key(query);
    let mut kept: Vec<AlbumInfo> = Vec::new();
    for a in albums {
        let same = |k: &&mut AlbumInfo| {
            artist_key(&k.title) == artist_key(&a.title) && artist_key(&k.artist) == artist_key(&a.artist) && k.record_type == a.record_type
        };
        match kept.iter_mut().find(same) {
            Some(k) if a.track_count > k.track_count => *k = a,
            Some(_) => {}
            None => kept.push(a),
        }
    }
    kept.sort_by_key(|a| {
        let own = lead.is_some_and(|l| a.artist_source_id.as_deref() == Some(l.source_id.as_str()));
        let (title, artist) = (core_title(&a.title), artist_key(&a.artist));
        if own || (title == wanted && artist != wanted) {
            0
        } else if artist == wanted {
            if lead.is_some() { 3 } else { 1 }
        } else if word_prefix(query, &a.title) || word_prefix(query, &a.artist) {
            1
        } else {
            2
        }
    });
    kept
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

    fn artist(id: &str, name: &str, fans: i64) -> ArtistInfo {
        ArtistInfo { source: "deezer".into(), source_id: id.into(), name: name.into(), picture_url: None, fans: Some(fans) }
    }

    fn names(query: &str, found: &[(&str, i64)]) -> Vec<String> {
        tidy_artists(query, found.iter().map(|(n, f)| artist(n, n, *f)).collect()).into_iter().map(|a| a.name).collect()
    }

    // Relevés sur Deezer en décembre 2026.
    #[test]
    fn les_inconnus_ne_polluent_pas_la_recherche() {
        let gazo = [("Gazo", 2_247_494), ("Ninho", 9_167_466), ("GAZO", 84), ("gazo", 97), ("Gazoz", 1_500), ("Kai Du M", 6_639), ("LVZ", 114_270)];
        assert_eq!(names("gazo", &gazo), ["Gazo", "Ninho", "LVZ"]);
        let aya = [("Aya Nakamura", 2_841_559), ("Anitta", 7_434_135), ("AYA", 118), ("aya", 1_302), ("Aya", 35)];
        assert_eq!(names("aya", &aya), ["Aya Nakamura", "Anitta", "aya"]);
        assert_eq!(names("nina", &[("Nina Simone", 2_573_041), ("Nina", 3_449), ("NINA ", 69), ("Nina Nesbitt", 43_694)]), ["Nina Simone", "Nina Nesbitt", "Nina"]);
        assert_eq!(names("favé", &[("Favé", 509_013), ("FAVE", 45_135), ("Dave", 548_240), ("Fave", 18)]), ["Favé", "FAVE", "Dave"]);
    }

    #[test]
    fn un_nom_ecrit_en_entier_se_trouve_toujours() {
        assert_eq!(names("ziakhus", &[("Ziak", 638_684), ("Ziakhus", 56)]), ["Ziakhus", "Ziak"]);
        assert_eq!(names("eiak", &[("Ziak", 638_684), ("Sia", 9_000_000)])[0], "Ziak");
        assert_eq!(names("ninho jefe", &[("Ninho", 9_167_466)]), ["Ninho"]);
    }

    #[test]
    fn un_titre_cherche_ne_sort_pas_d_artistes_hors_sujet() {
        assert!(names("la mala est", &[("Mulatu Astatke", 58_801), ("La mala times", 17), ("Calle 13", 1_259_559)]).is_empty());
    }

    #[test]
    fn les_titres_de_l_artiste_vise_d_abord() {
        let own = |title: &str, id: &str, heard: i64| {
            let mut t = track(title, id);
            (t.artist_source_id, t.popularity) = (Some(id.into()), Some(heard));
            t
        };
        let titles = |v: Vec<TrackInfo>| v.into_iter().map(|t| t.title).collect::<Vec<_>>();
        let genesis = [artist("g", "Genesis", 900_000)];
        let found = || vec![own("Genesis", "justice", 900), own("Autre", "x", 850), own("Mama", "g", 700), own("Genesis", "inconnu", 20)];
        assert_eq!(titles(rank_tracks("genesis", lead_artist("genesis", &genesis), found())), ["Genesis", "Mama", "Autre", "Genesis"]);
        assert!(lead_artist("music sounds", &[artist("m", "Music Sounds", 40)]).is_none());
        assert_eq!(titles(rank_tracks("autre chose", None, vec![own("A", "a", 900), own("B", "b", 10), own("C", "c", 500)])), ["A", "C", "B"]);
        // Un album écrit en entier : ses titres d'abord, puis ce qui s'en approche.
        let on = |title: &str, album: &str| TrackInfo { album: Some(album.into()), ..own(title, "x", 500) };
        let songs = vec![on("La mélo du quartier", "Mon berger"), on("Lady Mélody", "Mon paradis"), on("SOBAD", "LA MELO EST GANGX")];
        assert_eq!(titles(rank_tracks("la melo est gangx", None, songs)), ["SOBAD", "La mélo du quartier"]);
    }

    #[test]
    fn les_albums_de_l_artiste_vise_d_abord() {
        let album = |title: &str, artist: &str, id: &str, n: i64| AlbumInfo {
            artists: Vec::new(),
            source: "deezer".into(), source_id: title.into(), title: title.into(), artist: artist.into(), artist_source_id: Some(id.into()),
            year: None, cover_url: None, track_count: Some(n), duration_seconds: None, tracks: Vec::new(), record_type: Some("album".into()),
            release_date: None,
        };
        let sch = [artist("s", "SCH", 3_014_312)];
        let out = rank_albums("sch", lead_artist("sch", &sch), vec![
            album("School", "Madonna", "m", 2), album("Perdu", "Sch", "inconnu", 3), album("A7", "SCH", "s", 14), album("A7", "SCH", "s", 16),
        ]);
        assert_eq!(out.iter().map(|a| (a.title.as_str(), a.track_count.unwrap())).collect::<Vec<_>>(), [("A7", 16), ("School", 2), ("Perdu", 3)]);
        // Un album écrit en entier : les albums sans rapport ne sortent plus.
        let found = |q: &str| {
            let all = vec![
                album("LA MELO EST GANGX", "Gazo", "g", 13), album("LA MELO EST DANS LA BOUNCE", "Genezio", "n", 1),
                album("Estação Melodia", "Luiz Melodia", "l", 12), album("Megőrülök Érted", "Mystery Gang", "y", 9),
            ];
            rank_albums(q, None, all).into_iter().map(|a| a.title).collect::<Vec<_>>()
        };
        assert_eq!(found("la melo est gangx"), ["LA MELO EST GANGX", "LA MELO EST DANS LA BOUNCE"]);
        assert_eq!(found("la mello est gangz").len(), 4);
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
