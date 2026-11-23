//! Paroles : lecture du cache `lyrics_cache` (`app/services/lyrics.py`, `LyricsService.get`).
//!
//! Servi ici : une entrée du cache encore valable (paroles, ou absence connue → 404). Tout le
//! reste part chez Python : pas d'entrée, entrée périmée (il sert l'ancienne et en cherche de
//! meilleures en arrière-plan), `refresh=true`, et `POST /lyrics/prefetch`. Les fournisseurs
//! (LRCLIB, NetEase, Musixmatch, Genius) et le choix de la meilleure réponse n'y sont pas portés.

use std::sync::LazyLock;

use axum::{
    Json, Router,
    extract::{Query, RawQuery, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;

use super::{int_param, parse_bool};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    deezer::artist_key,
    proxy, repo,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/lyrics", get(lyrics))
}

// -- Clé de cache (`cache_key`, `clean_title`, `main_artist`) ------------------------

static TITLE_NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[\(\[][^)\]]*\b(feat|ft|with|remaster\w*|version|edit|live|mono|stereo|deluxe|bonus)\b[^)\]]*[\)\]]|\s+-\s+.*\b(remaster\w*|version|edit|live|mono|stereo)\b.*$",
    )
    .unwrap()
});
static ARTIST_SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(?:,|&|\bfeat\.?\s|\bft\.?\s)\s*|\s+x\s+").unwrap());

fn clean_title(title: &str) -> String {
    let cleaned = TITLE_NOISE.replace_all(title, "");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { title.to_owned() } else { cleaned.to_owned() }
}

fn main_artist(artist: &str) -> String {
    let first = ARTIST_SEP.splitn(artist, 2).next().unwrap_or("").trim();
    if first.is_empty() { artist.to_owned() } else { first.to_owned() }
}

fn cache_key(title: &str, artist: &str, duration: Option<i64>) -> String {
    let duration = duration.map(|d| d.to_string()).unwrap_or_default();
    format!("v2|{}|{}|{duration}", artist_key(&clean_title(title)), artist_key(&main_artist(artist)))
}

// -- Paroles ---------------------------------------------------------------------

/// Vrai comme `bool(x)` en Python.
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

#[derive(Serialize)]
struct WordOut {
    time: f64,
    text: String,
    end: Option<f64>,
}

#[derive(Serialize)]
struct LineOut {
    time: Option<f64>,
    text: String,
    words: Option<Vec<WordOut>>,
    end: Option<f64>,
}

#[derive(Serialize)]
struct LyricsOut {
    synced: bool,
    instrumental: bool,
    lines: Vec<LineOut>,
    sync: &'static str,
    source: Option<String>,
    language: Option<String>,
    approximate: bool,
}

/// `lyrics_from_dict` puis `LyricsOut` ; `None` si une ligne ne se relit pas (Python lèverait une erreur).
fn lyrics_out(payload: &Value, source: Option<String>, language: Option<String>) -> Option<LyricsOut> {
    let lines: Vec<LineOut> = payload
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| {
            let words = match line.get("words").and_then(Value::as_array).filter(|w| !w.is_empty()) {
                Some(words) => Some(
                    words
                        .iter()
                        .map(|w| Some(WordOut { time: w.get("time")?.as_f64()?, text: w.get("text")?.as_str()?.to_owned(), end: w.get("end").and_then(Value::as_f64) }))
                        .collect::<Option<Vec<_>>>()?,
                ),
                None => None,
            };
            Some(LineOut {
                time: line.get("time").and_then(Value::as_f64),
                text: line.get("text").and_then(Value::as_str).unwrap_or("").to_owned(),
                words,
                end: line.get("end").and_then(Value::as_f64),
            })
        })
        .collect::<Option<_>>()?;
    let synced = truthy(payload.get("synced"));
    // `sync_level` : mot par mot si au moins la moitié des lignes chantées portent des mots.
    let timed: Vec<&LineOut> = lines.iter().filter(|l| !l.text.trim().is_empty()).collect();
    let with_words = timed.iter().filter(|l| l.words.is_some()).count();
    let sync = if !synced {
        "none"
    } else if !timed.is_empty() && with_words * 2 >= timed.len() {
        "word"
    } else {
        "line"
    };
    Some(LyricsOut {
        synced,
        instrumental: truthy(payload.get("instrumental")),
        lines,
        sync,
        source,
        language,
        approximate: truthy(payload.get("approximate")),
    })
}

