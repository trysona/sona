//! « Mes fichiers » (`app/api/routers/uploads.py`, `app/services/uploads.py`) : envoyer ses propres audios. Chacun ne voit et n'écoute
//! que les siens (la lecture passe par `/stream/upload/{id}`, servie par Python).
//!
//! Rien de ce que dit l'envoi (nom, type annoncé) n'est cru : le format est reconnu aux premiers octets ; ffmpeg n'ouvre QUE ce
//! format, sans réseau, et ne reprend que la piste audio ; le résultat est entièrement décodé. Le nom sur le disque est tiré au hasard.

use std::{
    collections::HashMap,
    path::{Path as FsPath, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header::CONTENT_LENGTH},
    routing::{delete, get},
};
use futures_util::StreamExt;
use lofty::{file::TaggedFileExt, tag::Accessor};
use rand::Rng;
use regex::Regex;
use serde_json::{Value, json};
use tokio::{io::AsyncWriteExt, sync::Semaphore};

use super::{check_len, share::request_base};
use crate::{
    app::AppState,
    auth::{ApiError, Approved, Caller},
    discord_storage::{Chunk, DiscordStorage},
    limits,
    models::{Track, TrackInfo},
    playback::prune_cache,
    repo::{self, NewItem, Upload},
};

const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_FILES: i64 = 500;
const MIN_SECONDS: f64 = 1.0;
const MAX_SECONDS: f64 = 2.0 * 3600.0;
const TIMEOUT: Duration = Duration::from_secs(300);
const ADMIN_QUOTA_MB: i64 = 10 * 1024;
/// Le serveur est petit : un seul fichier vérifié à la fois.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"time=(\d+):(\d\d):(\d\d(?:\.\d+)?)").unwrap());

pub fn routes() -> Router<AppState> {
    Router::new().route("/uploads", get(list).post(add)).route("/uploads/{upload_id}", delete(remove))
}

/// Format reconnu aux premiers octets : (lecteur ffmpeg, extension gardée, codage, écrivain, type servi).
fn sniff(head: &[u8]) -> Option<(&'static str, &'static str, &'static [&'static str], &'static str, &'static str)> {
    let mp3 = ("mp3", ".mp3", &["-c:a", "copy"][..], "mp3", "audio/mpeg");
    if head.starts_with(b"ID3") || (head.len() > 1 && head[0] == 0xFF && matches!(head[1] & 0xE6, 0xE2 | 0xE4 | 0xE6)) {
        Some(mp3)
    } else if head.get(4..8) == Some(b"ftyp") {
        Some(("mov", ".m4a", &["-c:a", "copy"], "mp4", "audio/mp4"))
    } else if head.starts_with(b"fLaC") {
        Some(("flac", ".flac", &["-c:a", "copy"], "flac", "audio/flac"))
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE") {
        Some(("wav", ".flac", &["-c:a", "flac"], "flac", "audio/flac"))
    } else if head.starts_with(b"OggS") {
        Some(("ogg", ".m4a", &["-c:a", "aac", "-b:a", "256k"], "mp4", "audio/mp4"))
    } else {
        None
    }
}

