//! Vérification qu'un audio téléchargé est bien le morceau demandé (`app/services/audio_match.py`) : un titre
//! et une durée identiques ne prouvent rien (reposts retouchés pour échapper au Content ID, instrus publiées
//! sous le titre du morceau). On compare donc l'empreinte chromaprint de l'audio à celle de l'extrait officiel
//! de 30 s. Sans extrait ou sans chromaprint, la comparaison est sautée et le choix du résolveur s'applique.

#![allow(dead_code)] // branché par le groupe lecture (étape 3b-3)

use std::{
    collections::HashMap,
    path::Path,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use lofty::prelude::*;
use tokio::{process::Command, time::timeout};

use crate::models::TrackInfo;

/// Écart d'empreinte (part des bits qui diffèrent) au-delà duquel l'audio n'est pas l'enregistrement de
/// l'extrait officiel (mesures du 2026-09-15 : 0,04–0,11 pour le même enregistrement ; 0,21–0,32 pour une
/// instru sur le même master ; ≈0,46 entre deux morceaux sans rapport).
pub const SAME_RECORDING_MAX_ERROR: f64 = 0.15;
/// Chromaprint produit ~8 valeurs par seconde : sous ~5 s, la comparaison ne prouve plus rien.
const MIN_FINGERPRINT_LENGTH: usize = 40;
const LENGTH_TOLERANCE: f64 = 15.0;
const LENGTH_TOLERANCE_RATIO: f64 = 0.08;
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(15);
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(120);

/// `error` : écart mesuré avec l'extrait officiel (1.0 si le fichier n'a pas la durée du morceau), ou `None`
/// si la vérification n'a pas pu avoir lieu. `reason` explique un rejet qui ne vient pas de l'empreinte, ou
/// pourquoi la vérification a été sautée.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub error: Option<f64>,
    pub reason: Option<String>,
}

impl Verdict {
    fn skipped(reason: impl Into<String>) -> Self {
        Verdict { error: None, reason: Some(reason.into()) }
    }

    pub fn rejected(&self) -> bool {
        self.error.is_some_and(|e| e > SAME_RECORDING_MAX_ERROR)
    }
}

/// Part minimale de bits différents entre l'extrait et le passage le plus ressemblant du morceau complet :
/// l'extrait est tiré d'un endroit inconnu du morceau, on le fait glisser sur toute la longueur.
pub fn alignment_error(excerpt: &[u32], full: &[u32]) -> f64 {
    let (excerpt, full) = if full.len() < excerpt.len() { (full, excerpt) } else { (excerpt, full) };
    let size = excerpt.len();
    assert!(size > 0, "empreinte vide");
    let mut fewest = size as u64 * 32;
    for offset in 0..=(full.len() - size) {
        let mut differing = 0u64;
        for (a, b) in excerpt.iter().zip(&full[offset..offset + size]) {
            differing += u64::from((a ^ b).count_ones());
            if differing >= fewest {
                break;
            }
        }
        fewest = fewest.min(differing);
    }
    fewest as f64 / (size as f64 * 32.0)
}

pub fn length_matches(expected_seconds: i64, actual_seconds: f64) -> bool {
    let allowed = LENGTH_TOLERANCE.max(expected_seconds as f64 * LENGTH_TOLERANCE_RATIO);
    (actual_seconds - expected_seconds as f64).abs() <= allowed
}

static CHROMAPRINT: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Mutex::default);

/// ffmpeg sait-il calculer une empreinte chromaprint ? (paquets Ubuntu/Debian oui, builds minimales parfois non)
pub async fn chromaprint_available(ffmpeg: &str) -> bool {
    if let Some(known) = CHROMAPRINT.lock().unwrap().get(ffmpeg) {
        return *known;
    }
    let output = timeout(Duration::from_secs(30), Command::new(ffmpeg).args(["-hide_banner", "-muxers"]).stdin(Stdio::null()).output()).await;
    let available = matches!(&output, Ok(Ok(o)) if String::from_utf8_lossy(&o.stdout).contains("chromaprint"));
    if !available {
        tracing::warn!("ffmpeg ({ffmpeg}) sans chromaprint : l'audio ne sera pas comparé à l'extrait officiel");
    }
    CHROMAPRINT.lock().unwrap().insert(ffmpeg.to_owned(), available);
    available
}

