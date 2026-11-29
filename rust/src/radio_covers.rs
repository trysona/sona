//! Covers des radios (`app/services/radio_covers.py`) : un artiste en vue de la station, détouré de sa photo par U²-Net.
//!
//! Le modèle (`u2net_human_seg.onnx`, releases de danielgatis/rembg) est à poser dans `MODELS_DIR` ; sans lui, pas de portrait : la
//! cover dessinée par le web reste entière. Images lues, redimensionnées et écrites par ffmpeg ; le modèle tourne dans un processus
//! à part (`sona mask …`) qui rend ses ~400 Mo en se terminant.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use tokio::{io::AsyncWriteExt, process::Command};

use crate::{app::AppState, config::Settings, models::TrackInfo};

const MODEL_NAME: &str = "u2net_human_seg.onnx";
const TTL: Duration = Duration::from_secs(7 * 24 * 3600);
const RETRY_AFTER: Duration = Duration::from_secs(3600);
const CANDIDATES: usize = 5;
/// Côté de l'entrée du modèle.
pub const SIDE: usize = 320;

fn cover_dir(settings: &Settings) -> PathBuf {
    settings.models_dir.parent().unwrap_or(Path::new(".")).join("cache").join("radio_covers")
}

/// Artistes de la station, du plus présent au moins présent (à égalité, l'ordre de la station), sans ceux qu'une autre cover montre.
fn candidates(tracks: &[TrackInfo], taken: &HashSet<String>) -> Vec<String> {
    let mut count: Vec<(String, usize)> = Vec::new();
    for id in tracks.iter().filter(|t| t.source == "deezer").filter_map(|t| t.artist_source_id.as_ref()).filter(|i| !i.is_empty()) {
        match count.iter_mut().find(|c| c.0 == *id) {
            Some(c) => c.1 += 1,
            None => count.push((id.clone(), 1)),
        }
    }
    count.sort_by(|a, b| b.1.cmp(&a.1));
    let ordered: Vec<String> = count.into_iter().map(|c| c.0).collect();
    let fresh: Vec<String> = ordered.iter().filter(|i| !taken.contains(*i)).cloned().collect();
    (if fresh.is_empty() { ordered } else { fresh }).into_iter().take(CANDIDATES).collect()
}

/// Cadre (gauche, haut, droite, bas — droite et bas exclus) de la personne ; None si le masque ne ressemble pas à une personne sur un
/// fond (logo, paysage, image pleine).
fn frame(mask: &[u8], width: usize, height: usize) -> Option<(usize, usize, usize, usize)> {
    let solid: Vec<(usize, usize)> = mask.iter().enumerate().filter(|(_, v)| **v > 128).map(|(i, _)| (i % width, i / width)).collect();
    let covered = solid.len() as f64 / (width * height) as f64;
    if !(0.12..=0.9).contains(&covered) {
        return None;
    }
    let left = solid.iter().map(|p| p.0).min()?;
    let right = solid.iter().map(|p| p.0).max()? + 1;
    let top = solid.iter().map(|p| p.1).min()?;
    let bottom = solid.iter().map(|p| p.1).max()? + 1;
    // Une tête n'a pas le dessus plat : un haut presque plein, c'est le fond de la photo resté entier.
    let row = top + (bottom - top) / 50;
    let full = mask[row * width + left..row * width + right].iter().filter(|v| **v > 128).count();
    (full as f64 <= 0.75 * (right - left) as f64).then_some((left, top, right, bottom))
}

/// Un programme nourri par son entrée, sa sortie en retour.
async fn pipe(mut command: Command, input: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().expect("entrée");
    let feed = tokio::spawn(async move { stdin.write_all(&input).await });
    let out = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output()).await.map_err(|_| "trop long")?.map_err(|e| e.to_string())?;
    let _ = feed.await;
    if !out.status.success() {
        return Err("traitement de l'image impossible".into());
    }
    Ok(out.stdout)
}

async fn ffmpeg(settings: &Settings, args: &[&str], input: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut command = Command::new(&settings.ffmpeg_path);
    command.args(["-nostdin", "-v", "error"]).args(args).arg("pipe:1");
    pipe(command, input).await
}

