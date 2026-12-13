//! Fond d'écran « pochette » : pendant la lecture, le fond d'écran de Windows
//! devient la pochette en cours, floue et assombrie ; celui d'avant revient
//! quand on coupe l'option ou qu'on quitte.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::settings::Settings;
use crate::win;

pub struct Wallpaper {
    dir: PathBuf,
    settings: Arc<Settings>,
    enabled: AtomicBool,
    /// Change à chaque nouvelle demande : une pochette en retard est abandonnée.
    wanted: AtomicU64,
    cover: Mutex<(String, bool)>,
}

/// Flou par aller-retour de taille (32 px puis la taille de l'écran) et assombrissement.
fn blurred(bytes: &[u8], width: u32, height: u32) -> Option<image::RgbImage> {
    use image::imageops::{resize, FilterType};
    let cover = image::load_from_memory(bytes).ok()?.to_rgb8();
    let tiny = resize(&cover, 32, 32, FilterType::Lanczos3);
    let mid = resize(&tiny, 240, (240 * height / width.max(1)).max(1), FilterType::CatmullRom);
    let mut big = resize(&mid, width, height, FilterType::Triangle);
    for v in big.iter_mut() {
        *v = (*v as f32 * 0.55) as u8;
    }
    Some(big)
}

/// La même pochette en 1000 × 1000 (adresses Deezer `…/250x250-….jpg`).
fn larger(url: &str) -> String {
    let Some((base, name)) = url.rsplit_once('/') else { return url.into() };
    let Some((size, rest)) = name.split_once(['-', '.']) else { return url.into() };
    let square = size.split_once('x').is_some_and(|(a, b)| a == b && a.parse::<u32>().is_ok());
    if square && name.ends_with(".jpg") {
        format!("{base}/1000x1000{}{rest}", &name[size.len()..size.len() + 1])
    } else {
        url.into()
    }
}

impl Wallpaper {
    pub fn new(dir: PathBuf, settings: Arc<Settings>) -> Arc<Wallpaper> {
        Arc::new(Wallpaper { dir, settings, enabled: AtomicBool::new(false), wanted: AtomicU64::new(0), cover: Mutex::default() })
    }

    pub fn set_enabled(&self, on: bool) {
        if self.enabled.swap(on, Ordering::SeqCst) == on {
            return;
        }
        self.wanted.fetch_add(1, Ordering::SeqCst);
        if on {
            let now = win::current_wallpaper();
            // Pas une image de Sona : c'est le fond à remettre. Sinon (arrêt brutal), on garde celui noté avant.
            if !now.rsplit(['\\', '/']).next().unwrap_or_default().starts_with("fond-sona-") {
                self.settings.set("wallpaperOriginal", now);
            }
        } else {
            self.restore();
        }
    }

    /// Remet le fond d'écran d'avant (aussi à la fermeture de Sona).
    pub fn restore(&self) {
        self.wanted.fetch_add(1, Ordering::SeqCst);
        self.cover.lock().unwrap_or_else(|e| e.into_inner()).0.clear();
        let original = self.settings.get("wallpaperOriginal");
        if let Some(original) = original.as_str() {
            if !original.is_empty() {
                win::set_wallpaper(original);
            }
            self.settings.set("wallpaperOriginal", Value::Null);
        }
    }

    /// Nouvel état de lecture : la pochette passe en fond d'écran après 3 s.
    pub fn update(self: &Arc<Self>, state: &Value, screen_size: impl FnOnce() -> Option<(u32, u32)>) {
        let url = state["track"]["cover_url"].as_str().unwrap_or_default();
        if !self.enabled.load(Ordering::SeqCst) || !url.starts_with("https://") || state["paused"].as_bool() == Some(true) {
            return;
        }
        if self.cover.lock().unwrap_or_else(|e| e.into_inner()).0 == url {
            return;
        }
        let Some(screen) = screen_size() else { return };
        {
            let mut cover = self.cover.lock().unwrap_or_else(|e| e.into_inner());
            if cover.0 == url {
                return;
            }
            cover.0 = url.into();
        }
        let ticket = self.wanted.fetch_add(1, Ordering::SeqCst) + 1;
        let (this, url) = (self.clone(), url.to_string());
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            if this.wanted.load(Ordering::SeqCst) != ticket {
                return;
            }
            let large = larger(&url);
            let bytes = match fetch(&large).await {
                Some(bytes) => bytes,
                None if large != url => match fetch(&url).await {
                    Some(bytes) => bytes,
                    None => return,
                },
                None => return,
            };
            if this.wanted.load(Ordering::SeqCst) != ticket {
                return;
            }
            let Ok(Some(image)) = tokio::task::spawn_blocking(move || blurred(&bytes, screen.0, screen.1)).await else { return };
            if this.wanted.load(Ordering::SeqCst) != ticket || !this.enabled.load(Ordering::SeqCst) {
                return;
            }
            // Deux noms en alternance : Windows recharge bien l'image.
            let flip = {
                let mut cover = this.cover.lock().unwrap_or_else(|e| e.into_inner());
                cover.1 = !cover.1;
                cover.1
            };
            let file = this.dir.join(if flip { "fond-sona-a.jpg" } else { "fond-sona-b.jpg" });
            let _ = std::fs::create_dir_all(&this.dir);
            let Ok(mut out) = std::fs::File::create(&file) else { return };
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
            if image.write_with_encoder(encoder).is_ok() {
                drop(out);
                win::set_wallpaper(&file.to_string_lossy());
            }
        });
    }
}

async fn fetch(url: &str) -> Option<Vec<u8>> {
    let response = reqwest::get(url).await.ok()?.error_for_status().ok()?;
    response.bytes().await.ok().map(|b| b.to_vec())
}

#[cfg(test)]
mod tests {
    use super::larger;

    #[test]
    fn pochette_en_grand() {
        assert_eq!(larger("https://d/x/250x250-000000-80-0-0.jpg"), "https://d/x/1000x1000-000000-80-0-0.jpg");
        assert_eq!(larger("https://d/x/250x250.jpg"), "https://d/x/1000x1000.jpg");
        assert_eq!(larger("https://d/x/pochette.png"), "https://d/x/pochette.png");
    }
}
