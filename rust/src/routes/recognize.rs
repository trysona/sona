//! `POST /recognize` (`app/services/recognize.py`) : l'enregistrement (corps brut : WAV, M4A, WebM…) est identifié par son empreinte,
//! puis retrouvé dans le catalogue de Sona.

use std::{process::Stdio, time::Duration};

use axum::{Json, Router, body::Body, extract::State, http::StatusCode, routing::post};
use serde_json::{Value, json};

use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    limits,
    models::Track,
    shazam,
};

/// 3 Mo : ~12 s de WAV 16 kHz, largement assez pour un extrait compressé.
const MAX_BYTES: usize = 3 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new().route("/recognize", post(recognize))
}

/// N'importe quel enregistrement → mono 16 kHz, 12 s au plus. Par un fichier temporaire : le M4A ne se lit pas d'un flux.
async fn to_pcm(audio: &[u8], ffmpeg: &str) -> Option<Vec<i16>> {
    let dir = tempfile::Builder::new().prefix("sona-ecoute-").tempdir().ok()?;
    let src = dir.path().join("extrait");
    tokio::fs::write(&src, audio).await.ok()?;
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-i"]).arg(&src).args(["-t", "12", "-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1"]).stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output()).await.ok()?.ok()?;
    (out.status.success() && out.stdout.len() >= 1000).then(|| out.stdout.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

async fn recognize(State(s): State<AppState>, Approved(c): Approved, body: Body) -> Result<Json<Value>, ApiError> {
    limits::heavy(&c, "recognize", 20)?;
    // Coupé dès que c'est trop : jamais un envoi énorme en mémoire.
    let audio = axum::body::to_bytes(body, MAX_BYTES).await.map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Enregistrement trop long."))?;
    if audio.len() < 2000 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Enregistrement vide."));
    }
    let samples = to_pcm(&audio, &s.settings.ffmpeg_path).await.ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "Enregistrement illisible."))?;
    let answer = shazam::recognize(&reqwest::Client::new(), samples).await.map_err(|e| {
        tracing::warn!("Reconnaissance Shazam impossible : {e}");
        ApiError::new(StatusCode::BAD_GATEWAY, "Le service de reconnaissance ne répond pas. Réessaie dans un instant.")
    })?;
    let Some(found) = shazam::parse(&answer) else { return Ok(Json(json!({"found": null, "track": null}))) };
    let text = format!("{} {}", found["title"].as_str().unwrap_or(""), found["artist"].as_str().unwrap_or(""));
    let track = super::search::first_track(&s, text).await.map(Track::from);
    Ok(Json(json!({"found": found, "track": track})))
}