/// Empreinte chromaprint brute (entiers 32 bits) d'un fichier audio.
pub async fn fingerprint(ffmpeg: &str, audio: &Path) -> Result<Vec<u32>, String> {
    let dir = tempfile::Builder::new().prefix("sona-fp-").tempdir().map_err(|e| e.to_string())?;
    let output = dir.path().join("fingerprint.raw");
    // `-nostdin` : sinon ffmpeg lit l'entrée standard et avale ce qui s'y trouve.
    let run = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(audio)
        .args(["-ac", "1", "-f", "chromaprint", "-fp_format", "raw"])
        .arg(&output)
        .stdin(Stdio::null())
        .output();
    let result = timeout(FFMPEG_TIMEOUT, run).await.map_err(|_| "délai dépassé".to_owned())?.map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    let raw = tokio::fs::read(&output).await.map_err(|e| e.to_string())?;
    Ok(raw.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn audio_length(audio: &Path) -> Option<f64> {
    let secs = lofty::read_from_path(audio).ok()?.properties().duration().as_secs_f64();
    (secs > 0.0).then_some(secs)
}

/// Vérifie que l'audio téléchargé est bien le morceau demandé.
pub async fn verify_recording(track: &TrackInfo, audio: &Path, ffmpeg: &str) -> Verdict {
    let path = audio.to_owned();
    let length = tokio::task::spawn_blocking(move || audio_length(&path)).await.ok().flatten();
    if let (Some(expected), Some(actual)) = (track.duration_seconds.filter(|d| *d != 0), length) {
        if !length_matches(expected, actual) {
            // Typiquement l'extrait de 30 s d'un titre SoundCloud réservé aux abonnés : il ressemble parfaitement
            // à l'extrait officiel, mais ce n'est pas le morceau entier.
            return Verdict { error: Some(1.0), reason: Some(format!("fichier de {actual:.0} s au lieu de {expected} s")) };
        }
    }
    let Some(preview_url) = track.preview_url.as_deref().filter(|u| !u.is_empty()) else { return Verdict::skipped("pas d'extrait officiel") };
    if !chromaprint_available(ffmpeg).await {
        return Verdict::skipped("ffmpeg sans chromaprint");
    }
    let content = match fetch_preview(preview_url).await {
        Ok(c) => c,
        Err(kind) => return Verdict::skipped(format!("extrait officiel inaccessible ({kind})")),
    };
    let prints = async {
        let dir = tempfile::Builder::new().prefix("sona-preview-").tempdir().map_err(|e| e.to_string())?;
        let preview = dir.path().join("preview");
        tokio::fs::write(&preview, &content).await.map_err(|e| e.to_string())?;
        let excerpt = fingerprint(ffmpeg, &preview).await?;
        let full = fingerprint(ffmpeg, audio).await?;
        Ok::<_, String>((excerpt, full))
    }
    .await;
    // Une empreinte ratée ne doit pas priver l'utilisateur de son morceau.
    let (excerpt, full) = match prints {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("Empreinte audio impossible pour {}: {e}", audio.file_name().and_then(|n| n.to_str()).unwrap_or(""));
            return Verdict::skipped("empreinte impossible");
        }
    };
    if excerpt.len().min(full.len()) < MIN_FINGERPRINT_LENGTH {
        return Verdict::skipped("extrait trop court pour comparer");
    }
    let error = tokio::task::spawn_blocking(move || alignment_error(&excerpt, &full)).await.ok();
    Verdict { error, reason: None }
}

async fn fetch_preview(url: &str) -> Result<Vec<u8>, &'static str> {
    let client = reqwest::Client::builder().timeout(PREVIEW_TIMEOUT).build().map_err(|_| "Error")?;
    let resp = client.get(url).send().await.map_err(|e| if e.is_timeout() { "ReadTimeout" } else { "ConnectError" })?;
    let resp = resp.error_for_status().map_err(|_| "HTTPStatusError")?;
    resp.bytes().await.map(|b| b.to_vec()).map_err(|_| "ReadError")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignement_comme_python() {
        // Valeurs lues dans `alignment_error` de Python (voir `tests/gen_audio_fixture.py`).
        let corpus: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/alignment_cases.json")).unwrap();
        let list = |v: &serde_json::Value| -> Vec<u32> { v.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as u32).collect() };
        for (i, case) in corpus.as_array().unwrap().iter().enumerate() {
            let got = alignment_error(&list(&case["excerpt"]), &list(&case["full"]));
            assert_eq!(got, case["error"].as_f64().unwrap(), "cas {i}");
        }
        assert!(corpus.as_array().unwrap().len() >= 20);
    }

    #[test]
    fn durees() {
        assert!(length_matches(200, 216.0) && !length_matches(200, 217.0)); // 8 % de 200 = 16 s (> 15 s)
        assert!(length_matches(100, 115.0) && !length_matches(100, 116.0)); // 8 % de 100 = 8 s < 15 s : la tolérance fixe l'emporte
        assert!(length_matches(300, 324.0) && !length_matches(300, 325.0)); // 8 % de 300 = 24 s
    }
}

/// Vérification réelle (`SONA_AUDIO=<fichier> cargo test live_verification -- --ignored --nocapture`) : l'audio
/// contre l'extrait officiel Deezer de « Harder, Better, Faster, Stronger ».
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "réseau"]
    async fn live_verification() {
        let ffmpeg = crate::ytdlp::resolve_ffmpeg();
        let audio = std::path::PathBuf::from(std::env::var("SONA_AUDIO").expect("SONA_AUDIO"));
        let deezer = crate::deezer::Deezer::new("https://api.deezer.com");
        let reference = deezer.track("3135556").await.unwrap();
        let prints = fingerprint(&ffmpeg, &audio).await.unwrap();
        println!("EMPREINTE {} valeurs, somme {}", prints.len(), prints.iter().fold(0u64, |a, v| a.wrapping_add(u64::from(*v))));
        let mut track = reference.clone();
        track.duration_seconds = Some(635); // la durée de « Big Buck Bunny » : seule l'empreinte doit trancher
        let verdict = verify_recording(&track, &audio, &ffmpeg).await;
        println!("VERDICT {:?} rejeté={}", verdict.error, verdict.rejected());
        track.duration_seconds = Some(226);
        let verdict = verify_recording(&track, &audio, &ffmpeg).await;
        println!("VERDICT durée {:?} {:?}", verdict.error, verdict.reason);
        track.preview_url = None;
        println!("VERDICT sans extrait {:?}", verify_recording(&track, &audio, &ffmpeg).await.reason);
    }
}