/// Redimensionnement d'une image brute (`rgb24`, `gray`, `rgba`).
async fn scale(settings: &Settings, data: Vec<u8>, format: &str, from: (usize, usize), to: (usize, usize)) -> Result<Vec<u8>, String> {
    let (size, filter) = (format!("{}x{}", from.0, from.1), format!("scale={}:{}:flags=lanczos", to.0, to.1));
    ffmpeg(settings, &["-f", "rawvideo", "-pix_fmt", format, "-s", &size, "-i", "pipe:0", "-vf", &filter, "-f", "rawvideo", "-pix_fmt", format], data).await
}

/// PPM binaire : « P6, largeur, hauteur, 255 » puis les pixels.
fn parse_ppm(data: &[u8]) -> Option<(usize, usize, &[u8])> {
    let mut fields = Vec::new();
    let mut at = 0;
    while fields.len() < 4 {
        let start = at + data.get(at..)?.iter().position(|b| !b.is_ascii_whitespace())?;
        let end = start + data[start..].iter().position(u8::is_ascii_whitespace)?;
        fields.push(std::str::from_utf8(&data[start..end]).ok()?);
        at = end;
    }
    let (width, height): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let pixels = data.get(at + 1..at + 1 + width * height * 3)?;
    (fields[0] == "P6").then_some((width, height, pixels))
}

/// Photo → portrait détouré (WebP transparent, recadré sur la personne).
async fn cut_out(settings: &Settings, photo: Vec<u8>) -> Result<Option<Vec<u8>>, String> {
    let ppm = ffmpeg(settings, &["-i", "pipe:0", "-frames:v", "1", "-f", "image2pipe", "-c:v", "ppm"], photo).await?;
    let (width, height, rgb) = parse_ppm(&ppm).ok_or("photo illisible")?;
    let small = scale(settings, rgb.to_vec(), "rgb24", (width, height), (SIDE, SIDE)).await?;
    let mut model = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    model.arg("mask").arg(settings.models_dir.join(MODEL_NAME));
    if let Some(library) = crate::separation::onnx_library(&settings.root) {
        model.env("ORT_DYLIB_PATH", library);
    }
    let mask = pipe(model, small).await?;
    let mask = scale(settings, mask, "gray", (SIDE, SIDE), (width, height)).await?;
    if mask.len() != width * height {
        return Err("masque incomplet".into());
    }
    let Some((left, top, right, bottom)) = frame(&mask, width, height) else { return Ok(None) };
    let mut rgba = Vec::with_capacity((right - left) * (bottom - top) * 4);
    for y in top..bottom {
        for x in left..right {
            let i = y * width + x;
            rgba.extend_from_slice(&rgb[3 * i..3 * i + 3]);
            rgba.push(mask[i]);
        }
    }
    let size = format!("{}x{}", right - left, bottom - top);
    let shrink = "scale='min(600,iw)':'min(600,ih)':force_original_aspect_ratio=decrease:flags=lanczos";
    let webp = ffmpeg(settings, &["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", "pipe:0", "-vf", shrink, "-c:v", "libwebp", "-quality", "86", "-pix_fmt", "yuva420p", "-f", "webp"], rgba).await?;
    Ok(Some(webp))
}

