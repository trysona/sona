//! Pochettes : téléchargées une fois, gardées sur le disque, décodées hors du fil de l'interface,
//! coins arrondis cuits dans l'image (Slint n'arrondit pas ses enfants).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::api::http;

pub const SIZE: u32 = 300;

fn file_for(dir: &Path, url: &str) -> PathBuf {
    let name: String = Sha256::digest(url.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    dir.join("pochettes").join(format!("{name}.img"))
}

/// Pixels RGBA `SIZE` × `SIZE`, coins arrondis.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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
    let _ = tokio::fs::write(&file, &bytes).await;
    Some(bytes)
}

pub async fn load(dir: PathBuf, url: String) -> Option<Pixels> {
    load_rounded(dir, url, CORNER).await
}

/// `corner` : rayon des coins, en part du côté (0,5 : un disque).
pub async fn load_rounded(dir: PathBuf, url: String, corner: f32) -> Option<Pixels> {
    let bytes = bytes(&dir, &url).await?;
    tokio::task::spawn_blocking(move || decode_rounded(&bytes, corner)).await.ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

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