/// Texte d'un tag ou d'un nom de fichier : sans caractères de contrôle ni invisibles, borné.
fn clean_text(value: &str) -> String {
    let visible: String = value.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')).collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

/// (titre, artiste, album) : les tags du fichier, sinon « Artiste - Titre » d'après son nom.
fn describe(source: &FsPath, filename: &str) -> (String, String, Option<String>) {
    // Tags illisibles ou piégés : le nom du fichier suffit.
    let tagged = lofty::probe::Probe::open(source).ok().and_then(|p| p.guess_file_type().ok()).and_then(|p| p.read().ok());
    let tag = tagged.as_ref().and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    let value = |v: Option<std::borrow::Cow<'_, str>>| v.map(|v| clean_text(&v)).filter(|v| !v.is_empty());
    let name = filename.replace('\\', "/");
    let stem = clean_text(FsPath::new(&name).file_stem().and_then(|s| s.to_str()).unwrap_or(""));
    let (artist_by_name, title_by_name) = match stem.split_once(" - ") {
        Some((a, t)) => (Some(a.to_owned()), t.to_owned()),
        None => (None, stem.clone()),
    };
    let title = value(tag.and_then(|t| t.title())).or(Some(title_by_name).filter(|t| !t.is_empty())).unwrap_or_else(|| "Sans titre".into());
    let artist = value(tag.and_then(|t| t.artist())).or(artist_by_name.filter(|a| !a.is_empty())).unwrap_or_else(|| "Artiste inconnu".into());
    (title, artist, value(tag.and_then(|t| t.album())))
}

async fn ffmpeg(program: &str, args: &[&str]) -> Result<(bool, String), &'static str> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(["-nostdin", "-hide_banner", "-protocol_whitelist", "file"]).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(TIMEOUT, cmd.output()).await.map_err(|_| "Fichier trop long à vérifier.")?.map_err(|_| "Ce fichier n'est pas un audio lisible.")?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

struct Cleaned {
    path: PathBuf,
    mime: &'static str,
    duration: i64,
    size: i64,
}

/// Vérifie `source` et écrit sa version propre dans `folder` ; `Err` : le refus à montrer.
async fn clean(source: &FsPath, folder: &FsPath, program: &str) -> Result<Cleaned, &'static str> {
    let unreadable = "Ce fichier n'est pas un audio lisible.";
    let mut head = [0u8; 16];
    let read = tokio::io::AsyncReadExt::read(&mut tokio::fs::File::open(source).await.map_err(|_| unreadable)?, &mut head).await.map_err(|_| unreadable)?;
    let Some((demuxer, suffix, codec, muxer, mime)) = sniff(&head[..read]) else { return Err("Format non accepté : envoie un MP3, M4A, FLAC, WAV ou OGG.") };
    tokio::fs::create_dir_all(folder).await.map_err(|_| unreadable)?;
    let out = folder.join(format!("{}{suffix}", random_hex::<16>()));
    let _slot = ONE_AT_A_TIME.acquire().await;
    let checked = async {
        let (source, target, max) = (source.to_string_lossy().into_owned(), out.to_string_lossy().into_owned(), format!("{}", MAX_SECONDS as i64 + 1));
        let mut args = vec!["-f", demuxer, "-i", &source, "-t", &max, "-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"];
        args.extend_from_slice(codec);
        args.extend_from_slice(&["-f", muxer, &target]);
        if !ffmpeg(program, &args).await?.0 || !out.is_file() {
            return Err(unreadable);
        }
        // Décodage complet : la durée annoncée par le fichier peut mentir, le son décodé non.
        let (ok, log) = ffmpeg(program, &["-i", &target, "-map", "0:a:0", "-f", "null", "-"]).await?;
        let seconds = TIME.captures_iter(&log).last().map_or(0.0, |t| t[1].parse::<f64>().unwrap_or(0.0) * 3600.0 + t[2].parse::<f64>().unwrap_or(0.0) * 60.0 + t[3].parse::<f64>().unwrap_or(0.0));
        if !ok || seconds < MIN_SECONDS {
            return Err(unreadable);
        }
        if seconds > MAX_SECONDS {
            return Err("Fichier de plus de 2 heures.");
        }
        let size = std::fs::metadata(&out).map_err(|_| unreadable)?.len();
        Ok((seconds.round_ties_even() as i64, size as i64))
    }
    .await;
    match checked {
        Ok((duration, size)) => Ok(Cleaned { path: out, mime, duration, size }),
        Err(e) => {
            let _ = std::fs::remove_file(&out);
            Err(e)
        }
    }
}

