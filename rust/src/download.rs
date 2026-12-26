//! Téléchargement d'un morceau, nommé et tagué d'après les métadonnées de la source d'origine
//! (`app/services/downloader.py::download_and_tag`) : dossier de travail propre, pochette intégrée
//! (JPEG ou PNG), vignette carrée pour Telegram.

// Pas encore branché à une route : le groupe lecture bascule d'un bloc (étape 3b suite).
#![allow(dead_code)]

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use lofty::{
    config::WriteOptions,
    file::TaggedFileExt,
    picture::{MimeType, Picture, PictureType},
    prelude::*,
    probe::Probe,
    tag::{ItemKey, Tag, TagType},
};

use crate::{
    models::TrackInfo,
    ytdlp::{DownloadError, Ytdlp},
};

const TEMP_PREFIX: &str = "sona-dl-";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_SIGNATURE: &[u8] = b"\xff\xd8\xff";
const AUDIO_THUMBNAIL_SIZE: u32 = 320;
const AUDIO_THUMBNAIL_MAX_BYTES: u64 = 200_000;
pub const AUDIO_THUMBNAIL_NAME: &str = "vignette.jpg";

/// Nom de fichier sûr : sans caractères interdits, espaces réduits, ni point ni espace aux bords, 120 caractères.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !"\\/*?:\"<>|".contains(*c)).collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed: String = joined.trim_matches(|c| c == '.' || c == ' ').chars().take(120).collect();
    if trimmed.is_empty() { "sona_track".into() } else { trimmed }
}

/// Seuls le JPEG et le PNG sont intégrables aux tags MP4 et ID3.
pub fn is_embeddable(image: &[u8]) -> bool {
    image.starts_with(PNG_SIGNATURE) || image.starts_with(JPEG_SIGNATURE)
}

async fn fetch_cover(http: &reqwest::Client, url: Option<&str>) -> Option<Vec<u8>> {
    let resp = http.get(url?).timeout(Duration::from_secs(10)).send().await.ok()?.error_for_status().ok()?;
    // Tout format d'image : ffmpeg en tire la vignette ; seuls JPEG et PNG sont intégrés au fichier.
    let is_image = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("image/"));
    if !is_image {
        return None;
    }
    resp.bytes().await.ok().map(|b| b.to_vec())
}

/// Vignette carrée de la bulle d'un message audio (Telegram n'utilise pas la pochette intégrée) : recadrée
/// au centre, les miniatures YouTube étant en 16:9. JPEG de moins de 200 ko, sinon rien.
pub async fn make_audio_thumbnail(ffmpeg: &str, image: &[u8], dest: &Path) -> Option<PathBuf> {
    let source = dest.with_file_name(format!("{}-source", dest.file_stem()?.to_string_lossy()));
    tokio::fs::write(&source, image).await.ok()?;
    let size = AUDIO_THUMBNAIL_SIZE;
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new(ffmpeg)
            .args(["-nostdin", "-v", "error", "-y", "-i"])
            .arg(&source)
            .args(["-vf", &format!("scale={size}:{size}:force_original_aspect_ratio=increase:flags=lanczos,crop={size}:{size}"), "-frames:v", "1", "-q:v", "2"])
            .arg(dest)
            .stdin(std::process::Stdio::null())
            .output(),
    )
    .await;
    let _ = tokio::fs::remove_file(&source).await;
    let ok = matches!(&result, Ok(Ok(o)) if o.status.success());
    if !ok {
        tracing::warn!("Vignette audio impossible");
        let _ = tokio::fs::remove_file(dest).await;
        return None;
    }
    let big = tokio::fs::metadata(dest).await.map_or(true, |m| m.len() > AUDIO_THUMBNAIL_MAX_BYTES);
    if big {
        let _ = tokio::fs::remove_file(dest).await;
        return None;
    }
    Some(dest.to_owned())
}

/// Titre, artiste, album, année et pochette. Un tag raté ne doit pas priver l'utilisateur de son morceau :
/// le fichier est lisible, il lui manque seulement les métadonnées.
fn tag_file(path: &Path, track: &TrackInfo, cover: Option<&[u8]>) {
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let mut file = Probe::open(path)?.guess_file_type()?.read()?;
        let tag = match file.primary_tag_mut() {
            Some(t) => t,
            None => {
                let kind = match path.extension().and_then(|e| e.to_str()) {
                    Some("mp3") => TagType::Id3v2,
                    _ => TagType::Mp4Ilst,
                };
                file.insert_tag(Tag::new(kind));
                file.primary_tag_mut().ok_or("aucun tag possible pour ce format")?
            }
        };
        tag.set_title(track.title.clone());
        tag.set_artist(track.artist.clone());
        if let Some(album) = &track.album {
            tag.set_album(album.clone());
        }
        if let Some(year) = track.year.as_deref().filter(|y| !y.is_empty()) {
            tag.insert_text(ItemKey::RecordingDate, year.to_owned());
        }
        if let Some(bytes) = cover {
            let mime = if bytes.starts_with(PNG_SIGNATURE) { MimeType::Png } else { MimeType::Jpeg };
            tag.push_picture(Picture::unchecked(bytes.to_vec()).pic_type(PictureType::CoverFront).mime_type(mime).build());
        }
        tag.save_to_path(path, WriteOptions::default())?;
        Ok(())
    })();
    if let Err(e) = result {
        tracing::warn!("Métadonnées non appliquées sur {}: {e}", path.file_name().and_then(|n| n.to_str()).unwrap_or(""));
    }
}

