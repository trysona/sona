//! Les pochettes des mixes : noir et blanc, posées sur un papier clair et tramées de points. Calculées une fois
//! à la lecture de la pochette, puis gardées sur le disque (une version normale, une pour le survol).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::images::{self, Pixels};

// ── Réglages (en pixels d'une pochette affichée à 224, calculée deux fois plus grande) ──

pub const SIZE: u32 = 448;
const SCALE: f32 = 2.0;
/// Pas de la grille de points.
const PITCH: f32 = 5.0 * SCALE;
/// Rayon des points : du plus clair au plus sombre.
const DOT_MIN: f32 = 1.3 * SCALE;
const DOT_MAX: f32 = 1.9 * SCALE;
const DOT_ALPHA: f32 = 0.55;
const CONTRAST: f32 = 1.25;
const BRIGHTNESS: f32 = 1.05;
/// Papier (#ececec) et encre (#0a0a0a).
const PAPER: f32 = 236.0;
const INK: f32 = 10.0;
/// Au survol : un peu plus de contraste, des points plus discrets.
const HOVER_CONTRAST: f32 = 1.42;
const HOVER_DOT: f32 = 0.78;
const HOVER_ALPHA: f32 = 0.4;
const CORNER: f32 = 6.0 * SCALE;

/// La pochette tramée, `SIZE` × `SIZE`, coins arrondis.
pub fn render(bytes: &[u8], hover: bool) -> Option<Pixels> {
    let image = image::load_from_memory(bytes).ok()?;
    let gray = image.resize_to_fill(SIZE, SIZE, image::imageops::FilterType::Triangle).to_luma8();
    let (contrast, dot_alpha, shrink) = if hover { (HOVER_CONTRAST, HOVER_ALPHA, HOVER_DOT) } else { (CONTRAST, DOT_ALPHA, 1.0) };
    let tone = |v: u8| (((v as f32 / 255.0 - 0.5) * contrast + 0.5) * BRIGHTNESS).clamp(0.0, 1.0);
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let paper = tone(gray.get_pixel(x, y).0[0]) * PAPER;
            let center = |v: u32| ((v as f32 / PITCH).floor() + 0.5) * PITCH;
            let (cx, cy) = (center(x), center(y));
            let under = tone(gray.get_pixel((cx as u32).min(SIZE - 1), (cy as u32).min(SIZE - 1)).0[0]);
            let radius = (DOT_MIN + (DOT_MAX - DOT_MIN) * (1.0 - under)) * shrink;
            let coverage = (radius - (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) + 0.5).clamp(0.0, 1.0);
            let alpha = dot_alpha * coverage;
            let value = (paper * (1.0 - alpha) + INK * alpha).round() as u8;
            let corner = images::corner_alpha(x, y, SIZE, SIZE, CORNER);
            rgba.extend_from_slice(&[value, value, value, (corner * 255.0).round() as u8]);
        }
    }
    Some(Pixels { width: SIZE, height: SIZE, rgba })
}

fn file(dir: &Path, url: &str, hover: bool) -> PathBuf {
    let name: String = Sha256::digest(url.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    dir.join("demi-teinte").join(format!("{name}-{}.png", if hover { "survol" } else { "mix" }))
}

fn stored(path: &Path) -> Option<Pixels> {
    let image = image::open(path).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    (width == SIZE).then(|| Pixels { width, height, rgba: image.into_raw() })
}

fn save(path: &Path, pixels: &Pixels) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = image::save_buffer(path, &pixels.rgba, pixels.width, pixels.height, image::ExtendedColorType::Rgba8);
}

/// Les deux versions d'une pochette de mix : depuis le cache, sinon calculées puis gardées.
pub async fn load(dir: PathBuf, url: String) -> Option<(Pixels, Pixels)> {
    let (plain, hover) = (file(&dir, &url, false), file(&dir, &url, true));
    let cached = {
        let (plain, hover) = (plain.clone(), hover.clone());
        tokio::task::spawn_blocking(move || Some((stored(&plain)?, stored(&hover)?))).await.ok()?
    };
    if cached.is_some() {
        return cached;
    }
    let bytes = images::bytes(&dir, &url).await?;
    tokio::task::spawn_blocking(move || {
        let (Some(a), Some(b)) = (render(&bytes, false), render(&bytes, true)) else {
            images::forget(&dir, &url);
            return None;
        };
        let both = (a, b);
        save(&plain, &both.0);
        save(&hover, &both.1);
        Some(both)
    })
    .await
    .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(level: u8) -> Vec<u8> {
        let mut png = Vec::new();
        let image = image::RgbImage::from_pixel(64, 64, image::Rgb([level, level / 2, 255 - level]));
        image::DynamicImage::ImageRgb8(image).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        png
    }

    #[test]
    fn noir_et_blanc_trame_et_coins() {
        let bytes = gray(180);
        let (plain, hover) = (render(&bytes, false).unwrap(), render(&bytes, true).unwrap());
        let at = |p: &Pixels, x: u32, y: u32| p.rgba[((y * p.width + x) * 4) as usize..][..4].to_vec();
        // Aucune couleur, quelle que soit la pochette.
        assert!(plain.rgba.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2]));
        // Au centre d'un point : plus sombre qu'entre les points ; au survol, moins.
        let (dot, between) = (at(&plain, 105, 105)[0], at(&plain, 100, 100)[0]);
        assert!(dot < between, "{dot} {between}");
        assert!(at(&hover, 105, 105)[0] > dot);
        assert_eq!(at(&plain, 0, 0)[3], 0);
        assert!(render(b"pas une image", false).is_none());
    }
}
