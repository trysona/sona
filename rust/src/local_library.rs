//! Musique locale, le vrai lossless (`app/services/local_library.py`) : indexe un dossier de fichiers audio (FLAC, ALAC, WAV, AIFF,
//! WavPack… et MP3/AAC/Opus/OGG), les tags sont lus avec `lofty`, la pochette intégrée (ou `cover.jpg` à côté) est servie à part.
//! Avec la qualité « Lossless », un titre d'une autre source est remplacé par le fichier local (ISRC, sinon « artiste titre » normalisé).

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use lofty::{prelude::*, probe::Probe, tag::ItemKey};
use regex::Regex;
use sha1::{Digest, Sha1};
use sqlx::SqlitePool;
use unicode_normalization::UnicodeNormalization;

use crate::{
    audio_probe::{FORMATS, cover_of, media_type, quality_of, suffix_of_path},
    repo::{self, LocalRow},
};

const COVER_NAMES: [&str; 4] = ["cover", "folder", "front", "album"];
const COVER_SUFFIXES: [&str; 3] = [".jpg", ".jpeg", ".png"];

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\(\[][^\)\]]*[\)\]]").unwrap());
static FEAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(feat|ft|featuring)\b.*$").unwrap());
static NON_ALNUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
static LEADING_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d+)").unwrap());

pub fn track_id(rel_path: &str) -> String {
    hex::encode(Sha1::digest(rel_path.as_bytes()))[..16].to_owned()
}

/// « Artiste titre » sans accents, casse, ponctuation ni mentions entre parenthèses : la clé de rapprochement entre sources.
pub fn normalize(artist: &str, title: &str) -> String {
    let clean = |text: &str| {
        let ascii: String = text.nfkd().filter(char::is_ascii).collect::<String>().to_lowercase();
        let t = BRACKETS.replace_all(&ascii, " ");
        let t = FEAT.replace_all(&t, " ");
        NON_ALNUM.replace_all(&t, " ").split_whitespace().collect::<Vec<_>>().join(" ")
    };
    format!("{} {}", clean(artist), clean(title)).trim().to_owned()
}

/// « FLAC 24 bits / 96 kHz », « MP3 320 kbps »… tel que stocké dans le fichier.
pub fn quality_label(codec: &str, lossless: bool, bit_depth: Option<i64>, sample_rate: Option<i64>, bitrate: Option<i64>) -> String {
    let mut parts = vec![codec.to_owned()];
    if lossless {
        if let (Some(d), Some(r)) = (bit_depth.filter(|d| *d != 0), sample_rate.filter(|r| *r != 0)) {
            parts.push(format!("{d} bits / {} kHz", fmt_g(r as f64 / 1000.0)));
        }
    } else if let Some(b) = bitrate.filter(|b| *b != 0) {
        parts.push(format!("{} kbps", (b as f64 / 1000.0).round_ties_even()));
    }
    parts.join(" ")
}

