//! Paroles : types, lecture du LRC, correspondance entre une réponse d'une source et le titre demandé, niveaux de précision, durées de
//! cache, sérialisation (`app/providers/lrclib.py` pour les types, `app/services/lyrics.py` pour le reste).

use std::{collections::HashSet, sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::{Value, json};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

// ── Types ────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub time: f64,
    pub text: String,
    /// Fin du mot quand la source la donne (NetEase, Musixmatch) ; sinon l'app la déduit du mot suivant.
    pub end: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Secondes depuis le début ; `None` pour des paroles non synchronisées.
    pub time: Option<f64>,
    pub text: String,
    pub words: Option<Vec<Word>>,
    pub end: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub synced: bool,
    pub instrumental: bool,
    pub lines: Vec<Line>,
    /// Horodatage d'une autre version du morceau (durée proche) : utile, sans être garanti juste.
    pub approximate: bool,
}

impl Line {
    pub fn plain(text: &str) -> Line {
        Line { time: None, text: text.to_owned(), words: None, end: None }
    }
}

// ── Nettoyage des titres et artistes ─────────────────────────────────────────

static TITLE_NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[\(\[][^)\]]*\b(feat|ft|with|remaster\w*|version|edit|live|mono|stereo|deluxe|bonus)\b[^)\]]*[\)\]]|\s+-\s+.*\b(remaster\w*|version|edit|live|mono|stereo)\b.*$",
    )
    .unwrap()
});
static ARTIST_SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(?:,|&|\bfeat\.?\s|\bft\.?\s)\s*|\s+x\s+").unwrap());

pub fn clean_title(title: &str) -> String {
    let cleaned = TITLE_NOISE.replace_all(title, "");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { title.to_owned() } else { cleaned.to_owned() }
}

/// « Aya Nakamura, Ninho » → « Aya Nakamura » : les bases n'indexent rarement tous les artistes crédités.
pub fn main_artist(artist: &str) -> String {
    let first = ARTIST_SEP.splitn(artist, 2).next().unwrap_or("").trim();
    if first.is_empty() { artist.to_owned() } else { first.to_owned() }
}

/// Titre sans aucune mention entre parenthèses ni après un tiret : seconde chance quand les sources ne connaissent pas le titre complet.
pub fn base_title(title: &str) -> String {
    static PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[\(\[].*?[\)\]]").unwrap());
    static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[-–—]\s").unwrap());
    let stripped = PARENS.replace_all(title, "");
    let first = DASH.splitn(&stripped, 2).next().unwrap_or("").trim().to_owned();
    if first.is_empty() { title.to_owned() } else { first }
}

pub fn compact(text: &str) -> String {
    text.to_lowercase().nfkd().filter(|c| c.is_alphanumeric() && !is_combining_mark(*c)).collect()
}

fn tokens(text: &str) -> HashSet<String> {
    let cleaned: String = text.to_lowercase().nfkd().filter(|c| !is_combining_mark(*c)).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    cleaned.split_whitespace().map(str::to_owned).collect()
}

/// Même morceau, même clé : sans « (feat. X) », « - Remastered », ni artistes invités. La durée sépare les versions.
pub fn cache_key(title: &str, artist: &str, duration: Option<i64>) -> String {
    format!("v2|{}|{}|{}", compact(&clean_title(title)), compact(&main_artist(artist)), duration.filter(|d| *d != 0).map(|d| d.to_string()).unwrap_or_default())
}

// ── Lecture du LRC ───────────────────────────────────────────────────────────

static LRC_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(\d+):(\d+(?:[.:]\d+)?)\]").unwrap());
static WORD_STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(\d+):(\d+(?:[.:]\d+)?)>").unwrap());
static LRC_OFFSET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*\[offset:\s*([+-]?\d+)\s*\]").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

pub fn stamp(minutes: &str, seconds: &str) -> f64 {
    minutes.parse::<f64>().unwrap_or(0.0) * 60.0 + seconds.replace(':', ".").parse::<f64>().unwrap_or(0.0)
}

/// `<00:01.00>Je <00:01.40>suis` → texte propre et mots horodatés.
pub fn parse_words(lyric: &str) -> (String, Option<Vec<Word>>) {
    let stamps: Vec<_> = WORD_STAMP.captures_iter(lyric).collect();
    if stamps.is_empty() {
        return (lyric.to_owned(), None);
    }
    let mut words = Vec::new();
    for (i, m) in stamps.iter().enumerate() {
        let whole = m.get(0).unwrap();
        let end = stamps.get(i + 1).map_or(lyric.len(), |n| n.get(0).unwrap().start());
        let chunk = &lyric[whole.end()..end];
        if !chunk.trim().is_empty() {
            words.push(Word { time: stamp(&m[1], &m[2]), text: chunk.to_owned(), end: None });
        }
    }
    let clean = WORD_STAMP.replace_all(lyric, "");
    let clean = SPACES.replace_all(&clean, " ").trim().to_owned();
    (clean, if words.is_empty() { None } else { Some(words) })
}

