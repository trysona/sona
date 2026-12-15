//! Choix de la source audio d'un morceau : notes, rejets, classement des candidats
//! (`app/services/resolver.py`). Logique **pure** : les recherches (YouTube Music, yt-dlp, SoundCloud)
//! restent à Python tant que le groupe lecture n'a pas basculé. Vérifiée en différentiel contre le Python
//! sur un corpus (`tests/fixtures/resolver_cases.json`, généré par `tests/gen_resolver_fixture.py`).

// Pas encore branché à une route : le groupe lecture bascule d'un bloc (étape 3b suite).
#![allow(dead_code)]

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class};

use crate::{models::TrackInfo, search::ratio};

const ACCEPT_SCORE: f64 = 0.35;
const ACCEPT_TITLE_SIMILARITY: f64 = 0.72;
const ARTIST_SIMILARITY: f64 = 0.75;
const DURATION_TOLERANCE: f64 = 7.0;
const DURATION_TOLERANCE_RATIO: f64 = 0.03;
const OFFICIAL_DURATION_TOLERANCE: f64 = 15.0;
const OFFICIAL_DURATION_TOLERANCE_RATIO: f64 = 0.08;
pub const AUDIO_TRACK_TYPE: &str = "MUSIC_VIDEO_TYPE_ATV";
pub const MUSIC_VIDEO_TYPE: &str = "MUSIC_VIDEO_TYPE_OMV";

fn rx(p: &str) -> Regex {
    Regex::new(p).expect("regex du résolveur")
}

/// `(?<!\w)(?:p)(?!\w)` de Python : mots entiers. Équivalent à `\b…\b` tant que le motif commence et
/// finit par un caractère de mot, ce qui est le cas de tous ceux de ce module.
fn word(p: &str) -> Regex {
    rx(&format!(r"\b(?:{p})\b"))
}

static FEAT: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)\(feat\.?[^)]*\)|\[feat\.?[^\]]*\]|feat\.?.*$"));
static PARENS: LazyLock<Regex> = LazyLock::new(|| rx(r"\([^)]*\)|\[[^\]]*\]"));
static PUNCT: LazyLock<Regex> = LazyLock::new(|| rx(r"[^\w\s]"));
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"(?i)\b(remaster(ed)?|radio edit|album version|single version|explicit|clean|official (music )?video|lyric video|audio|hd|hq|mono|stereo|bonus track)\b|\b\d{4} (remaster|version)\b")
});
static ARTIST_SEP: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)\s*(?:,|&|\+|/|\bx\b|\bfeat\.?|\bft\.?|\bwith\b)\s*"));
static CHANNEL_SUFFIX: LazyLock<Regex> = LazyLock::new(|| rx(r"(?:\s*(?:official|officiel|officielle|music|musique|topic|vevo))+$"));
static CLIP: LazyLock<Regex> = LazyLock::new(|| {
    word(r"clip|music\s+video|official\s+video|vid[ée]o\s+officielle|video\s+officielle|visualizer|court[\s-]*m[ée]trage|short\s+film")
});
static SECONDARY_UPLOAD: LazyLock<Regex> = LazyLock::new(|| word(r"lyrics?|paroles|letra|tradu\w*|translat\w*"));
static FEAT_WORD: LazyLock<Regex> = LazyLock::new(|| word(r"feat|ft|featuring"));

/// Versions qui ne sont pas l'enregistrement demandé (jamais retenues, sauf si la référence en est une).
static DERIVATIVES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    vec![
        ("instrumental", word(r"instrumental|instru|karaoke|type\s*beat")),
        ("remix", word(r"remix|rmx|bootleg|mashup")),
        ("accéléré/ralenti", word(r"slowed|reverb|sped\s+up|speed\s+up|nightcore|8d|bass\s+boosted")),
        ("reprise", word(r"cover|reprise")),
        ("acoustique", word(r"acoustic|acoustique|unplugged")),
        ("live", word(r"live|concert")),
        ("version longue", word(r"extended|club\s+mix")),
        ("a cappella", word(r"a\s*cappella|acapella|vocals?\s+only|drumless")),
        ("lo-fi", word(r"lo\s*fi")),
        ("hauteur modifiée", word(r"\d{3}\s*hz")),
        ("hors musique", word(r"making\s+of|reaction|react|tutorial|tuto|lesson|amv|backing\s+track|back\s+track")),
    ]
});