/// `format(x, "g")` de Python : 6 chiffres significatifs, sans zéros inutiles.
fn fmt_g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let decimals = (5 - x.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{x:.decimals$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

pub fn row_quality_label(r: &LocalRow) -> String {
    quality_label(&r.codec, r.lossless != 0, r.bit_depth, r.sample_rate, r.bitrate)
}

fn number(text: Option<&str>) -> Option<i64> {
    LEADING_NUMBER.captures(text?).and_then(|c| c[1].parse().ok())
}

/// Première étiquette non vide parmi `keys`, nettoyée.
fn first(tag: Option<&lofty::tag::Tag>, keys: &[ItemKey]) -> Option<String> {
    let tag = tag?;
    keys.iter().find_map(|k| tag.get_string(k.clone()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
}

/// Fiche d'un fichier audio ; `None` s'il est illisible ou d'un format inconnu.
pub fn read_file(root: &Path, path: &Path) -> Option<LocalRow> {
    let suffix = suffix_of_path(path);
    if !FORMATS.iter().any(|(s, ..)| *s == suffix) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    let tagged = match Probe::open(path).and_then(|p| p.read()) {
        Ok(t) => t,
        Err(e) => {
            tracing::info!("Fichier audio illisible {} : {e}", path.display());
            return None;
        }
    };
    let quality = quality_of(&tagged, &suffix, path)?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let title = first(tag, &[ItemKey::TrackTitle]);
    let artist = first(tag, &[ItemKey::TrackArtist, ItemKey::AlbumArtist]);
    let album = first(tag, &[ItemKey::AlbumTitle]);
    let year = first(tag, &[ItemKey::RecordingDate, ItemKey::Year, ItemKey::OriginalReleaseDate]).map(|d| d.chars().take(4).collect::<String>()).filter(|y| !y.is_empty());
    let track = number(first(tag, &[ItemKey::TrackNumber]).as_deref());
    let disc = number(first(tag, &[ItemKey::DiscNumber]).as_deref());
    let isrc = first(tag, &[ItemKey::Isrc]);
    let rel = path.strip_prefix(root).ok()?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
    let name_of = |p: Option<&Path>| p.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty());
    let title = title.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let artist = artist.or_else(|| name_of(path.parent().and_then(Path::parent))).unwrap_or_else(|| "Artiste inconnu".into());
    let seconds = tagged.properties().duration().as_secs_f64();
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64());
    Some(LocalRow {
        id: track_id(&rel),
        path: rel,
        norm: normalize(&artist, &title),
        album: album.or_else(|| name_of(path.parent())),
        title,
        artist,
        year,
        duration_seconds: (seconds > 0.0).then_some(seconds as i64),
        track_number: track,
        disc_number: disc,
        codec: quality.codec.unwrap_or_default(),
        lossless: quality.lossless,
        bitrate: quality.bitrate,
        sample_rate: quality.sample_rate,
        bit_depth: quality.bit_depth,
        size: meta.len() as i64,
        mtime,
        isrc: isrc.map(|i| i.to_uppercase().replace('-', "")),
    })
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.filter_map(Result::ok) {
        let path = e.path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.is_file() && !e.file_name().to_string_lossy().starts_with('.') && FORMATS.iter().any(|(s, ..)| *s == suffix_of_path(&path)) {
            out.push(path);
        }
    }
}

fn rel_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

/// Indexe `root` : ne relit que les fichiers nouveaux ou modifiés, oublie ceux qui ont disparu. Renvoie un compte rendu.
pub async fn scan(db: &SqlitePool, root: &Path) -> Result<serde_json::Value, sqlx::Error> {
    let known = repo::local_known(db).await?;
    let root_owned = root.to_path_buf();
    let (files, todo, seen) = tokio::task::spawn_blocking({
        let known = known.clone();
        move || {
            let mut files = Vec::new();
            walk(&root_owned, &mut files);
            let seen: HashSet<String> = files.iter().map(|p| rel_of(&root_owned, p)).collect();
            let todo: Vec<PathBuf> = files
                .iter()
                .filter(|p| {
                    let Ok(meta) = std::fs::metadata(p) else { return false };
                    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64());
                    known.get(&rel_of(&root_owned, p)).is_none_or(|(size, m)| *size != meta.len() as i64 || *m != mtime)
                })
                .cloned()
                .collect();
            (files, todo, seen)
        }
    })
    .await
    .unwrap_or_default();
    let root_owned = root.to_path_buf();
    let todo_len = todo.len();
    let rows: Vec<LocalRow> = tokio::task::spawn_blocking(move || todo.iter().filter_map(|p| read_file(&root_owned, p)).collect()).await.unwrap_or_default();
    if !rows.is_empty() {
        repo::local_upsert(db, &rows).await?;
    }
    let gone: Vec<String> = known.keys().filter(|p| !seen.contains(*p)).cloned().collect();
    if !gone.is_empty() {
        repo::local_delete_paths(db, &gone).await?;
    }
    Ok(serde_json::json!({ "found": files.len(), "added_or_updated": rows.len(), "removed": gone.len(), "unreadable": todo_len - rows.len() }))
}

/// Chemin réel d'une fiche, jamais en dehors du dossier de musique.
pub fn resolve_path(root: &Path, row: &LocalRow) -> Option<PathBuf> {
    let path = root.join(&row.path).canonicalize().ok()?;
    path.starts_with(root.canonicalize().ok()?).then_some(path).filter(|p| p.is_file())
}

pub fn row_media_type(row: &LocalRow) -> &'static str {
    media_type(&suffix_of_path(Path::new(&row.path))).unwrap_or("application/octet-stream")
}

/// Pochette : image intégrée au fichier, sinon cover.jpg / folder.png du dossier.
pub fn cover(path: &Path) -> Option<(Vec<u8>, String)> {
    let suffix = suffix_of_path(path);
    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        if let Some(found) = cover_of(&tagged, &suffix) {
            return Some(found);
        }
    }
    let dir = path.parent()?;
    for name in COVER_NAMES {
        for ext in COVER_SUFFIXES {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return std::fs::read(&candidate).ok().map(|d| (d, if ext == ".png" { "image/png" } else { "image/jpeg" }.to_owned()));
            }
        }
    }
    None
}