/// Une ligne LRC peut porter plusieurs horodatages (refrain répété) : une entrée par horodatage, le tout trié par temps.
/// `[offset:±ms]` est appliqué : positif, les paroles arrivent plus tôt.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut shift = 0.0;
    for raw in text.lines() {
        if let Some(tag) = LRC_OFFSET.captures(raw) {
            shift = -(tag[1].parse::<i64>().unwrap_or(0) as f64) / 1000.0;
            continue;
        }
        let stamps: Vec<_> = LRC_LINE.captures_iter(raw).collect();
        let Some(last) = stamps.last() else { continue };
        let (lyric, words) = parse_words(raw[last.get(0).unwrap().end()..].trim());
        let first = stamp(&stamps[0][1], &stamps[0][2]);
        for m in &stamps {
            let start = stamp(&m[1], &m[2]);
            // Refrain répété : mêmes mots décalés à la nouvelle position.
            let shifted = words.as_ref().map(|ws| ws.iter().map(|w| Word { time: w.time + (start - first), text: w.text.clone(), end: None }).collect());
            lines.push(Line { time: Some(start), text: lyric.clone(), words: shifted, end: None });
        }
    }
    if shift != 0.0 {
        for line in &mut lines {
            line.time = Some((line.time.unwrap_or(0.0) + shift).max(0.0));
            for w in line.words.iter_mut().flatten() {
                w.time = (w.time + shift).max(0.0);
            }
        }
    }
    lines.sort_by(|a, b| a.time.unwrap_or(0.0).total_cmp(&b.time.unwrap_or(0.0)));
    lines
}

// ── Niveaux de précision et durées de cache ──────────────────────────────────

/// « word » (mot par mot), « line » (ligne par ligne) ou « none ».
pub fn sync_level(l: &Lyrics) -> &'static str {
    if !l.synced {
        return "none";
    }
    let timed: Vec<&Line> = l.lines.iter().filter(|x| !x.text.trim().is_empty()).collect();
    let with_words = timed.iter().filter(|x| x.words.as_ref().is_some_and(|w| !w.is_empty())).count();
    if !timed.is_empty() && with_words * 2 >= timed.len() { "word" } else { "line" }
}

/// 0 instrumental, 1 texte brut, 2 synchro approximative, 3 ligne par ligne, 4 mot par mot.
pub fn tier(l: &Lyrics) -> i32 {
    if l.instrumental {
        return 0;
    }
    let level = sync_level(l);
    if level != "none" && l.approximate {
        return 2;
    }
    match level {
        "word" => 4,
        "line" => 3,
        _ => 1,
    }
}

pub const TTL_WORD: Duration = Duration::from_secs(120 * 86400);
pub const TTL_OTHER: Duration = Duration::from_secs(3 * 86400);
pub const TTL_MISSING: Duration = Duration::from_secs(30 * 60);
pub const TTL_MISSING_AFTER_ERROR: Duration = Duration::from_secs(5 * 60);

/// Seul un mot par mot sûr ne s'améliorera plus.
pub fn ttl(l: &Lyrics) -> Duration {
    if sync_level(l) == "word" && !l.approximate { TTL_WORD } else { TTL_OTHER }
}

/// Certaines sources ouvrent les paroles par « Artiste - Titre » : ce n'est pas chanté, on l'enlève.
pub fn without_header(l: &Lyrics, title: &str, artist: &str) -> Lyrics {
    let (wanted_title, wanted_artist) = (compact(&clean_title(title)), compact(&main_artist(artist)));
    let mut lines = l.lines.clone();
    while lines.len() > 1 {
        let text = compact(&lines[0].text);
        if !text.is_empty() && !wanted_title.is_empty() && text.contains(&wanted_title) && !wanted_artist.is_empty() && text.contains(&wanted_artist) {
            lines.remove(0);
            continue;
        }
        break;
    }
    if lines.len() == l.lines.len() {
        return l.clone();
    }
    Lyrics { synced: l.synced, instrumental: l.instrumental, lines, approximate: false }
}

