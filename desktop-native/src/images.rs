//! Pochettes : téléchargées une fois, gardées sur le disque, décodées hors du fil de l'interface,
//! coins arrondis cuits dans l'image (Slint n'arrondit pas ses enfants).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

use crate::api::http;

pub const SIZE: u32 = 300;

fn file_for(dir: &Path, url: &str) -> PathBuf {
    let name: String = Sha256::digest(url.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    dir.join("pochettes").join(format!("{name}.img"))
}

/// Pixels RGBA `SIZE` × `SIZE`, coins arrondis.
#[derive(Clone)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// La teinte d'une pochette pour le fond de page : sa couleur moyenne, assombrie (jamais plus claire que le texte ne le supporte).
pub fn tint(pixels: &Pixels) -> slint::Color {
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for p in pixels.rgba.chunks_exact(4).step_by(7).filter(|p| p[3] > 200) {
        for i in 0..3 {
            sum[i] += u64::from(p[i]);
        }
        n += 1;
    }
    if n == 0 {
        return slint::Color::from_argb_u8(0, 0, 0, 0);
    }
    let avg = [0, 1, 2].map(|i| (sum[i] / n) as f32);
    let peak = avg.iter().cloned().fold(1.0, f32::max);
    // La teinte garde son éclat relatif, puis le tout descend à ~46 % de luminosité.
    let k = 0.46 * 255.0 / peak;
    slint::Color::from_rgb_u8((avg[0] * k) as u8, (avg[1] * k) as u8, (avg[2] * k) as u8)
}

/// Alpha d'un coin arrondi de rayon `r` au point (x, y) d'une image `w` × `h` (bord lissé sur un pixel).
pub fn corner_alpha(x: u32, y: u32, w: u32, h: u32, r: f32) -> f32 {
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let dx = (r - fx).max(fx - (w as f32 - r)).max(0.0);
    let dy = (r - fy).max(fy - (h as f32 - r)).max(0.0);
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// Coins des cartes : part du côté.
const CORNER: f32 = 0.04;

pub fn decode_rounded(bytes: &[u8], corner: f32) -> Option<Pixels> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = image.resize_to_fill(SIZE, SIZE, image::imageops::FilterType::Triangle).to_rgba8();
    let (width, height) = image.dimensions();
    let mut rgba = image.into_raw();
    let radius = width as f32 * corner;
    for y in 0..height {
        for x in 0..width {
            let a = corner_alpha(x, y, width, height, radius);
            if a < 1.0 {
                let p = ((y * width + x) * 4 + 3) as usize;
                rgba[p] = (rgba[p] as f32 * a) as u8;
            }
        }
    }
    Some(Pixels { width, height, rgba })
}

/// Le fichier d'une pochette, depuis le disque, sinon depuis le réseau (puis gardé).
pub async fn bytes(dir: &Path, url: &str) -> Option<Vec<u8>> {
    let file = file_for(dir, url);
    if let Ok(bytes) = tokio::fs::read(&file).await {
        return Some(bytes);
    }
    let response = http().get(url).send().await.ok()?.error_for_status().ok()?;
    let bytes = response.bytes().await.ok()?.to_vec();
    if let Some(parent) = file.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    // Écrite à côté puis renommée : une coupure ne laisse jamais une pochette à moitié.
    static PART: AtomicU64 = AtomicU64::new(0);
    let part = file.with_extension(format!("part{}", PART.fetch_add(1, Ordering::Relaxed)));
    if tokio::fs::write(&part, &bytes).await.is_ok() && tokio::fs::rename(&part, &file).await.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    Some(bytes)
}

/// Une pochette illisible est jetée : elle sera redemandée.
pub fn forget(dir: &Path, url: &str) {
    let _ = std::fs::remove_file(file_for(dir, url));
}

/// Plafond des pochettes gardées (originales et tramées).
pub const CACHE_MAX: u64 = 300 * 1024 * 1024;

/// Au-delà de `max` octets, les plus anciennes partent.
pub fn prune(dir: &Path, max: u64) {
    let mut files: Vec<_> = ["pochettes", "demi-teinte"]
        .iter()
        .filter_map(|name| std::fs::read_dir(dir.join(name)).ok())
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= max {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// La grande pochette de « En lecture » (640 px, en couleur) et son fond flou, comme sur le site : la pochette
/// réduite, adoucie, plus saturée et assombrie, que la fenêtre étire derrière tout.
pub async fn big(dir: PathBuf, url: String) -> Option<(Pixels, Pixels)> {
    let bytes = bytes(&dir, &url).await?;
    tokio::task::spawn_blocking(move || {
        let image = image::load_from_memory(&bytes).ok()?;
        let art = image.resize_to_fill(640, 640, image::imageops::FilterType::Triangle).to_rgba8();
        let small = image::imageops::resize(&art, 40, 40, image::imageops::FilterType::Triangle);
        let mut small = image::imageops::blur(&small, 3.0);
        for p in small.pixels_mut() {
            let mean = (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) as f32 / 3.0;
            for c in 0..3 {
                // saturation x1,7 puis luminosité x0,62
                p[c] = ((mean + (f32::from(p[c]) - mean) * 1.7) * 0.62).clamp(0.0, 255.0) as u8;
            }
            p[3] = 255;
        }
        Some((Pixels { width: 640, height: 640, rgba: art.into_raw() }, Pixels { width: 40, height: 40, rgba: small.into_raw() }))
    })
    .await
    .ok()?
}

pub async fn load(dir: PathBuf, url: String) -> Option<Pixels> {
    load_rounded(dir, url, CORNER).await
}

/// `corner` : rayon des coins, en part du côté (0,5 : un disque).
pub async fn load_rounded(dir: PathBuf, url: String, corner: f32) -> Option<Pixels> {
    let bytes = bytes(&dir, &url).await?;
    tokio::task::spawn_blocking(move || {
        let pixels = decode_rounded(&bytes, corner);
        if pixels.is_none() {
            forget(&dir, &url);
        }
        pixels
    })
    .await
    .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_plus_anciennes_partent() {
        let dir = std::env::temp_dir().join(format!("sona-pochettes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("pochettes")).unwrap();
        let (old, new) = (dir.join("pochettes/a.img"), dir.join("pochettes/b.img"));
        std::fs::write(&old, [0u8; 100]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&new, [0u8; 100]).unwrap();
        prune(&dir, 150);
        assert!(!old.exists() && new.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn coins_arrondis_centre_plein() {
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(400, 300)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = decode_rounded(&png, CORNER).unwrap();
        assert_eq!((p.width, p.height), (SIZE, SIZE));
        let alpha = |x: u32, y: u32| p.rgba[((y * p.width + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(150, 150), 255);
        assert_eq!(alpha(150, 0), 255);
    }
}
