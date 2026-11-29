//! Analyse d'un fichier audio pour l'AutoMix (`app/services/audio_analysis.py`) : sonie, début réel, moment où le
//! titre retombe (outro) et fin réelle. Une seule passe ffmpeg avec le filtre `ebur128` (norme EBU R128) : sonie
//! intégrée (LUFS) puis, toutes les 100 ms, sonie instantanée (M) et à court terme (S). Puis tempo et tonalité (`audio_features.rs`).
//! Lancé en priorité basse.

use std::{path::Path, process::Stdio, sync::LazyLock, time::Duration};

use regex::Regex;
use tokio::{process::Command, time::timeout};

use crate::{audio_features, repo::AnalysisRow};

static FRAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"t:\s*([\d.]+).*?M:\s*(-?[\d.]+|-inf)\s+S:\s*(-?[\d.]+|-inf)").unwrap());
static INTEGRATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Integrated loudness:\s*\n\s*I:\s*(-?[\d.]+)\s*LUFS").unwrap());
/// En dessous : silence (ou presque).
const SILENCE_LUFS: f64 = -45.0;
/// Écart à la sonie moyenne sous lequel le titre n'est plus « plein ».
const OUTRO_DROP_LU: f64 = 6.0;
const MAX_INTRO_SKIP: f64 = 15.0;

/// Version de l'analyse : les titres analysés avant sont refaits.
pub const VERSION: i64 = 2;

fn value(text: &str) -> f64 {
    if text == "-inf" { -120.0 } else { text.parse().unwrap_or(f64::NAN) }
}

/// `round(x, 1)` de Python : arrondi exact de la valeur binaire (le formatage de Rust fait de même).
fn round1(x: f64) -> f64 {
    format!("{x:.1}").parse().unwrap_or(x)
}

pub fn parse_ebur128(stderr: &str) -> Option<AnalysisRow> {
    let frames: Vec<(f64, f64, f64)> = FRAME.captures_iter(stderr).filter_map(|c| Some((c[1].parse().ok()?, value(&c[2]), value(&c[3])))).collect();
    let integrated: f64 = INTEGRATED.captures_iter(stderr).last()?[1].parse().ok()?;
    if frames.len() < 20 {
        return None;
    }
    let duration = frames.last()?.0;
    let audible: Vec<f64> = frames.iter().filter(|(_, m, _)| *m > SILENCE_LUFS).map(|(t, ..)| *t).collect();
    let (first, last) = (*audible.first()?, *audible.last()?);
    let start = (first - 0.3).max(0.0).min(MAX_INTRO_SKIP);
    let end = duration.min(last + 0.3);
    let last_full = frames.iter().filter(|(t, _, s)| *s >= integrated - OUTRO_DROP_LU && *t <= end).map(|(t, ..)| *t).last().unwrap_or(end - 8.0);
    // L'enchaînement se place dans les 30 dernières secondes, et dure au moins 3 s.
    let mix_out = last_full.max(end - 30.0).min(end - 3.0);
    Some(AnalysisRow { loudness: round1(integrated), start: round1(start), mix_out: round1(mix_out.max(start)), end_time: round1(end), duration: round1(duration), ..AnalysisRow::default() })
}

fn ffmpeg_command(ffmpeg: &str) -> Command {
    if cfg!(unix) {
        let mut c = Command::new("nice");
        c.args(["-n", "10", ffmpeg]);
        c
    } else {
        Command::new(ffmpeg)
    }
}

async fn run(mut cmd: Command, seconds: u64, path: &Path) -> Option<std::process::Output> {
    match timeout(Duration::from_secs(seconds), cmd.stdin(Stdio::null()).kill_on_drop(true).output()).await {
        Ok(Ok(o)) => Some(o),
        _ => {
            tracing::info!("Analyse audio impossible pour {}", path.display());
            None
        }
    }
}