pub const APPROX_DURATION_TOLERANCE: f64 = 12.0;

/// Mêmes paroles sans horodatage (autre version : la synchro serait fausse).
pub fn unsynced(l: &Lyrics) -> Lyrics {
    if !l.synced {
        return l.clone();
    }
    Lyrics { synced: false, instrumental: false, lines: l.lines.iter().map(|x| Line::plain(&x.text)).collect(), approximate: false }
}

/// Autre version du morceau : horodatage gardé tel quel si les durées concordent, « approximatif » si elles sont proches, sinon retiré.
pub fn fit_timing(l: Lyrics, timing_ok: bool, found_duration: Option<f64>, duration: Option<f64>) -> Lyrics {
    if timing_ok {
        return l;
    }
    if l.synced {
        if let (Some(f), Some(d)) = (found_duration.filter(|x| *x != 0.0), duration.filter(|x| *x != 0.0)) {
            if (f - d).abs() <= APPROX_DURATION_TOLERANCE {
                return Lyrics { synced: true, instrumental: false, lines: l.lines, approximate: true };
            }
        }
    }
    unsynced(&l)
}

// ── Langue ───────────────────────────────────────────────────────────────────

const STOPWORDS: [(&str, &[&str]); 6] = [
    ("fr", &["je", "tu", "il", "elle", "nous", "vous", "les", "des", "une", "est", "pas", "que", "qui", "dans", "pour", "mon", "moi", "toi", "mais", "avec", "sur", "suis", "c'est", "j'ai", "ça", "comme", "plus"]),
    ("en", &["the", "you", "and", "i'm", "my", "me", "your", "it's", "don't", "is", "are", "with", "for", "this", "that", "what", "love", "can", "all", "we", "be", "just", "oh", "baby"]),
    ("es", &["el", "la", "los", "las", "que", "y", "yo", "tú", "mi", "con", "por", "para", "una", "como", "pero", "más", "eres", "estoy", "quiero", "contigo", "nada"]),
    ("pt", &["o", "os", "que", "eu", "você", "meu", "minha", "com", "não", "uma", "pra", "mais", "tudo", "sou", "estou", "quero", "amor", "nós"]),
    ("it", &["il", "che", "non", "di", "sono", "una", "per", "mi", "ti", "con", "come", "ma", "tu", "io", "questo", "sei", "anche", "più"]),
    ("de", &["ich", "du", "und", "die", "der", "das", "nicht", "ist", "mit", "mich", "dich", "ein", "eine", "wir", "auf", "sie", "es", "bin", "mein"]),
];

/// De quoi reconnaître la langue de paroles sans dépendance (l'app fait mieux avec NaturalLanguage).
pub fn detect_language(l: &Lyrics) -> Option<String> {
    let text = l.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ");
    if text.trim().is_empty() {
        return None;
    }
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return None;
    }
    let share = |lo: u32, hi: u32| letters.iter().filter(|c| (lo..=hi).contains(&(**c as u32))).count() as f64 / letters.len() as f64;
    for (code, lo, hi) in [("ja", 0x3040, 0x30FF), ("ko", 0xAC00, 0xD7AF), ("zh", 0x4E00, 0x9FFF), ("ru", 0x0400, 0x04FF), ("ar", 0x0600, 0x06FF), ("he", 0x0590, 0x05FF), ("el", 0x0370, 0x03FF), ("hi", 0x0900, 0x097F), ("th", 0x0E00, 0x0E7F)] {
        if share(lo, hi) > 0.3 {
            return Some(code.into());
        }
    }
    static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w']+").unwrap());
    let lowered = text.to_lowercase();
    let distinct: HashSet<&str> = WORDS.find_iter(&lowered).map(|m| m.as_str()).collect();
    if distinct.is_empty() {
        return None;
    }
    let mut ranked: Vec<(&str, usize)> = STOPWORDS.iter().map(|(code, stop)| (*code, stop.iter().filter(|w| distinct.contains(**w)).count())).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1)); // tri stable : à égalité, l'ordre d'origine
    let (best, second) = (ranked[0].1, ranked[1].1);
    (best >= 3 && (best as f64) > (second as f64) * 1.5).then(|| ranked[0].0.to_owned())
}

// ── Correspondance ───────────────────────────────────────────────────────────

pub const SYNC_DURATION_TOLERANCE: f64 = 2.0;
pub const MAX_DURATION_GAP: f64 = 30.0;
const MIN_SCORE: f64 = 0.6;

