//! Analyse d'un fichier audio pour l'AutoMix (`app/services/audio_analysis.py`) : sonie, début réel, moment où le
//! titre retombe (outro) et fin réelle. Une seule passe ffmpeg avec le filtre `ebur128` (norme EBU R128) : sonie
//! intégrée (LUFS) puis, toutes les 100 ms, sonie instantanée (M) et à court terme (S). Lancé en priorité basse.

#![allow(dead_code)] // branché par le groupe lecture (étape 3b-3)

use std::{path::Path, process::Stdio, sync::LazyLock, time::Duration};

use regex::Regex;
use tokio::{process::Command, time::timeout};

use crate::repo::AnalysisRow;

static FRAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"t:\s*([\d.]+).*?M:\s*(-?[\d.]+|-inf)\s+S:\s*(-?[\d.]+|-inf)").unwrap());
static INTEGRATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Integrated loudness:\s*\n\s*I:\s*(-?[\d.]+)\s*LUFS").unwrap());
/// En dessous : silence (ou presque).
const SILENCE_LUFS: f64 = -45.0;
/// Écart à la sonie moyenne sous lequel le titre n'est plus « plein ».
const OUTRO_DROP_LU: f64 = 6.0;
const MAX_INTRO_SKIP: f64 = 15.0;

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
    Some(AnalysisRow { loudness: round1(integrated), start: round1(start), mix_out: round1(mix_out.max(start)), end_time: round1(end), duration: round1(duration) })
}

pub async fn analyze(path: &Path, ffmpeg: &str) -> Option<AnalysisRow> {
    let args = ["-hide_banner", "-nostats", "-i"];
    let mut cmd = if cfg!(unix) {
        let mut c = Command::new("nice");
        c.args(["-n", "10", ffmpeg]);
        c
    } else {
        Command::new(ffmpeg)
    };
    cmd.args(args).arg(path).args(["-af", "ebur128=framelog=info", "-f", "null", "-"]).stdin(Stdio::null());
    let output = match timeout(Duration::from_secs(180), cmd.output()).await {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => {
            tracing::info!("Analyse audio impossible pour {} : {e}", path.display());
            return None;
        }
        Err(_) => {
            tracing::info!("Analyse audio trop longue pour {}", path.display());
            return None;
        }
    };
    let analysis = parse_ebur128(&String::from_utf8_lossy(&output.stderr));
    if analysis.is_none() {
        tracing::info!("Analyse audio illisible pour {}", path.file_name().and_then(|n| n.to_str()).unwrap_or(""));
    }
    analysis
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
        let want = AnalysisRow { loudness: -14.3, start: 0.0, mix_out: 5.3, end_time: 8.3, duration: 8.3 };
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