fn random_hex<const N: usize>() -> String {
    let mut bytes = [0u8; N];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Les fichiers vivent sur Drivecord (même salon que le coffre) ; sans webhook, ils restent sur le disque.
fn drivecord(s: &AppState) -> Option<DiscordStorage> {
    Some(DiscordStorage::new(s.settings.vault_webhook.as_deref()).with_key(s.settings.storage_key)).filter(DiscordStorage::enabled)
}

/// Efface le fichier partout : copie de travail et messages Drivecord.
pub(super) async fn erase(s: &AppState, row: &Upload) {
    let _ = std::fs::remove_file(s.settings.uploads_dir.join(&row.path));
    let _ = std::fs::remove_file(s.settings.uploads_dir.join("cache").join(&row.path));
    if let (Some(storage), Some(chunks)) = (drivecord(s), row.chunks.as_deref().and_then(|c| serde_json::from_str::<Vec<Chunk>>(c).ok())) {
        storage.delete(&chunks).await;
    }
}

/// Efface l'image choisie pour une playlist : copie de travail et messages Drivecord.
/// Fiche écrite par Python : `{"token": …, "chunks": "<liste JSON des morceaux>"}`.
pub(super) async fn erase_cover(s: &AppState, record: Option<&str>) {
    let Some(saved) = record.and_then(|r| serde_json::from_str::<serde_json::Value>(r).ok()) else { return };
    if let Some(token) = saved["token"].as_str() {
        let _ = std::fs::remove_file(s.settings.uploads_dir.join("cache").join(format!("pochette-{token}.jpg")));
    }
    if let (Some(storage), Some(chunks)) = (drivecord(s), saved["chunks"].as_str().and_then(|c| serde_json::from_str::<Vec<Chunk>>(c).ok())) {
        storage.delete(&chunks).await;
    }
}

fn quota(s: &AppState, c: &Caller) -> i64 {
    let mb = s.settings.upload_quota_mb;
    (if c.is_admin { mb.max(ADMIN_QUOTA_MB) } else { mb }) * 1024 * 1024
}

fn to_info(headers: &HeaderMap, row: &Upload) -> TrackInfo {
    let mut track: TrackInfo = serde_json::from_value(json!({"source": "upload", "source_id": row.id, "title": row.title, "artist": row.artist})).expect("champs requis présents");
    track.album = row.album.clone();
    track.duration_seconds = Some(row.duration_seconds);
    track.cover_url = Some(format!("{}/web/icons/icon-512.png", request_base(headers).trim_end_matches('/')));
    track
}

async fn list(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let rows = repo::upload_list(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    let used: i64 = rows.iter().map(|r| r.size).sum();
    let tracks: Vec<Track> = rows.iter().map(|r| to_info(&headers, r).into()).collect();
    Ok(Json(json!({ "tracks": tracks, "used_bytes": used, "quota_bytes": quota(&s, &c), "max_file_bytes": MAX_FILE_BYTES })))
}

/// Le corps de la requête est le fichier lui-même, écrit au fil de l'eau et coupé au-delà de la taille permise.
async fn add(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Query(q): Query<HashMap<String, String>>, body: Body) -> Result<(StatusCode, Json<Track>), ApiError> {
    limits::heavy(&c, "upload", 100)?;
    let filename = q.get("filename").map_or("", String::as_str);
    check_len("filename", filename, 0, 300)?;
    let too_big = || ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Fichier trop lourd (100 Mo maximum).");
    let full = || ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Ton espace est plein : supprime des fichiers.");
    if headers.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).is_some_and(|n| n > MAX_FILE_BYTES) {
        return Err(too_big());
    }
    let (count, used) = repo::upload_usage(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    if count >= MAX_FILES || used >= quota(&s, &c) {
        return Err(full());
    }

    let work = tempfile::Builder::new().prefix("sona-envoi-").tempdir().map_err(ApiError::internal)?;
    let received = work.path().join("envoi");
    let mut file = tokio::fs::File::create(&received).await.map_err(ApiError::internal)?;
    let (mut size, mut chunks) = (0u64, body.into_data_stream());
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(ApiError::internal)?;
        size += chunk.len() as u64;
        if size > MAX_FILE_BYTES {
            return Err(too_big());
        }
        file.write_all(&chunk).await.map_err(ApiError::internal)?;
    }
    file.flush().await.map_err(ApiError::internal)?;
    drop(file);
    let (title, artist, album) = describe(&received, filename);
    let cleaned = clean(&received, &s.settings.uploads_dir, &s.settings.ffmpeg_path).await.map_err(|m| ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, m))?;

    // On ne promet pas un fichier qu'on n'a pas gardé : si Drivecord ne le prend pas, l'envoi échoue.
    let id = random_hex::<12>();
    let suffix = cleaned.path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let name = format!("{id}.{suffix}");
    let stored = match drivecord(&s) {
        None => None,
        Some(storage) => match storage.store_file(&cleaned.path, &name).await {
            Ok(chunks) => Some(serde_json::to_string(&chunks).map_err(ApiError::internal)?),
            Err(e) => {
                tracing::warn!("Envoi de fichier non rangé : {e}");
                let _ = std::fs::remove_file(&cleaned.path);
                return Err(ApiError::new(StatusCode::BAD_GATEWAY, "Drivecord n'a pas pris le fichier : réessaie."));
            }
        },
    };
    let folder = if stored.is_some() { s.settings.uploads_dir.join("cache") } else { s.settings.uploads_dir.clone() };
    tokio::fs::create_dir_all(&folder).await.map_err(ApiError::internal)?;
    tokio::fs::rename(&cleaned.path, folder.join(&name)).await.map_err(ApiError::internal)?;

    let row = Upload { id, title, artist, album, duration_seconds: cleaned.duration, mime: cleaned.mime.to_owned(), size: cleaned.size, path: name.clone(), chunks: stored };
    // Quota revérifié au moment d'enregistrer : plusieurs envois peuvent arriver en même temps.
    if !repo::upload_add(&s.db, c.user_id, &row, MAX_FILES, quota(&s, &c)).await.map_err(ApiError::internal)? {
        erase(&s, &row).await;
        return Err(full());
    }
    // Les copies de travail ne débordent pas : même plafond que le cache des titres.
    let cache = s.settings.uploads_dir.join("cache");
    prune_cache(&cache, s.settings.stream_cache_max_mb * 1024 * 1024, Some(&cache.join(&name)));
    let info = to_info(&headers, &row);
    repo::library_add(&s.db, c.user_id, "track", &NewItem::Track(info.clone())).await.map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(info.into())))
}

async fn remove(State(s): State<AppState>, Approved(c): Approved, Path(upload_id): Path<String>) -> Result<StatusCode, ApiError> {
    let Some(row) = repo::upload_delete(&s.db, c.user_id, &upload_id).await.map_err(ApiError::internal)? else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Fichier introuvable."));
    };
    erase(&s, &row).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_et_noms() {
        assert_eq!(sniff(b"ID3\x04\x00").unwrap().1, ".mp3");
        assert_eq!(sniff(b"\x00\x00\x00 ftypM4A ").unwrap().4, "audio/mp4");
        assert_eq!(sniff(b"RIFF\x00\x00\x00\x00WAVEfmt ").unwrap().1, ".flac");
        assert!(sniff(b"MZ\x90\x00").is_none() && sniff(b"").is_none() && sniff(b"<?xml").is_none());
        assert_eq!(clean_text("  Ti\u{200b}tre\n\t propre "), "Titre propre");
        let none = FsPath::new("absent");
        assert_eq!(describe(none, "C:\\x\\PNL - Layla.mp3"), ("Layla".into(), "PNL".into(), None));
        assert_eq!(describe(none, ""), ("Sans titre".into(), "Artiste inconnu".into(), None));
    }
}
