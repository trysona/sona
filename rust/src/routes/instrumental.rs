//! Karaoké : la version instrumentale d'un titre sur YouTube, quand elle existe (`app/services/instrumental.py`,
//! `GET /instrumental/{source}/{id}`). Bien meilleure que d'effacer la voix par traitement du son, mais il faut qu'elle ait la même
//! durée, sinon les paroles se décaleraient. Résultat gardé en mémoire (y compris « rien trouvé »).

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, Query, RawQuery, State},
    http::StatusCode,
    routing::get,
};
use regex::Regex;
use serde_json::{Value, json};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::int_param;
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    resolver::Candidate,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/instrumental/{source}/{source_id}", get(find_instrumental))
}

/// Écart de durée toléré avec le titre original (secondes).
const MAX_DURATION_GAP: i64 = 4;

static INSTRUMENTAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(instru|instrumental|instrumentale|karaoke|karaoké|backing track)\b").unwrap());
static UNWANTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(remix|cover|reprise|type beat|slowed|sped up|speed up|nightcore|8d|piano|acoustic)\b").unwrap());
static PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(.*?\)|\[.*?\]").unwrap());
static CACHE: LazyLock<Mutex<HashMap<(String, String), Option<String>>>> = LazyLock::new(Default::default);

fn key(text: &str) -> String {
    text.to_lowercase().nfkd().filter(|c| c.is_alphanumeric() && !is_combining_mark(*c)).collect()
}

/// La meilleure instrumentale : le titre du morceau dans son nom, marquée « instrumental », pas un remix, et à la bonne durée.
fn pick(title: &str, duration: Option<i64>, candidates: &[Candidate]) -> Option<String> {
    let wanted = Some(key(&PARENS.replace_all(title, ""))).filter(|k| !k.is_empty()).unwrap_or_else(|| key(title));
    let duration = duration.filter(|d| *d != 0);
    let mut best: Option<(&str, i64)> = None;
    for c in candidates {
        let name = format!("{} {}", c.title, c.album.as_deref().unwrap_or(""));
        if !INSTRUMENTAL.is_match(&name) || UNWANTED.is_match(&name) || !key(&c.title).contains(&wanted) {
            continue;
        }
        let gap = match (duration, c.duration_seconds.filter(|d| *d != 0)) {
            (Some(a), Some(b)) => {
                let gap = (a - b).abs();
                if gap > MAX_DURATION_GAP {
                    continue;
                }
                gap
            }
            (Some(_), None) => continue, // durée inconnue : impossible de garantir le calage des paroles
            _ => 0,
        };
        if best.is_none_or(|(_, g)| gap < g) {
            best = Some((&c.video_id, gap));
        }
    }
    best.map(|(id, _)| id.to_owned())
}

async fn find(s: &AppState, source: &str, source_id: &str, title: &str, artist: &str, duration: Option<i64>) -> Option<String> {
    let cache_key = (source.to_owned(), source_id.to_owned());
    if let Some(hit) = CACHE.lock().unwrap().get(&cache_key) {
        return hit.clone();
    }
    let first_artist = artist.split(',').next().unwrap_or("").trim();
    let queries = vec![format!("{first_artist} {title} instrumental"), format!("{title} instrumental")];
    let mut found = pick(title, duration, &s.playback.ytmusic.search_candidates(&queries).await);
    if found.is_none() {
        if let Some(ytdlp) = &s.playback.ytdlp {
            found = pick(title, duration, &ytdlp.search_youtube(&queries[0], s.settings.youtube_cookies_file.as_deref()).await);
        }
    }
    CACHE.lock().unwrap().insert(cache_key, found.clone());
    found
}

/// Vidéo YouTube de l'instrumentale (à lire via `/stream/youtube/<id>`).
async fn find_instrumental(
    State(s): State<AppState>,
    _: Approved,
    Path((source, source_id)): Path<(String, String)>,
    RawQuery(raw): RawQuery,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let mut errors = Vec::new();
    for name in ["title", "artist"] {
        match q.get(name) {
            None => errors.push(json!({"type": "missing", "loc": ["query", name], "msg": "Field required", "input": null})),
            Some(v) if v.is_empty() => errors.push(json!({"type": "string_too_short", "loc": ["query", name], "msg": "String should have at least 1 character", "input": "", "ctx": {"min_length": 1}})),
            Some(_) => {}
        }
    }
    if !errors.is_empty() {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, json!(errors)));
    }
    let has_duration = raw.as_deref().unwrap_or("").split('&').any(|kv| kv.starts_with("duration="));
    let duration = if has_duration { Some(int_param(raw.as_deref(), "duration", 0, 1, None)?) } else { None };
    match find(&s, &source, &source_id, &q["title"], &q["artist"], duration).await {
        Some(video_id) => Ok(Json(json!({ "source": "youtube", "source_id": video_id }))),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "Pas d'instrumentale à la bonne durée pour ce titre.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: &str, title: &str, album: Option<&str>, secs: Option<i64>) -> Candidate {
        Candidate { video_id: id.into(), title: title.into(), artist: String::new(), album: album.map(Into::into), duration_seconds: secs, cover_url: None, is_song: false, video_type: None, artist_id: None, platform: "youtube".into(), url: None }
    }

    #[test]
    fn choix_de_l_instrumentale() {
        let c = vec![
            cand("a", "Alors on danse (Instrumental)", None, Some(209)),
            cand("b", "Alors on danse instrumental remix", None, Some(206)),
            cand("c", "Autre titre instrumental", None, Some(206)),
            cand("d", "Alors on danse - Karaoké", None, Some(207)),
            cand("e", "Alors on danse instru", None, Some(240)),
        ];
        // `d` (écart 1) l'emporte sur `a` (écart 3) ; `b` est un remix, `c` un autre titre, `e` trop long.
        assert_eq!(pick("Alors on danse (feat. X)", Some(206), &c).as_deref(), Some("d"));
        assert_eq!(pick("Alors on danse", None, &c).as_deref(), Some("a"));
        assert_eq!(pick("Alors on danse", Some(100), &c), None);
        assert_eq!(pick("Alors on danse", Some(206), &[cand("x", "Alors on danse instrumental", None, None)]), None);
    }
}