/// Supprime le fichier et son dossier de travail temporaire.
pub fn cleanup_download(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(parent) = path.parent().filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(TEMP_PREFIX))) {
        let _ = std::fs::remove_dir_all(parent);
    }
}

/// Télécharge l'audio de `source` (identifiant YouTube ou adresse complète) et applique les métadonnées
/// de `track`. Le fichier atterrit dans un dossier temporaire dédié : deux demandes simultanées du même
/// morceau ne se marchent pas dessus, et `cleanup_download` efface tout, flux intermédiaires compris.
#[allow(clippy::too_many_arguments)]
pub async fn download_and_tag(
    ytdlp: &Ytdlp,
    http: &reqwest::Client,
    downloads_dir: &Path,
    ffmpeg: &str,
    cookies: Option<&Path>,
    source: &str,
    track: &TrackInfo,
    quality: &str,
    format_pref: &str,
) -> Result<PathBuf, DownloadError> {
    let stem = sanitize_filename(&format!("{} - {}", track.artist, track.title));
    let work_dir = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .tempdir_in(downloads_dir)
        .map_err(|e| DownloadError { message: "Téléchargement audio impossible.".into(), bot_wall: false, cause: Some(e.to_string()) })?
        .keep();
    let path = match ytdlp.download(source, &work_dir, &stem, quality, format_pref, cookies).await {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work_dir);
            return Err(e);
        }
    };
    let cover = fetch_cover(http, track.cover_url.as_deref()).await;
    if let Some(bytes) = &cover {
        make_audio_thumbnail(ffmpeg, bytes, &path.with_file_name(AUDIO_THUMBNAIL_NAME)).await;
    }
    let embedded = cover.filter(|b| is_embeddable(b));
    let (p, t) = (path.clone(), track.clone());
    let _ = tokio::task::spawn_blocking(move || {
        tag_file(&p, &t, embedded.as_deref());
        if let Err(e) = crate::faststart::optimize(&p) {
            tracing::info!("Index laissé à la fin de {} : {e}", p.display());
        }
    })
    .await;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_de_fichier_comme_python() {
        // Valeurs lues dans `_sanitize_filename` de Python.
        assert_eq!(sanitize_filename("AC/DC - Back In Black?"), "ACDC - Back In Black");
        assert_eq!(sanitize_filename("  ..Titre   avec   espaces..  "), "Titre avec espaces");
        assert_eq!(sanitize_filename("???"), "sona_track");
        assert_eq!(sanitize_filename(&"é".repeat(200)).chars().count(), 120);
        assert!(is_embeddable(b"\xff\xd8\xff\xe0") && is_embeddable(b"\x89PNG\r\n\x1a\nx") && !is_embeddable(b"RIFFxxxxWEBP"));
    }
}

/// Téléchargement réel (`SONA_LIVE_OUT=<dossier> cargo test live_telechargement -- --ignored --nocapture`) :
/// la vidéo de test « Me at the zoo », les cookies de `data/cookies.txt` (jamais affichés).
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "réseau"]
    async fn live_telechargement() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned();
        let out = PathBuf::from(std::env::var("SONA_LIVE_OUT").expect("SONA_LIVE_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        let ffmpeg = crate::ytdlp::resolve_ffmpeg();
        let ytdlp = Ytdlp::locate(&root, &ffmpeg).expect("yt-dlp introuvable");
        let cookies = root.join("data/cookies.txt");
        let cookies = cookies.is_file().then_some(cookies);
        let track: TrackInfo = serde_json::from_value(serde_json::json!({
            "source": "youtube", "source_id": "aqz-KE-bpKQ", "title": "Big Buck Bunny", "artist": "Blender Foundation", "album": "Shorts", "year": "2008",
            "duration_seconds": 635, "cover_url": "https://cdn-images.dzcdn.net/images/cover/5718f7c81c27e0b2417e2a4c45224f8a/250x250-000000-80-0-0.jpg",
            "artist_source_id": null, "album_source_id": null, "preview_url": null, "isrc": null, "bpm": null, "disc_number": null, "track_number": null,
        }))
        .unwrap();
        let http = reqwest::Client::new();
        let path = download_and_tag(&ytdlp, &http, &out, &ffmpeg, cookies.as_deref(), "aqz-KE-bpKQ", &track, "best", "auto").await.expect("téléchargement");
        println!("FICHIER {}", path.display());
        println!("VIGNETTE {}", path.with_file_name(AUDIO_THUMBNAIL_NAME).is_file());
    }
}