/// Tempo et tonalité : le titre décodé en mono à 11 025 Hz, puis calculé hors de la boucle asynchrone.
async fn features(path: &Path, ffmpeg: &str) -> (Option<audio_features::Tempo>, Option<audio_features::Key>) {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-i"]).arg(path).args(audio_features::DECODE_ARGS);
    let Some(out) = run(cmd, 120, path).await.filter(|o| o.status.success() && o.stdout.len() >= audio_features::MIN_BYTES) else { return (None, None) };
    tokio::task::spawn_blocking(move || {
        let samples: Vec<f32> = out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        audio_features::analyze(&samples)
    })
    .await
    .unwrap_or((None, None))
}

pub async fn analyze(path: &Path, ffmpeg: &str) -> Option<AnalysisRow> {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.args(["-hide_banner", "-nostats", "-i"]).arg(path).args(["-af", "ebur128=framelog=info", "-f", "null", "-"]);
    let output = run(cmd, 180, path).await?;
    let Some(mut analysis) = parse_ebur128(&String::from_utf8_lossy(&output.stderr)) else {
        tracing::info!("Analyse audio illisible pour {}", path.file_name().and_then(|n| n.to_str()).unwrap_or(""));
        return None;
    };
    let (tempo, key) = features(path, ffmpeg).await;
    if let Some(t) = tempo {
        (analysis.bpm, analysis.beat_offset, analysis.downbeat, analysis.tempo_confidence) = (Some(t.bpm), Some(t.beat_offset), Some(t.downbeat), Some(t.confidence));
    }
    if let Some(k) = key {
        (analysis.key_camelot, analysis.key_name, analysis.key_confidence) = (Some(k.camelot), Some(k.name), Some(k.confidence));
    }
    Some(analysis)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(frames: &[(f64, &str, &str)], integrated: &str) -> String {
        let mut s: String = frames.iter().map(|(t, m, sh)| format!("[Parsed_ebur128_0 @ 0x1] t: {t:<10} TARGET:-23 LUFS    M: {m:>6} S: {sh:>6}     I: -20.0 LUFS     LRA:   0.0 LU\n")).collect();
        s.push_str(&format!("[Parsed_ebur128_0 @ 0x1] Summary:\n\n  Integrated loudness:\n    I:         {integrated} LUFS\n    Threshold: -30.0 LUFS\n"));
        s
    }

    #[test]
    fn analyse_comme_python() {
        // Valeurs lues dans `parse_ebur128` de Python (voir docs/RUST_MIGRATION.md).
        let mut frames: Vec<(f64, &str, &str)> = vec![(0.1, "-inf", "-inf"), (0.2, "-60.0", "-inf"), (0.3, "-40.0", "-50.0")];
        for i in 0..60 {
            frames.push((0.4 + f64::from(i) * 0.1, "-14.0", "-14.5"));
        }
        for i in 0..20 {
            frames.push((6.4 + f64::from(i) * 0.1, "-30.0", "-30.0"));
        }
        let got = parse_ebur128(&log(&frames, "-14.3")).unwrap();
        let want = AnalysisRow { loudness: -14.3, start: 0.0, mix_out: 5.3, end_time: 8.3, duration: 8.3, ..AnalysisRow::default() };
        assert_eq!((got.loudness, got.start, got.mix_out, got.end_time, got.duration), (want.loudness, want.start, want.mix_out, want.end_time, want.duration));
        // Trop court, ou silence total : pas d'analyse.
        assert!(parse_ebur128(&log(&frames[..10], "-14.3")).is_none());
        assert!(parse_ebur128(&log(&[(0.1, "-inf", "-inf"); 30], "-70.0")).is_none());
        assert_eq!(round1(0.25), 0.2); // arrondi exact de la valeur binaire, comme Python
        assert_eq!(round1(0.35), 0.3);
    }
}

/// Analyse réelle (`SONA_AUDIO=<fichier> cargo test live_analyse -- --ignored --nocapture`).
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "ffmpeg"]
    async fn live_analyse() {
        let audio = std::path::PathBuf::from(std::env::var("SONA_AUDIO").expect("SONA_AUDIO"));
        println!("ANALYSE {:?}", analyze(&audio, &crate::ytdlp::resolve_ffmpeg()).await);
    }
}
