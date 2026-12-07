//! Radio DJ (`app/services/djradio.py`, `GET /djradio/{source}/{id}`) : une station sans fin dont l'ordre est pensé pour
//! l'AutoMix, des tempos qui s'enchaînent (même BPM, ou moitié / double), jamais deux fois le même artiste d'affilée.
//! Tirage au hasard non reproductible : comme Python, chaque appel donne une suite différente.

use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use rand::{RngExt, seq::SliceRandom};
use serde_json::json;

use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    deezer::artist_key,
    models::{Track, TrackInfo},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/djradio/{source}/{source_id}", get(dj_radio))
}

const BATCH: usize = 15;
const DETAILED: usize = 24;
/// Au-delà de cet écart relatif, le tempo ne se cale plus.
const TEMPO_TOLERANCE: f64 = 0.08;

/// Écart relatif de tempo, moitiés et doubles compris (70 BPM se mixe très bien avec 140).
fn tempo_distance(a: Option<f64>, b: Option<f64>) -> f64 {
    match (a.filter(|v| *v != 0.0), b.filter(|v| *v != 0.0)) {
        (Some(a), Some(b)) => (a / b - 1.0).abs().min((a / (b * 2.0) - 1.0).abs()).min(((a * 2.0) / b - 1.0).abs()),
        _ => 0.12, // inconnu : ni favorisé ni exclu
    }
}

/// Chaîne gloutonne : à chaque pas, le candidat le plus facile à mixer avec le précédent, d'un artiste différent des deux derniers.
fn chain(seed_bpm: Option<f64>, seed_artist: &str, candidates: Vec<TrackInfo>, count: usize, rng: &mut impl rand::Rng) -> Vec<TrackInfo> {
    let mut remaining = candidates;
    let mut out = Vec::new();
    let mut bpm = seed_bpm;
    let mut recent = vec![artist_key(seed_artist)];
    while !remaining.is_empty() && out.len() < count {
        let costs: Vec<f64> = remaining
            .iter()
            .map(|t| {
                let mut c = tempo_distance(bpm, t.bpm);
                if c > TEMPO_TOLERANCE {
                    c += 0.2; // hors calage : seulement faute de mieux
                }
                if recent.iter().rev().take(2).any(|a| *a == artist_key(&t.artist)) {
                    c += 1.0;
                }
                c + rng.random::<f64>() * 0.03
            })
            .collect();
        let best = (1..costs.len()).fold(0, |top, i| if costs[i] < costs[top] { i } else { top });
        let best = remaining.remove(best);
        bpm = best.bpm.filter(|b| *b != 0.0).or(bpm);
        recent.push(artist_key(&best.artist));
        out.push(best);
    }
    out
}

async fn deezer_seed(s: &AppState, track: &TrackInfo) -> Option<TrackInfo> {
    if track.source == "deezer" {
        return Some(s.deezer.track(&track.source_id).await.unwrap_or_else(|_| track.clone()));
    }
    let (found, _) = s.deezer.search_tracks(&format!("{} {}", track.artist, track.title), 0, 1, None).await.ok()?;
    let first = found.into_iter().next()?;
    Some(s.deezer.track(&first.source_id).await.unwrap_or(first))
}

async fn build(s: &AppState, seed: TrackInfo, exclude: HashSet<String>) -> Vec<TrackInfo> {
    let Some(full) = deezer_seed(s, &seed).await else { return Vec::new() };
    let Some(artist_id) = full.artist_source_id.clone() else { return Vec::new() };
    let mut exclude = exclude;
    exclude.insert(full.source_id.clone());
    exclude.insert(seed.source_id.clone());

    let mut pool: Vec<TrackInfo> = Vec::new();
    // Une panne de Deezer arrête la collecte : on garde ce qui est déjà là.
    if let Ok(radio) = s.deezer.artist_radio_n(&artist_id, 40).await {
        pool.extend(radio);
        if let Ok(mut related) = s.deezer.related_artists_n(&artist_id, 10).await {
            related.shuffle(&mut rand::rng());
            let tops = futures_util::future::join_all(related.iter().take(4).map(|a| s.deezer.top_tracks(&a.source_id, 6))).await;
            pool.extend(tops.into_iter().flatten().flatten());
        }
    }
    let mut seen = HashSet::new();
    let mut candidates: Vec<TrackInfo> = pool
        .into_iter()
        .filter(|t| !exclude.contains(&t.source_id) && seen.insert(format!("{}|{}", t.title.to_lowercase(), artist_key(&t.artist))))
        .collect();
    candidates.shuffle(&mut rand::rng());
    candidates.truncate(DETAILED);
    // Tempo : fiche complète de chaque candidat, en parallèle.
    let candidates = futures_util::future::join_all(candidates.into_iter().map(|t| async move {
        if t.bpm.is_some_and(|b| b != 0.0) {
            return t;
        }
        s.deezer.track(&t.source_id).await.unwrap_or(t)
    }))
    .await;
    chain(full.bpm, &full.artist, candidates, BATCH, &mut rand::rng())
}

async fn dj_radio(State(s): State<AppState>, _: Approved, Path((source, source_id)): Path<(String, String)>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Vec<Track>>, ApiError> {
    let mut errors = Vec::new();
    for name in ["title", "artist"] {
        match q.get(name) {
            None => errors.push(json!({"type": "missing", "loc": ["query", name], "msg": "Field required", "input": null})),
            Some(v) if v.is_empty() => errors.push(json!({"type": "string_too_short", "loc": ["query", name], "msg": "String should have at least 1 character", "input": "", "ctx": {"min_length": 1}})),
            Some(_) => {}
        }
    }
    if !errors.is_empty() {
        return Err(ApiError(axum::http::StatusCode::UNPROCESSABLE_ENTITY, json!(errors)));
    }
    let seed = TrackInfo { release_date: None, popularity: None,
        source,
        source_id,
        title: q["title"].clone(),
        artist: q["artist"].clone(),
        album: None,
        year: None,
        duration_seconds: None,
        cover_url: None,
        artist_source_id: None,
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    };
    let exclude = q.get("exclude").map(|e| e.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
    Ok(Json(build(&s, seed, exclude).await.into_iter().map(Into::into).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, artist: &str, bpm: Option<f64>) -> TrackInfo {
        TrackInfo { release_date: None, popularity: None, source: "deezer".into(), source_id: id.into(), title: id.into(), artist: artist.into(), album: None, year: None, duration_seconds: None, cover_url: None, artist_source_id: None, album_source_id: None, preview_url: None, isrc: None, bpm, disc_number: None, track_number: None, artists: vec![] }
    }

    #[test]
    fn tempos_moities_et_doubles() {
        assert!(tempo_distance(Some(70.0), Some(140.0)) < 1e-9);
        assert!(tempo_distance(Some(120.0), Some(120.0)) < 1e-9);
        assert_eq!(tempo_distance(None, Some(120.0)), 0.12);
        assert_eq!(tempo_distance(Some(0.0), Some(120.0)), 0.12);
    }

    #[test]
    fn chaine_suit_le_tempo_sans_repeter_l_artiste() {
        let cands = vec![t("a", "X", Some(100.0)), t("b", "Y", Some(128.0)), t("c", "Z", Some(127.0)), t("d", "Y", Some(126.0))];
        let out = chain(Some(128.0), "W", cands, 2, &mut rand::rng());
        let ids: Vec<&str> = out.iter().map(|x| x.source_id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert!(!ids.contains(&"a"), "{ids:?}");
        assert!(out.windows(2).all(|w| artist_key(&w[0].artist) != artist_key(&w[1].artist)), "{ids:?}");
    }
}