const VERSION_MARKERS: [&str; 17] = [
    "remix", "instrumental", "live", "acoustic", "acoustique", "karaoke", "cover", "sped up", "slowed", "nightcore", "reverb", "8d", "edit", "mix", "version", "acapella", "a cappella",
];

fn markers(title: &str) -> HashSet<&'static str> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z0-9]+").unwrap());
    let folded: String = title.to_lowercase().nfkd().collect();
    let words: Vec<&str> = WORD.find_iter(&folded).map(|m| m.as_str()).collect();
    let padded = format!(" {} ", words.join(" "));
    VERSION_MARKERS.iter().copied().filter(|m| padded.contains(&format!(" {m} "))).collect()
}

fn title_score(wanted: &str, found: &str) -> Option<f64> {
    let (mw, mf) = (markers(wanted), markers(found));
    if mf.difference(&mw).next().is_some() {
        return None;
    }
    let (a, b) = (compact(&clean_title(wanted)), compact(&clean_title(found)));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    if a == b {
        return Some(1.0);
    }
    let (shorter, longer) = if b.chars().count() < a.chars().count() { (&b, &a) } else { (&a, &b) };
    if shorter.chars().count() >= 4 && longer.starts_with(shorter.as_str()) {
        return Some(0.85);
    }
    let (ta, tb) = (tokens(&clean_title(wanted)), tokens(&clean_title(found)));
    if !ta.is_empty() && !tb.is_empty() {
        let overlap = ta.intersection(&tb).count() as f64 / ta.union(&tb).count() as f64;
        if overlap >= 0.6 {
            return Some(0.5 + 0.3 * overlap);
        }
    }
    None
}

fn artists(text: &str) -> Vec<String> {
    ARTIST_SEP.split(text).map(compact).filter(|p| !p.is_empty()).collect()
}

fn artist_score(wanted: &str, found: &str) -> Option<f64> {
    let (ours, theirs) = (artists(wanted), artists(found));
    if ours.is_empty() || theirs.is_empty() {
        return None;
    }
    let lead = &ours[0];
    if theirs.iter().any(|t| {
        let short = if t.chars().count() < lead.chars().count() { t } else { lead };
        lead == t || (short.chars().count() >= 3 && (t.contains(lead.as_str()) || lead.contains(t.as_str())))
    }) {
        return Some(1.0);
    }
    if ours.iter().any(|o| theirs.contains(o)) {
        return Some(0.8);
    }
    None
}

/// Note de correspondance (0 à 1) et « la synchro est utilisable » (durées compatibles à ±2 s). `None` : ce n'est pas le même morceau.
pub fn match_track(title: &str, artist: &str, album: Option<&str>, duration: Option<f64>, found_title: &str, found_artist: &str, found_album: Option<&str>, found_duration: Option<f64>) -> Option<(f64, bool)> {
    let title_score = title_score(title, found_title)?;
    let artist_score = artist_score(artist, found_artist)?;
    let mut timing_ok = true;
    let mut duration_score = 0.5;
    if let (Some(d), Some(f)) = (duration.filter(|x| *x != 0.0), found_duration.filter(|x| *x != 0.0)) {
        let gap = (f - d).abs();
        if gap > MAX_DURATION_GAP {
            return None;
        }
        timing_ok = gap <= SYNC_DURATION_TOLERANCE;
        duration_score = if timing_ok { 1.0 } else { (1.0 - gap / MAX_DURATION_GAP).max(0.0) * 0.6 };
    }
    let mut album_score = 0.5;
    if let (Some(a), Some(f)) = (album.filter(|x| !x.is_empty()), found_album.filter(|x| !x.is_empty())) {
        album_score = if compact(&clean_title(a)) == compact(&clean_title(f)) { 1.0 } else { 0.3 };
    }
    let score = 0.45 * title_score + 0.3 * artist_score + 0.15 * duration_score + 0.1 * album_score;
    (score >= MIN_SCORE).then_some((score, timing_ok))
}

// ── Sérialisation (cache, API) ───────────────────────────────────────────────

