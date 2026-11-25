//! DJ vocal (`app/services/dj_voice.py`, `GET /dj/intro`) : les annonces entre deux titres, écrites d'après tes écoutes puis lues par une
//! voix neuronale Microsoft Edge. Le texte est celui de Python mot pour mot (même tirage). La voix passe par le programme `edge-tts`, en
//! sous-processus comme yt-dlp : le protocole (et sa clé de contrôle) change côté Microsoft, mieux vaut suivre ses mises à jour que le recopier.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Query, RawQuery, State},
    http::StatusCode,
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{Datelike, Duration as Days, Timelike, Utc};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::int_param;
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    random_py::PyRandom,
    repo, stats,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/dj/intro", get(intro))
}

const VOICES: [(&str, &str); 4] = [("remy", "fr-FR-RemyMultilingualNeural"), ("vivienne", "fr-FR-VivienneMultilingualNeural"), ("henri", "fr-FR-HenriNeural"), ("denise", "fr-FR-DeniseNeural")];
const CACHE_LIMIT: usize = 400;

struct Context<'a> {
    title: &'a str,
    artist: &'a str,
    previous_title: Option<&'a str>,
    previous_artist: Option<&'a str>,
    track_plays: usize,
    artist_plays: usize,
    new_artist: bool,
    hour: u32,
    year: Option<i64>,
}

/// Titre lisible à voix haute : sans « (feat. …) », « - Remastered »…
fn clean(text: &str) -> String {
    let mut text = text.to_owned();
    for cut in [" (feat", " (ft", " [feat", " - Remaster", " - Radio Edit", " (Remaster", " - Live"] {
        let wanted = cut.to_lowercase();
        let found = text.char_indices().map(|(i, _)| i).find(|i| text[*i..].to_lowercase().starts_with(&wanted));
        if let Some(i) = found.filter(|i| *i > 0) {
            text.truncate(i);
        }
    }
    text.trim().to_owned()
}

fn pick(rng: &mut PyRandom, options: &[String]) -> String {
    rng.choice(options).cloned().unwrap_or_default()
}

/// Une ou deux phrases, comme à la radio.
fn script(ctx: &Context, rng: &mut PyRandom, this_year: i64) -> String {
    let (title, artist) = (clean(ctx.title), clean(ctx.artist));
    let prev_title = ctx.previous_title.filter(|t| !t.is_empty()).map(clean).filter(|t| !t.is_empty());
    let same_artist = ctx.previous_artist.is_some_and(|p| !p.is_empty() && p.to_lowercase() == ctx.artist.to_lowercase());
    let all = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();

    let mood = if ctx.hour >= 23 || ctx.hour < 5 {
        pick(rng, &all(&["Pour la nuit…", "Il se fait tard.", "Musique de nuit."]))
    } else if ctx.hour < 10 {
        pick(rng, &all(&["Bien le bonjour.", "On se réveille en douceur.", "Pour bien démarrer la journée."]))
    } else if (17..20).contains(&ctx.hour) {
        pick(rng, &all(&["Fin de journée.", "On lève le pied."]))
    } else {
        String::new()
    };

    let options: Vec<String> = if ctx.new_artist {
        vec![
            format!("Une découverte pour toi : {artist}, avec {title}."),
            format!("Tu ne connais peut-être pas encore {artist}… Écoute ça : {title}."),
            format!("Nouveau venu dans ta playlist : {artist}. Le titre : {title}."),
        ]
    } else if ctx.track_plays >= 8 {
        vec![
            format!("Celui-là, tu l'as écouté {} fois ces dernières semaines… {title}, de {artist}.", ctx.track_plays),
            format!("Ton titre du moment, visiblement : {title}, de {artist}."),
            format!("On ne s'en lasse pas : {title}, de {artist}."),
        ]
    } else if same_artist {
        vec![format!("On reste avec {artist} : {title}."), format!("Encore {artist}, avec {title}."), format!("Toujours {artist}. Voici {title}.")]
    } else if ctx.artist_plays >= 15 {
        vec![format!("Un artiste que tu connais bien : {artist}, avec {title}."), format!("Retour de {artist}, avec {title}."), format!("{artist}, un habitué. Voici {title}.")]
    } else {
        vec![
            format!("On enchaîne avec {title}, de {artist}."),
            format!("Voici {artist}, avec {title}."),
            format!("Place à {artist} : {title}."),
            format!("Et maintenant, {title}, de {artist}."),
            format!("Tu écoutes {title}, de {artist}."),
        ]
    };
    let mut line = pick(rng, &options);
    // L'ordre des tirages doit rester celui de Python (chaque condition évaluée avant le tirage).
    if let Some(prev) = &prev_title {
        if !same_artist && rng.random() < 0.3 {
            line = format!("C'était {prev}. {line}");
        }
    }
    if let Some(year) = ctx.year.filter(|y| *y != 0 && *y < this_year - 12) {
        if rng.random() < 0.4 {
            line.push_str(&format!(" Un classique de {year}."));
        }
    }
    if !mood.is_empty() && rng.random() < 0.35 {
        line = format!("{mood} {line}");
    }
    line
}