async fn build(s: &AppState, radio_id: &str) -> Result<bool, String> {
    let folder = cover_dir(&s.settings);
    tokio::fs::create_dir_all(&folder).await.map_err(|e| e.to_string())?;
    let taken: HashSet<String> = std::fs::read_dir(&folder)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "artist") && p.file_stem().is_some_and(|n| n != radio_id))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect();
    // Les artistes les mieux placés dans les playlists de la radio ; à défaut, sa station.
    let tracks = match crate::radio_mix::best(s, radio_id, 60).await {
        Some(tracks) => tracks,
        None => s.deezer.radio_tracks(radio_id).await.map_err(|e| e.to_string())?,
    };
    for artist_id in candidates(&tracks, &taken) {
        let artist = s.deezer.artist(&artist_id).await.map_err(|e| e.to_string())?;
        let Some(url) = artist.picture_url.as_deref().filter(|u| !u.is_empty()) else { continue };
        let photo = async { s.http.get(url).timeout(Duration::from_secs(20)).send().await?.error_for_status()?.bytes().await }.await.map_err(|e| e.without_url().to_string())?;
        let portrait = {
            let _slot = s.playback.heavy_slot().await; // jamais en même temps qu'un téléchargement
            cut_out(&s.settings, photo.to_vec()).await?
        };
        if let Some(portrait) = portrait {
            let part = folder.join(format!("{radio_id}.part"));
            tokio::fs::write(&part, portrait).await.map_err(|e| e.to_string())?;
            tokio::fs::rename(&part, folder.join(format!("{radio_id}.webp"))).await.map_err(|e| e.to_string())?;
            tokio::fs::write(folder.join(format!("{radio_id}.artist")), &artist_id).await.map_err(|e| e.to_string())?;
            tracing::info!("Cover de la radio {radio_id} : {}", artist.name);
            return Ok(true);
        }
    }
    Ok(false)
}

/// Radio → en cours (None) ou dernier échec.
static STATE: LazyLock<Mutex<HashMap<String, Option<Instant>>>> = LazyLock::new(Default::default);
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Le portrait déjà prêt, ou None. Lance sa fabrication (ou son renouvellement) en arrière-plan quand il manque ou a plus d'une semaine.
pub fn cover(s: &AppState, radio_id: &str) -> Option<PathBuf> {
    let path = cover_dir(&s.settings).join(format!("{radio_id}.webp"));
    let age = std::fs::metadata(&path).ok().filter(|m| m.is_file()).map(|m| m.modified().ok().and_then(|t| t.elapsed().ok()).unwrap_or_default());
    let ready = age.is_some();
    if age.is_none_or(|a| a > TTL) && s.settings.models_dir.join(MODEL_NAME).is_file() {
        let mut state = STATE.lock().unwrap();
        let busy = match state.get(radio_id) {
            Some(None) => true,
            Some(Some(failed)) => failed.elapsed() < RETRY_AFTER,
            None => false,
        };
        if !busy {
            state.insert(radio_id.to_owned(), None);
            let (s, radio_id) = (s.clone(), radio_id.to_owned());
            tokio::spawn(async move {
                let _one = ONE.lock().await;
                let done = build(&s, &radio_id).await;
                if let Err(e) = &done {
                    tracing::warn!("Cover de la radio {radio_id} impossible : {e}");
                }
                let mut state = STATE.lock().unwrap();
                match done {
                    Ok(true) => state.remove(&radio_id),
                    _ => state.insert(radio_id, Some(Instant::now())),
                };
            });
        }
    }
    ready.then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadre_candidats_et_ppm() {
        // Une « tête » étroite au-dessus d'épaules larges : gardée ; un bloc au sommet plat : rejeté.
        let mut mask = vec![0u8; 100];
        for (y, xs) in [(2, 4..6), (3, 4..6), (4, 2..8), (5, 2..8), (6, 2..8)] {
            for x in xs {
                mask[y * 10 + x] = 255;
            }
        }
        assert_eq!(frame(&mask, 10, 10), Some((2, 2, 8, 7)));
        assert_eq!(frame(&vec![255u8; 100], 10, 10), None);
        assert_eq!(frame(&vec![0u8; 100], 10, 10), None);
        assert_eq!(parse_ppm(b"P6\n2 1\n255\nabcdef"), Some((2, 1, &b"abcdef"[..])));
        let t = |artist: &str| serde_json::from_value::<TrackInfo>(serde_json::json!({"source": "deezer", "source_id": "1", "title": "t", "artist": artist, "artist_source_id": artist})).unwrap();
        let tracks = [t("a"), t("b"), t("b"), t("c")];
        assert_eq!(candidates(&tracks, &HashSet::from(["a".to_owned()])), ["b", "c"]);
    }
}
