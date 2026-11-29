//! Paroles (`app/api/routers/lyrics.py`) : `GET /lyrics` et `POST /lyrics/prefetch`. Les fournisseurs, le choix de la meilleure réponse et
//! le cache sont dans `crate::lyrics`.

use std::collections::HashMap;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Query, RawQuery, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{body_error, check_items, decode_body, int_param, parse_bool};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    lyrics::{
        model::Lyrics,
        service::LyricsResult,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/lyrics", get(lyrics)).route("/lyrics/prefetch", post(prefetch))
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
    source: String,
    language: Option<String>,
    approximate: bool,
}

fn out(result: &LyricsResult) -> LyricsOut {
    let l: &Lyrics = &result.lyrics;
    LyricsOut {
        synced: l.synced,
        instrumental: l.instrumental,
        lines: l
            .lines
            .iter()
            .map(|x| LineOut {
                time: x.time,
                text: x.text.clone(),
                words: x.words.as_ref().filter(|w| !w.is_empty()).map(|ws| ws.iter().map(|w| WordOut { time: w.time, text: w.text.clone(), end: w.end }).collect()),
                end: x.end,
            })
            .collect(),
        sync: result.sync(),
        source: result.source.clone(),
        language: result.language.clone(),
        approximate: l.approximate,
    }
}

async fn lyrics(State(s): State<AppState>, _: Approved, Query(q): Query<HashMap<String, String>>, RawQuery(raw): RawQuery) -> Result<Json<LyricsOut>, ApiError> {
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
    let album = q.get("album").map(String::as_str);
    match s.lyrics.get(title, artist, album, duration, refresh == Some(true)).await {
        Ok(Some(result)) => Ok(Json(out(&result))),
        Ok(None) => Err(ApiError::new(StatusCode::NOT_FOUND, "Pas de paroles connues pour ce morceau.")),
        Err(e) => {
            tracing::warn!("Paroles indisponibles pour {artist:?} - {title:?} : {e}");
            Err(ApiError::new(StatusCode::BAD_GATEWAY, &e))
        }
    }
}

#[derive(Deserialize)]
struct PrefetchItem {
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<i64>,
}

#[derive(Deserialize)]
struct PrefetchBody {
    #[serde(default)]
    tracks: Vec<PrefetchItem>,
}

/// Préchauffe les paroles des prochains titres de la file : la recherche part en arrière-plan et le résultat attend dans le cache.
async fn prefetch(State(s): State<AppState>, _: Approved, body: Bytes) -> Result<(StatusCode, Json<Value>), ApiError> {
    let body: PrefetchBody = decode_body(&body)?;
    check_items("tracks", body.tracks.len(), 0, 8)?;
    for (i, t) in body.tracks.iter().enumerate() {
        for (field, value) in [("title", &t.title), ("artist", &t.artist)] {
            if value.is_empty() {
                return Err(body_error(vec![json!("body"), json!("tracks"), json!(i), json!(field)], "string_too_short", "String should have at least 1 character".into(), json!(value), json!({ "min_length": 1 })));
            }
        }
        if let Some(d) = t.duration.filter(|d| *d < 1) {
            return Err(body_error(vec![json!("body"), json!("tracks"), json!(i), json!("duration")], "greater_than_equal", "Input should be greater than or equal to 1".into(), json!(d), json!({ "ge": 1 })));
        }
    }
    let items = body.tracks.into_iter().map(|t| (t.title.trim().to_owned(), t.artist.trim().to_owned(), t.album, t.duration)).collect();
    Ok((StatusCode::ACCEPTED, Json(json!({ "queued": s.lyrics.warm(items) }))))
}

#[cfg(test)]
mod tests {
    use crate::lyrics::model::cache_key;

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
