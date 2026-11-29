//! Karaoké (`app/api/routers/karaoke.py`) : demandes de séparation, état, et les deux pistes, servies sous `/stream/…` (le lecteur web
//! lit un `<audio>` avec le jeton dans l'adresse).

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderValue, StatusCode},
    response::Response,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiJson, check_items, check_len};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    karaoke::{self, NOW, QUALITIES, STEMS},
    limits,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/karaoke/prepare", post(prepare))
        .route("/karaoke/queue", get(queue).delete(clear))
        .route("/karaoke/{source}/{source_id}", get(status).post(separate))
        .route("/stream/{source}/{source_id}/karaoke/{stem}", get(stem_audio))
}

#[derive(Deserialize)]
struct TrackRef {
    source: String,
    source_id: String,
}

#[derive(Deserialize)]
struct PrepareIn {
    #[serde(default)]
    tracks: Vec<TrackRef>,
}

/// Titres à venir quand le mode chant est actif : séparés à l'avance. Remplace la liste envoyée avant.
async fn prepare(State(s): State<AppState>, Approved(c): Approved, ApiJson(b): ApiJson<PrepareIn>) -> Result<Json<Vec<Value>>, ApiError> {
    check_items("tracks", b.tracks.len(), 0, 5)?;
    for t in &b.tracks {
        check_len("source", &t.source, 1, 32)?;
        check_len("source_id", &t.source_id, 1, 128)?;
    }
    limits::heavy(&c, "karaoke-next", 120)?;
    // Le cache de karaoké est commun à tous les comptes : jamais les fichiers personnels.
    let tracks: Vec<(String, String)> = b.tracks.into_iter().filter(|t| t.source != "upload").map(|t| (t.source, t.source_id)).collect();
    Ok(Json(karaoke::prepare_upcoming(&s, c.user_id, &tracks)))
}

async fn queue(State(s): State<AppState>, Approved(c): Approved) -> Json<Value> {
    Json(s.karaoke.info(c.user_id).into())
}

/// Vide sa file de séparations (toute la file pour un administrateur).
async fn clear(State(s): State<AppState>, Approved(c): Approved) -> Json<Value> {
    let removed = s.karaoke.clear(c.user_id, c.is_admin);
    let mut out = serde_json::Map::from_iter([("removed".to_owned(), json!(removed))]);
    out.extend(s.karaoke.info(c.user_id));
    Json(out.into())
}

/// Titre écouté maintenant en mode chant : en tête de file. L'app interroge ensuite `GET` jusqu'à « ready ».
async fn separate(State(s): State<AppState>, Approved(c): Approved, Path((source, source_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    limits::heavy(&c, "karaoke", 30)?;
    if source == "upload" {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Le mode chant n'est pas disponible sur tes propres fichiers."));
    }
    Ok(Json(karaoke::request(&s, c.user_id, &source, &source_id, NOW)))
}

async fn status(State(s): State<AppState>, _: Approved, Path((source, source_id)): Path<(String, String)>) -> Json<Value> {
    Json(s.karaoke.status(&s.settings, &source, &source_id))
}

/// Piste voix ou instru, avec `Range`. L'app demande les deux dans la même qualité : sinon leur somme ne redonne pas le titre.
async fn stem_audio(State(s): State<AppState>, _: Approved, Path((source, source_id, stem)): Path<(String, String, String)>, Query(q): Query<HashMap<String, String>>, req: Request) -> Result<Response, ApiError> {
    let asked = q.get("quality").map(String::as_str);
    if !STEMS.contains(&stem.as_str()) || asked.is_some_and(|v| !QUALITIES.contains(&v)) {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Piste inconnue."));
    }
    let quality = asked.or_else(|| karaoke::ready_quality(&s.settings, &source, &source_id));
    let path = quality.map(|quality| karaoke::stem_path(&s.settings, &source, &source_id, &stem, quality)).filter(|p| p.is_file());
    let (Some(path), Some(quality)) = (path, quality.map(str::to_owned)) else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Séparation pas encore prête.")) };
    // Piste servie : elle compte comme récemment écoutée (voir le ménage du cache).
    let _ = std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    let mut resp = super::stream::serve_file(s, req, path.to_string_lossy().into_owned(), "audio/mp4".into(), false, Vec::new()).await?;
    if let Ok(v) = HeaderValue::from_str(&quality) {
        resp.headers_mut().insert("x-karaoke-quality", v);
    }
    Ok(resp)
}