const FILLER_WORDS: [&str; 21] = [
    "official", "officiel", "officielle", "video", "clip", "music", "musique", "audio", "lyrics", "lyric", "paroles", "letra", "visualizer", "hd", "hq", "4k",
    "by", "ft", "featuring", "topic", "vevo",
];

#[derive(Clone, Debug)]
pub struct Candidate {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_seconds: Option<i64>,
    pub cover_url: Option<String>,
    pub is_song: bool,
    pub video_type: Option<String>,
    /// Identifiant YouTube Music de l'artiste principal (ouvre une vraie fiche artiste).
    pub artist_id: Option<String>,
    /// « youtube » ou « soundcloud ».
    pub platform: String,
    /// Adresse à passer à yt-dlp ; à défaut, la vidéo YouTube.
    pub url: Option<String>,
}

impl Candidate {
    fn is_audio_track(&self) -> bool {
        self.video_type.as_deref() == Some(AUDIO_TRACK_TYPE)
    }
}

fn normalize(text: &str) -> String {
    let text = FEAT.replace_all(text, "");
    let text = NOISE.replace_all(&text, "");
    let text = PUNCT.replace_all(&text.to_lowercase(), " ").into_owned();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Titre débarrassé de ses parenthèses (versions, remixes, « feat. »).
fn core_title(title: &str) -> String {
    let core = normalize(&PARENS.replace_all(title, " "));
    if core.is_empty() { normalize(title) } else { core }
}

/// Minuscules sans accents ni ponctuation, pour repérer des mots entiers.
fn plain(text: &str) -> String {
    let stripped: String = text.to_lowercase().nfkd().filter(|c| canonical_combining_class(*c) == 0).collect();
    PUNCT.replace_all(&stripped, " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `phrase` apparaît dans `text` en mots entiers (« menace » n'est pas dans « menacesantana »).
fn mentions(text: &str, phrase: &str) -> bool {
    if phrase.is_empty() {
        return false;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(i) = text[from..].find(phrase) {
        let at = from + i;
        let before_ok = text[..at].chars().next_back().is_none_or(|c| !is_word(c));
        let after_ok = text[at + phrase.len()..].chars().next().is_none_or(|c| !is_word(c));
        if before_ok && after_ok {
            return true;
        }
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

fn version_labels(texts: &[Option<&str>]) -> HashSet<&'static str> {
    let plain = plain(&texts.iter().flatten().copied().collect::<Vec<_>>().join(" "));
    DERIVATIVES.iter().filter(|(_, re)| re.is_match(&plain)).map(|(l, _)| *l).collect()
}

fn derivative_labels(track: &TrackInfo, c: &Candidate) -> Vec<&'static str> {
    let reference = version_labels(&[Some(&track.title), track.album.as_deref()]);
    let mut labels: Vec<&'static str> = version_labels(&[Some(&c.title), c.album.as_deref()]).difference(&reference).copied().collect();
    labels.sort_unstable();
    labels
}

fn artist_names(track: &TrackInfo) -> Vec<String> {
    let mut names = vec![plain(&track.artist)];
    names.extend(ARTIST_SEP.split(&track.artist).map(plain));
    let mut seen = HashSet::new();
    names.into_iter().filter(|n| !n.is_empty() && n != "artiste inconnu" && seen.insert(n.clone())).collect()
}

fn channel_names(c: &Candidate) -> Vec<String> {
    let parts = std::iter::once(c.artist.as_str()).chain(ARTIST_SEP.split(&c.artist));
    let mut seen = HashSet::new();
    parts.map(|p| CHANNEL_SUFFIX.replace(&plain(p), "").trim().to_owned()).filter(|n| !n.is_empty() && seen.insert(n.clone())).collect()
}

/// La chaîne du résultat est l'artiste du morceau (« Queen Official » oui, « PNL SPAIN » non).
pub(crate) fn is_by_artist(track: &TrackInfo, c: &Candidate) -> bool {
    let channels = channel_names(c);
    artist_names(track).iter().any(|name| channels.iter().any(|ch| same_name(name, ch)))
}

/// Même nom, à une faute de frappe près. Un nom prolongé sans espace est un autre artiste :
/// « Gambi » n'est pas « Gambino » (le clip de Childish Gambino passait pour le sien).
fn same_name(name: &str, channel: &str) -> bool {
    if channel == name {
        return true;
    }
    let (short, long) = if name.len() <= channel.len() { (name, channel) } else { (channel, name) };
    if long.starts_with(short) && !long[short.len()..].starts_with(' ') {
        return false;
    }
    ratio(name, channel) >= ARTIST_SIMILARITY
}

fn artist_matches(track: &TrackInfo, c: &Candidate) -> bool {
    let names = artist_names(track);
    if names.is_empty() {
        return true;
    }
    let title = plain(&c.title);
    is_by_artist(track, c) || names.iter().any(|n| mentions(&title, n))
}

fn nonzero(d: Option<i64>) -> Option<i64> {
    d.filter(|d| *d != 0)
}

fn duration_gap(track: &TrackInfo, c: &Candidate) -> Option<i64> {
    Some((nonzero(track.duration_seconds)? - nonzero(c.duration_seconds)?).abs())
}

fn duration_ok(track: &TrackInfo, c: &Candidate) -> bool {
    let Some(gap) = duration_gap(track, c) else { return true };
    let d = track.duration_seconds.unwrap_or(0) as f64;
    let allowed = if c.is_song && is_by_artist(track, c) {
        OFFICIAL_DURATION_TOLERANCE.max(d * OFFICIAL_DURATION_TOLERANCE_RATIO)
    } else {
        DURATION_TOLERANCE.max(d * DURATION_TOLERANCE_RATIO)
    };
    gap as f64 <= allowed
}

/// Mots du titre YouTube qui ne viennent ni du titre, ni de l'artiste, ni de l'habillage habituel.
fn extra_words(track: &TrackInfo, c: &Candidate) -> usize {
    let words = |t: &str| -> HashSet<String> { plain(&normalize(t)).split_whitespace().map(str::to_owned).collect() };
    let mut known = words(&track.title);
    known.extend(words(&track.artist));
    known.extend(FILLER_WORDS.iter().map(|w| (*w).to_owned()));
    words(&c.title).difference(&known).count()
}

fn title_similarity(track: &TrackInfo, c: &Candidate) -> f64 {
    let (reference, cand) = (normalize(&track.title), normalize(&c.title));
    let mut best = ratio(&reference, &cand);
    let core_ref = core_title(&track.title);
    best = best.max(ratio(&core_ref, &core_title(&c.title)));
    if mentions(&cand, &core_ref) {
        best = best.max(0.9 - 0.05 * extra_words(track, c).saturating_sub(1) as f64);
    }
    best
}

pub fn score_candidate(track: &TrackInfo, c: &Candidate) -> f64 {
    let title_sim = title_similarity(track, c);
    let (ref_artist, cand_artist) = (normalize(&track.artist), normalize(&c.artist));
    let mut artist_sim = ratio(&ref_artist, &cand_artist);
    if !ref_artist.is_empty() && normalize(&c.title).contains(&ref_artist) {
        artist_sim = artist_sim.max(0.8);
    }
    let mut score = title_sim * 0.6 + artist_sim * 0.4;
    if let (Some(a), Some(b)) = (nonzero(track.duration_seconds), nonzero(c.duration_seconds)) {
        let diff = (a - b).abs();
        if diff <= 3 {
            score += 0.15;
        } else if diff <= 8 {
            score += 0.05;
        } else if diff > 20 {
            score -= 0.2;
        }
    }
    if c.is_song {
        score += 0.05;
    }
    let reference_title = plain(&track.title);
    if c.is_audio_track() {
        score += 0.12;
    } else if c.video_type.as_deref() == Some(MUSIC_VIDEO_TYPE) || (CLIP.is_match(&plain(&c.title)) && !CLIP.is_match(&reference_title)) {
        score -= 0.1;
    }
    if is_by_artist(track, c) {
        score += 0.05;
    }
    let candidate_title = plain(&c.title);
    if SECONDARY_UPLOAD.is_match(&candidate_title) && !SECONDARY_UPLOAD.is_match(&reference_title) {
        score -= 0.05;
    }
    if FEAT_WORD.is_match(&candidate_title) && !FEAT_WORD.is_match(&reference_title) {
        score -= 0.1;
    }
    score
}

/// Pourquoi un résultat ne peut pas être envoyé, ou `None` s'il le peut.
pub fn rejection_reason(track: &TrackInfo, c: &Candidate) -> Option<String> {
    let derived = derivative_labels(track, c);
    if !derived.is_empty() {
        return Some(format!("version dérivée ({})", derived.join(", ")));
    }
    if !artist_matches(track, c) {
        return Some("autre artiste".into());
    }
    if title_similarity(track, c) < ACCEPT_TITLE_SIMILARITY {
        return Some("titre différent".into());
    }
    if !duration_ok(track, c) {
        return Some("durée trop éloignée".into());
    }
    None
}

/// Candidats acceptables, du plus probable au moins probable. Mieux vaut « aucune source » qu'un autre
/// enregistrement. À score égal, la durée la plus proche ; ensuite l'ordre d'origine (tri stable).
pub fn rank_candidates<'a>(track: &TrackInfo, candidates: &'a [Candidate]) -> Vec<&'a Candidate> {
    let mut eligible: Vec<(&Candidate, f64, i64)> = candidates
        .iter()
        .filter(|c| rejection_reason(track, c).is_none())
        .map(|c| (c, score_candidate(track, c)))
        .filter(|(_, s)| *s >= ACCEPT_SCORE)
        .map(|(c, s)| (c, s, -duration_gap(track, c).unwrap_or(10_000)))
        .collect();
    eligible.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(b.2.cmp(&a.2)));
    eligible.into_iter().map(|(c, ..)| c).collect()
}

/// Comme `rank_candidates`, mais en possédant les candidats.
pub fn rank_owned(track: &TrackInfo, candidates: &[Candidate]) -> Vec<Candidate> {
    rank_candidates(track, candidates).into_iter().cloned().collect()
}

/// Candidat d'une source déjà retenue pour ce morceau, d'après son seul identifiant (`video_id`). Une source
/// SoundCloud (« soundcloud:123 ») redevient une adresse SoundCloud : prise pour une vidéo YouTube, elle
/// échouerait à coup sûr.
pub fn known_source(track: &TrackInfo, video_id: &str) -> Candidate {
    let (platform, track_id) = video_id.split_once(':').unwrap_or((video_id, ""));
    let soundcloud = platform == "soundcloud" && !track_id.is_empty() && track_id.bytes().all(|b| b.is_ascii_digit());
    Candidate {
        video_id: video_id.to_owned(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_seconds: track.duration_seconds,
        cover_url: track.cover_url.clone(),
        is_song: !soundcloud,
        video_type: None,
        artist_id: None,
        platform: if soundcloud { "soundcloud" } else { "youtube" }.into(),
        url: soundcloud.then(|| format!("https://api.soundcloud.com/tracks/{track_id}")),
    }
}

impl Candidate {
    /// Adresse à passer à yt-dlp pour télécharger ce candidat.
    pub fn source_url(&self) -> String {
        self.url.clone().unwrap_or_else(|| format!("https://www.youtube.com/watch?v={}", self.video_id))
    }
}

/// Plusieurs formulations : une seule requête rate régulièrement un morceau connu sous un libellé voisin.
pub fn query_variants(track: &TrackInfo) -> Vec<String> {
    let (title, artist) = (track.title.trim(), track.artist.trim());
    let core = PARENS.replace_all(title, " ").trim().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut variants = vec![format!("{artist} {title}")];
    if !core.is_empty() && core.to_lowercase() != title.to_lowercase() {
        variants.push(format!("{artist} {core}"));
    }
    if let Some(album) = track.album.as_deref().filter(|a| !a.is_empty()) {
        variants.push(format!("{artist} {title} {album}"));
    }
    variants.push(title.to_owned());
    let mut seen = HashSet::new();
    variants
        .into_iter()
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty() && seen.insert(v.to_lowercase()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn track(v: &Value) -> TrackInfo {
        let s = |k: &str| v[k].as_str().map(str::to_owned);
        TrackInfo { release_date: None, popularity: None,
            source: "deezer".into(),
            source_id: "1".into(),
            title: s("title").unwrap(),
            artist: s("artist").unwrap(),
            album: s("album"),
            year: None,
            duration_seconds: v["duration"].as_i64(),
            cover_url: None,
            artist_source_id: None,
            album_source_id: None,
            preview_url: None,
            isrc: None,
            bpm: None,
            disc_number: None,
            track_number: None,
            artists: vec![],
        }
    }

    #[test]
    fn un_nom_prolonge_est_un_autre_artiste() {
        assert!(!same_name("gambi", "gambino"));
        assert!(!same_name("gambino", "gambi"));
        assert!(same_name("gambi", "gambi"));
        assert!(same_name("daft punk", "daftpunk"));
        assert!(same_name("queen", "queen"));
    }

    /// Rejoue le corpus généré par Python : mêmes notes (à 1e-9), mêmes raisons de rejet, même classement,
    /// mêmes variantes de requête, pour chaque couple morceau × candidat.
    #[test]
    fn identique_au_python() {
        let corpus: Value = serde_json::from_str(include_str!("../tests/fixtures/resolver_cases.json")).unwrap();
        let candidates: Vec<Candidate> = corpus["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, c)| Candidate {
                video_id: i.to_string(),
                title: c["title"].as_str().unwrap().into(),
                artist: c["artist"].as_str().unwrap().into(),
                album: c["album"].as_str().map(str::to_owned),
                duration_seconds: c["duration"].as_i64(),
                cover_url: None,
                is_song: c["is_song"].as_bool().unwrap(),
                video_type: c["video_type"].as_str().map(str::to_owned),
                artist_id: None,
                platform: "youtube".into(),
                url: None,
            })
            .collect();
        let (mut pairs, mut rejected) = (0, 0);
        for case in corpus["cases"].as_array().unwrap() {
            let t = track(&case["track"]);
            for (c, want) in candidates.iter().zip(case["pairs"].as_array().unwrap()) {
                let ctx = format!("{} × {:?}", t.title, c.title);
                let score = score_candidate(&t, c);
                assert!((score - want["score"].as_f64().unwrap()).abs() < 1e-9, "note {ctx} : {score} contre {}", want["score"]);
                assert_eq!(rejection_reason(&t, c).as_deref(), want["reason"].as_str(), "rejet {ctx}");
                pairs += 1;
                rejected += want["reason"].is_string() as usize;
            }
            let ranked: Vec<usize> = rank_candidates(&t, &candidates).iter().map(|c| c.video_id.parse().unwrap()).collect();
            let want_ranked: Vec<usize> = case["ranked"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect();
            assert_eq!(ranked, want_ranked, "classement de {}", t.title);
            let want_variants: Vec<&str> = case["variants"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(query_variants(&t), want_variants, "variantes de {}", t.title);
        }
        // Le corpus doit exercer les deux issues, sinon le test ne prouverait rien.
        assert!(pairs > 400 && rejected > 100 && pairs - rejected > 20, "{pairs} couples, {rejected} rejets");
    }
}