async fn lyrics(
    State(s): State<AppState>,
    _: Approved,
    Query(q): Query<HashMap<String, String>>,
    RawQuery(raw): RawQuery,
    req: Request,
) -> Result<Response, ApiError> {
    // Mêmes 422 que FastAPI, tous rapportés ensemble, dans l'ordre des paramètres.
    let mut errors: Vec<Value> = Vec::new();
    for name in ["title", "artist"] {
        match q.get(name) {
            None => errors.push(json!({"type": "missing", "loc": ["query", name], "msg": "Field required", "input": null})),
            Some(v) if v.is_empty() => errors.push(json!({"type": "string_too_short", "loc": ["query", name], "msg": "String should have at least 1 character", "input": "", "ctx": {"min_length": 1}})),
            Some(_) => {}
        }
    }
    let duration = match q.get("duration").filter(|_| raw.as_deref().is_some_and(|r| r.contains("duration="))) {
        Some(_) => match int_param(raw.as_deref(), "duration", 0, 1, None) {
            Ok(d) => Some(d),
            Err(ApiError(_, Value::Array(e))) => {
                errors.extend(e);
                None
            }
            Err(e) => return Err(e),
        },
        None => None,
    };
    let refresh = match q.get("refresh") {
        Some(r) => parse_bool(r).or_else(|| {
            errors.push(json!({"type": "bool_parsing", "loc": ["query", "refresh"], "msg": "Input should be a valid boolean, unable to interpret input", "input": r}));
            None
        }),
        None => Some(false),
    };
    if !errors.is_empty() {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, Value::Array(errors)));
    }
    let (title, artist) = (q["title"].trim(), q["artist"].trim());
    if refresh == Some(true) || title.is_empty() || artist.is_empty() {
        return Ok(proxy::fallback(State(s), req).await);
    }

    let entry = repo::lyrics_cache_peek(&s.db, &cache_key(title, artist, duration)).await.map_err(ApiError::internal)?;
    match entry {
        // Pas d'entrée, ou entrée périmée : Python cherche (et sert l'ancienne le cas échéant).
        None | Some(repo::LyricsCache { expired: true, .. }) => Ok(proxy::fallback(State(s), req).await),
        Some(repo::LyricsCache { payload, source, language, .. }) => match payload.filter(|p| truthy(Some(p))) {
            None => Err(ApiError::new(StatusCode::NOT_FOUND, "Pas de paroles connues pour ce morceau.")),
            Some(payload) => match lyrics_out(&payload, source, language) {
                Some(out) => Ok(Json(out).into_response()),
                None => Ok(proxy::fallback(State(s), req).await),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cle_comme_python() {
        // Valeurs lues dans Python (`cache_key`) : voir docs/RUST_MIGRATION.md.
        assert_eq!(cache_key("Alors on danse (feat. X)", "Stromae, Ninho", Some(206)), "v2|alorsondanse|stromae|206");
        assert_eq!(cache_key("Song - 2011 Remastered", "Ziak feat. Gazo", None), "v2|song|ziak|");
        assert_eq!(cache_key("Café", "Malcolm X", Some(1)), "v2|cafe|malcolmx|1");
        assert_eq!(cache_key("A x B", "Ziak x Gazo", None), "v2|axb|ziak|");
        assert_eq!(cache_key("(feat. X)", "A", None), "v2|featx|a|");
    }
}