/// `edge-tts` : celui du venv du dépôt, sinon celui du PATH.
fn edge_tts(root: &Path) -> PathBuf {
    std::env::var_os("EDGE_TTS_PATH")
        .map(PathBuf::from)
        .or_else(|| ["Scripts", "bin"].iter().flat_map(|d| ["edge-tts.exe", "edge-tts"].map(|n| root.join(".venv").join(d).join(n))).find(|p| p.is_file()))
        .unwrap_or_else(|| "edge-tts".into())
}

fn trim_cache(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> =
        entries.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "mp3")).filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?))).collect();
    files.sort_by_key(|f| f.1);
    for (path, _) in files.iter().take(files.len().saturating_sub(CACHE_LIMIT)) {
        let _ = std::fs::remove_file(path);
    }
}

/// L'annonce en MP3, mise en cache sur disque ; `None` si la voix est injoignable (l'app lit alors le texte elle-même).
async fn speak(s: &AppState, text: &str, voice: &str) -> Option<Vec<u8>> {
    let voice = VOICES.iter().find(|(k, _)| *k == voice).map_or(VOICES[0].1, |(_, v)| v);
    let dir = s.settings.database_path.parent()?.join("dj_cache");
    let path = dir.join(format!("{}.mp3", &hex::encode(Sha1::digest(format!("{voice}|{text}").as_bytes()))[..20]));
    if let Ok(audio) = tokio::fs::read(&path).await {
        return Some(audio);
    }
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let partial = path.with_extension("part");
    let mut cmd = tokio::process::Command::new(edge_tts(&s.settings.root));
    cmd.args(["--voice", voice, "--rate=+4%"]).arg(format!("--text={text}")).arg("--write-media").arg(&partial).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).kill_on_drop(true);
    let ran = tokio::time::timeout(Duration::from_secs(45), cmd.output()).await;
    if !matches!(&ran, Ok(Ok(out)) if out.status.success()) {
        tracing::info!("DJ vocal : voix neuronale indisponible");
        let _ = tokio::fs::remove_file(&partial).await;
        return None;
    }
    let audio = tokio::fs::read(&partial).await.ok().filter(|a| !a.is_empty())?;
    if tokio::fs::rename(&partial, &path).await.is_ok() {
        let dir = dir.clone();
        let _ = tokio::task::spawn_blocking(move || trim_cache(&dir)).await;
    }
    Some(audio)
}

async fn intro(State(s): State<AppState>, Approved(c): Approved, RawQuery(raw): RawQuery, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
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
    let year = if q.contains_key("year") { Some(int_param(raw.as_deref(), "year", 0, i64::MIN, None)?) } else { None };
    let (title, artist) = (q["title"].as_str(), q["artist"].as_str());
    let (previous_title, previous_artist) = (q.get("prev_title").map(String::as_str), q.get("prev_artist").map(String::as_str));

    let now = Utc::now();
    let since = stats::to_utc_iso(&(now - Days::days(60)));
    let recent = repo::plays_between(&s.db, c.user_id, Some(&since), None).await.map_err(ApiError::internal)?;
    let first_seen = repo::plays_first_by_artist(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    let (key_title, key_artist) = (title.to_lowercase(), artist.to_lowercase());
    let ctx = Context {
        title,
        artist,
        previous_title,
        previous_artist,
        track_plays: recent.iter().filter(|p| p.title.to_lowercase() == key_title && p.artist.to_lowercase() == key_artist).count(),
        artist_plays: recent.iter().filter(|p| p.artist.to_lowercase() == key_artist).count(),
        new_artist: !first_seen.contains_key(&key_artist),
        hour: now.with_timezone(&stats::resolve_tz(q.get("tz").map(String::as_str))).hour(),
        year,
    };
    // Même annonce pour un même titre dans la journée : le cache de voix sert.
    let mut rng = PyRandom::seeded(&format!("{}|{key_title}|{key_artist}|{}|{}", c.user_id, now.date_naive(), previous_title.unwrap_or("None")));
    let text = script(&ctx, &mut rng, i64::from(chrono::Local::now().year()));
    let audio = speak(&s, &text, q.get("voice").map_or("remy", String::as_str)).await;
    Ok(Json(json!({ "text": text, "audio": audio.map(|a| STANDARD.encode(a)) })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Annonces calculées par `dj_voice.script` de Python avec les mêmes graines.
    #[test]
    fn memes_annonces_que_python() {
        let cases: Value = serde_json::from_str(include_str!("dj_fixtures.json")).unwrap();
        for (i, case) in cases.as_array().unwrap().iter().enumerate() {
            let c = &case["ctx"];
            let s = |k: &str| c[k].as_str();
            let ctx = Context {
                title: s("title").unwrap(),
                artist: s("artist").unwrap(),
                previous_title: s("previous_title"),
                previous_artist: s("previous_artist"),
                track_plays: c["track_plays"].as_u64().unwrap() as usize,
                artist_plays: c["artist_plays"].as_u64().unwrap() as usize,
                new_artist: c["new_artist"].as_bool().unwrap(),
                hour: c["hour"].as_u64().unwrap() as u32,
                year: c["year"].as_i64(),
            };
            let mut rng = PyRandom::seeded(case["seed"].as_str().unwrap());
            assert_eq!(script(&ctx, &mut rng, case["this_year"].as_i64().unwrap()), case["text"].as_str().unwrap(), "cas {i}");
        }
    }
}