pub fn to_dict(l: &Lyrics) -> Value {
    let lines: Vec<Value> = l
        .lines
        .iter()
        .map(|x| {
            let words = x.words.as_ref().filter(|w| !w.is_empty()).map(|ws| ws.iter().map(|w| json!({ "time": w.time, "end": w.end, "text": w.text })).collect::<Vec<_>>());
            json!({ "time": x.time, "end": x.end, "text": x.text, "words": words })
        })
        .collect();
    json!({ "synced": l.synced, "instrumental": l.instrumental, "approximate": l.approximate, "lines": lines })
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// `lyrics_from_dict` ; `None` si une ligne ne se relit pas.
pub fn from_dict(data: &Value) -> Option<Lyrics> {
    let lines = data
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| {
            let words = match line.get("words").and_then(Value::as_array).filter(|w| !w.is_empty()) {
                Some(ws) => Some(ws.iter().map(|w| Some(Word { time: w.get("time")?.as_f64()?, text: w.get("text")?.as_str()?.to_owned(), end: w.get("end").and_then(Value::as_f64) })).collect::<Option<Vec<_>>>()?),
                None => None,
            };
            Some(Line { time: line.get("time").and_then(Value::as_f64), text: line.get("text").and_then(Value::as_str).unwrap_or("").to_owned(), words, end: line.get("end").and_then(Value::as_f64) })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Lyrics { synced: truthy(data.get("synced")), instrumental: truthy(data.get("instrumental")), approximate: truthy(data.get("approximate")), lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Valeurs calculées par Python (`rust/src/lyrics/fixtures.json`, générées avec `app/services/lyrics.py`).
    fn fixtures() -> Value {
        serde_json::from_str(include_str!("fixtures.json")).unwrap()
    }

    fn opt_str(v: &Value) -> Option<&str> {
        v.as_str()
    }

    #[test]
    fn correspondance_comme_python() {
        for case in fixtures()["matches"].as_array().unwrap() {
            let a = case["args"].as_array().unwrap();
            let got = match_track(a[0].as_str().unwrap(), a[1].as_str().unwrap(), opt_str(&a[2]), a[3].as_f64(), a[4].as_str().unwrap(), a[5].as_str().unwrap(), opt_str(&a[6]), a[7].as_f64());
            match (&case["result"], got) {
                (Value::Null, None) => {}
                (Value::Array(want), Some((score, ok))) => {
                    assert!((want[0].as_f64().unwrap() - score).abs() < 1e-8, "{a:?} : {score} vs {want:?}");
                    assert_eq!(want[1].as_bool().unwrap(), ok, "{a:?}");
                }
                (want, got) => panic!("{a:?} : Python {want:?}, Rust {got:?}"),
            }
        }
    }

    #[test]
    fn titres_langues_cles_comme_python() {
        let f = fixtures();
        for c in f["bases"].as_array().unwrap() {
            assert_eq!(base_title(c["in"].as_str().unwrap()), c["out"].as_str().unwrap());
        }
        for c in f["langs"].as_array().unwrap() {
            let l = Lyrics { lines: vec![Line::plain(c["in"].as_str().unwrap())], ..Default::default() };
            assert_eq!(detect_language(&l).as_deref(), c["out"].as_str(), "{}", c["in"]);
        }
        for c in f["cache_keys"].as_array().unwrap() {
            let a = c["in"].as_array().unwrap();
            assert_eq!(cache_key(a[0].as_str().unwrap(), a[1].as_str().unwrap(), a[2].as_i64()), c["out"].as_str().unwrap());
        }
        for c in f["headers"].as_array().unwrap() {
            let l = Lyrics { lines: c["lines"].as_array().unwrap().iter().map(|t| Line::plain(t.as_str().unwrap())).collect(), ..Default::default() };
            let got: Vec<String> = without_header(&l, c["title"].as_str().unwrap(), c["artist"].as_str().unwrap()).lines.into_iter().map(|x| x.text).collect();
            let want: Vec<String> = c["out"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_owned()).collect();
            assert_eq!(got, want, "{}", c["title"]);
        }
    }

    #[test]
    fn lrc_comme_python() {
        for c in fixtures()["lrcs"].as_array().unwrap() {
            let got = parse_lrc(c["in"].as_str().unwrap());
            let want = c["out"].as_array().unwrap();
            assert_eq!(got.len(), want.len(), "{}", c["in"]);
            for (g, w) in got.iter().zip(want) {
                assert_eq!(g.text, w["text"].as_str().unwrap());
                assert!((g.time.unwrap() - w["time"].as_f64().unwrap()).abs() < 1e-9, "{}", c["in"]);
                match (&g.words, &w["words"]) {
                    (None, Value::Null) => {}
                    (Some(gw), Value::Array(ww)) => {
                        assert_eq!(gw.len(), ww.len());
                        for (x, y) in gw.iter().zip(ww) {
                            assert!((x.time - y[0].as_f64().unwrap()).abs() < 1e-9 && x.text == y[1].as_str().unwrap(), "{}", c["in"]);
                        }
                    }
                    other => panic!("{other:?}"),
                }
            }
        }
    }
}
