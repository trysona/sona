//! Titres gardés sur le PC : un fichier par titre et un index. Ils se jouent sans réseau.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::{self, Track};

#[derive(Serialize, Deserialize, Clone)]
struct Saved {
    track: Track,
    file: String,
}

/// Un seul écrivain de l'index à la fois.
static INDEX: Mutex<()> = Mutex::new(());

/// Le dossier du compte connecté (retenu pour les lancements sans réseau).
fn home(dir: &Path) -> PathBuf {
    match std::fs::read_to_string(dir.join("compte.txt")) {
        Ok(id) if valid(id.trim()) => dir.join("comptes").join(id.trim()),
        _ => dir.to_path_buf(),
    }
}

fn valid(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Le compte qui vient de se connecter : chacun ne voit que ses titres gardés.
pub fn set_account(dir: &Path, id: &str) {
    if !valid(id) {
        return;
    }
    let file = dir.join("compte.txt");
    let first = !file.exists();
    if std::fs::create_dir_all(dir).and_then(|()| std::fs::write(file, id)).is_err() {
        return;
    }
    // Les titres gardés avant ce rangement vont au premier compte connu.
    let (old, new) = (dir.join("hors-ligne"), folder(dir));
    if first && old.is_dir() && !new.exists() && std::fs::create_dir_all(home(dir)).is_ok() {
        let _ = std::fs::rename(old, new);
    }
}

fn folder(dir: &Path) -> PathBuf {
    home(dir).join("hors-ligne")
}

fn read(dir: &Path) -> Vec<Saved> {
    std::fs::read(folder(dir).join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(dir: &Path, all: &[Saved]) -> std::io::Result<()> {
    let file = folder(dir).join("index.json");
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(all)?)?;
    std::fs::rename(tmp, file)
}

/// Les titres gardés, les plus récents d'abord.
pub fn tracks(dir: &Path) -> Vec<Track> {
    read(dir).into_iter().rev().map(|s| s.track).collect()
}

/// Le fichier de ce titre, s'il est là.
pub fn file(dir: &Path, track: &Track) -> Option<PathBuf> {
    let saved = read(dir).into_iter().find(|s| s.track.key() == track.key())?;
    Some(folder(dir).join(saved.file)).filter(|p| p.is_file())
}

pub fn keep(dir: &Path, track: &Track, bytes: &[u8], extension: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder(dir))?;
    let digest: String = Sha256::digest(track.key().as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let name = format!("{digest}.{extension}");
    let target = folder(dir).join(&name);
    let tmp = target.with_extension("part");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, target)?;
    let _one = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read(dir);
    all.retain(|s| s.track.key() != track.key());
    all.push(Saved { track: track.clone(), file: name });
    write(dir, &all)
}

pub fn forget(dir: &Path, track: &Track) -> std::io::Result<()> {
    let _one = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read(dir);
    if let Some(i) = all.iter().position(|s| s.track.key() == track.key()) {
        let gone = all.remove(i);
        let _ = std::fs::remove_file(folder(dir).join(gone.file));
        write(dir, &all)?;
    }
    Ok(())
}

fn extension(content_type: &str) -> Option<&'static str> {
    match content_type.split(';').next()?.trim() {
        "audio/mpeg" => Some("mp3"),
        "audio/mp4" | "audio/aac" | "audio/x-m4a" => Some("m4a"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/webm" => Some("webm"),
        "audio/ogg" => Some("ogg"),
        _ => None,
    }
}

pub async fn download(dir: &Path, track: &Track, token: &str) -> Result<(), String> {
    // Le serveur peut devoir chercher puis préparer le titre : bien plus long qu'une page.
    let response = api::http()
        .get(api::stream_url(track, token))
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|_| "serveur injoignable".to_string())?;
    if !response.status().is_success() {
        return Err(format!("erreur {}", response.status().as_u16()));
    }
    let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let extension = extension(&kind).ok_or_else(|| format!("ce n'est pas de l'audio ({kind})"))?;
    let bytes = response.bytes().await.map_err(|_| "téléchargement interrompu".to_string())?;
    keep(dir, track, &bytes, extension).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_dossier_par_compte() {
        let dir = std::env::temp_dir().join(format!("sona-comptes-{}", std::process::id()));
        let track = Track { source: "d".into(), source_id: "1".into(), ..Default::default() };
        keep(&dir, &track, b"son", "mp3").unwrap();
        set_account(&dir, "moi");
        assert_eq!(tracks(&dir).len(), 1);
        set_account(&dir, "autre");
        assert!(tracks(&dir).is_empty());
        set_account(&dir, "../x");
        assert!(tracks(&dir).is_empty());
        set_account(&dir, "moi");
        assert!(file(&dir, &track).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn garder_puis_oublier() {
        let dir = std::env::temp_dir().join(format!("sona-hors-ligne-{}", std::process::id()));
        let track = Track { source: "d".into(), source_id: "../1".into(), ..Default::default() };
        keep(&dir, &track, b"son", "mp3").unwrap();
        keep(&dir, &track, b"son", "mp3").unwrap();
        assert_eq!(tracks(&dir).len(), 1);
        let path = file(&dir, &track).unwrap();
        assert_eq!(path.parent(), Some(folder(&dir).as_path()));
        forget(&dir, &track).unwrap();
        assert!(tracks(&dir).is_empty() && !path.exists());
        assert_eq!(extension("text/html"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
