//! Santé de la lecture, côté admin (`app/api/routers/health.py`, Réglages → Santé de la lecture) : l'état, la version de yt-dlp et sa
//! dernière mise à jour, la session YouTube, et de quoi réparer sans SSH — renvoyer des cookies, lancer la mise à jour de yt-dlp, faire un
//! essai de lecture, choisir à la main la source d'un titre. Ces actions agissent sur l'état de lecture de Rust (échecs, flux, sources écartées).

use std::{path::PathBuf, sync::LazyLock};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiJson, check_len};
use crate::{
    app::AppState,
    auth::{ApiError, Owner},
    repo, stream_health, youtube_session,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/streaming", get(streaming_status))
        .route("/admin/youtube-cookies", post(upload_cookies))
        .route("/admin/streaming/selftest", post(selftest))
        .route("/admin/ytdlp/update", post(update_ytdlp))
        .route("/admin/diagnose/{source}/{source_id}/use-source", post(use_source))
}

const MAX_COOKIES_BYTES: usize = 512 * 1024;
/// « Me at the zoo » : la toute première vidéo de YouTube, jamais retirée.
const TEST_URL: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";

fn cookies_path(s: &AppState) -> PathBuf {
    if let Some(p) = s.playback.cookies() {
        return p;
    }
    let configured = std::env::var("YOUTUBE_COOKIES_FILE").unwrap_or_default();
    let path = if configured.trim().is_empty() { s.settings.root.join("data").join("cookies.txt") } else { PathBuf::from(configured.trim()) };
    if path.is_absolute() { path } else { s.settings.root.join(path) }
}

/// Nombre de cookies YouTube/Google d'un fichier « cookies.txt » (format Netscape) ; erreur si le fichier n'en est pas un.
fn validate_cookies(content: &str) -> Result<usize, &'static str> {
    let mut count = 0;
    for raw in content.lines() {
        let line = raw.trim();
        let line = if let Some(rest) = line.strip_prefix("#HttpOnly_") {
            rest
        } else if line.is_empty() || line.starts_with('#') {
            continue;
        } else {
            line
        };
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 7 {
            return Err("Ce n'est pas un fichier cookies.txt (format Netscape).");
        }
        if fields[0].contains("youtube.com") || fields[0].contains("google.com") {
            count += 1;
        }
    }
    if count == 0 {
        return Err("Aucun cookie YouTube dans ce fichier : exporte-le depuis un onglet youtube.com.");
    }
    Ok(count)
}

fn ytdlp_error(msg: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, msg)
}

async fn ytdlp_version(s: &AppState) -> Option<String> {
    s.playback.ytdlp.as_ref()?.version().await
}

async fn streaming_status(State(s): State<AppState>, _: Owner) -> Json<Value> {
    let path = cookies_path(&s);
    let meta = tokio::fs::metadata(&path).await.ok().filter(|m| m.is_file());
    let state_file = s.settings.root.join("data").join("ytdlp_update.json");
    let last_update: Value = tokio::fs::read_to_string(&state_file).await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    Json(json!({
        "health": s.playback.health.status(),
        "ytdlp": { "version": ytdlp_version(&s).await, "last_update": last_update },
        "cookies": {
            "present": meta.is_some(),
            "updated_at": meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()),
            "logged_in": youtube_session::last_known(),
        },
    }))
}

#[derive(Deserialize)]
struct CookiesIn {
    content: String,
}

/// Nouveaux cookies YouTube, envoyés depuis l'app ou le site : écrits sur le serveur (lisibles par Sona seul), puis vérifiés auprès de YouTube.
async fn upload_cookies(State(s): State<AppState>, _: Owner, ApiJson(body): ApiJson<CookiesIn>) -> Result<Json<Value>, ApiError> {
    check_len("content", &body.content, 10, MAX_COOKIES_BYTES)?;
    let count = validate_cookies(&body.content).map_err(ytdlp_error)?;
    let path = cookies_path(&s);
    let parent = path.parent().map(PathBuf::from).unwrap_or_default();
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(&parent)?;
        let tmp = tempfile::Builder::new().prefix(".cookies-").suffix(".txt").tempfile_in(&parent)?;
        let text = if body.content.ends_with('\n') { body.content.clone() } else { format!("{}\n", body.content) };
        std::fs::write(tmp.path(), text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o600))?;
        }
        tmp.persist(&path).map(|_| ()).map_err(|e| e.error)
    };
    write().map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, &format!("Écriture impossible : {e}")))?;
    // Sona démarré sans cookies : les prochaines lectures s'en servent ; les échecs récents ne comptent plus.
    s.playback.set_cookies(Some(path.clone()));
    s.playback.forget_failures();
    tracing::info!("Cookies YouTube remplacés depuis l'app ({count} cookies)");
    let logged_in = youtube_session::check_session(&s, &path, "cookies envoyés depuis l'app").await;
    let message = match logged_in {
        Some(true) => "Cookies installés : la session YouTube est connectée.",
        Some(false) => "Cookies installés, mais YouTube les voit déconnectés : réexporte-les (fenêtre privée, puis ferme-la).",
        None => "Cookies installés. Vérification auprès de YouTube impossible pour l'instant.",
    };
    Ok(Json(json!({ "cookies": count, "logged_in": logged_in, "message": message })))
}

/// Essai de lecture d'une vidéo YouTube de référence.
async fn selftest(State(s): State<AppState>, _: Owner) -> Json<Value> {
    let (ok, message) = match &s.playback.ytdlp {
        Some(y) => y.selftest(TEST_URL, s.playback.cookies().as_deref()).await,
        None => (false, "essai impossible : yt-dlp introuvable".to_owned()),
    };
    s.playback.health.record(ok, if ok { None } else { Some(stream_health::classify(&message, false)) });
    Json(json!({ "ok": ok, "message": message }))
}

/// Mise à jour de yt-dlp tout de suite (sinon chaque nuit) : le programme Python d'origine, qui redémarre Sona si une nouvelle version arrive.
async fn update_ytdlp(State(s): State<AppState>, _: Owner) -> Result<(StatusCode, Json<Value>), ApiError> {
    let root = s.settings.root.clone();
    let python = ["Scripts", "bin"].iter().flat_map(|d| ["python.exe", "python"].map(|n| root.join(".venv").join(d).join(n))).find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("python3"));
    let log_path = root.join("data").join("ytdlp_update.log");
    let _ = std::fs::create_dir_all(root.join("data"));
    let log = std::fs::OpenOptions::new().create(true).append(true).open(&log_path).map_err(ApiError::internal)?;
    let log_err = log.try_clone().map_err(ApiError::internal)?;
    let mut cmd = std::process::Command::new(python);
    cmd.args(["-m", "app.services.ytdlp_updater"]).current_dir(&root).stdout(log).stderr(log_err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn().map_err(ApiError::internal)?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "started": true, "message": "Mise à jour lancée : Sona redémarre dans une minute si une nouvelle version arrive." }))))
}

#[derive(Deserialize)]
struct UseSourceIn {
    url: String,
}

static YOUTUBE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w-]{11}$").unwrap());
static SOUNDCLOUD_API_TRACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/tracks/(?:soundcloud%3Atracks%3A)?(\d+)$").unwrap());

/// Identifiant de source (voir `Candidate.video_id`) d'un lien YouTube ou SoundCloud collé par l'admin ; `Err` : message à montrer.
pub async fn source_from_url(s: &AppState, url: &str) -> Result<String, String> {
    let url = url.trim();
    let parsed = reqwest::Url::parse(url).ok();
    let host = parsed.as_ref().and_then(|u| u.host_str()).unwrap_or("").to_lowercase();
    if ["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"].contains(&host.as_str()) {
        let u = parsed.as_ref().ok_or("Lien YouTube sans identifiant de vidéo.")?;
        let video_id = if host == "youtu.be" { u.path().trim_matches('/').split('/').next().unwrap_or("").to_owned() } else { u.query_pairs().find(|(k, _)| k == "v").map(|(_, v)| v.into_owned()).unwrap_or_default() };
        return if YOUTUBE_ID.is_match(&video_id) { Ok(video_id) } else { Err("Lien YouTube sans identifiant de vidéo.".into()) };
    }
    if ["soundcloud.com", "www.soundcloud.com", "m.soundcloud.com", "on.soundcloud.com", "api.soundcloud.com", "api-v2.soundcloud.com"].contains(&host.as_str()) {
        let path = parsed.as_ref().map(|u| u.path().to_owned()).unwrap_or_default();
        if let Some(c) = SOUNDCLOUD_API_TRACK.captures(&path) {
            return Ok(format!("soundcloud:{}", &c[1]));
        }
        let unreadable = || "Lien SoundCloud illisible : ce n'est pas un titre, ou SoundCloud ne répond pas.".to_owned();
        let ytdlp = s.playback.ytdlp.as_ref().ok_or_else(unreadable)?;
        let info = ytdlp.info(url).await.map_err(|e| {
            tracing::info!("Lien SoundCloud illisible {url:?} : {e}");
            unreadable()
        })?;
        let id = info.get("id").map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned)).unwrap_or_default();
        return if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) { Ok(format!("soundcloud:{id}")) } else { Err(unreadable()) };
    }
    Err("Seuls les liens YouTube et SoundCloud sont acceptés.".into())
}

/// Choisit à la main la source d'un titre qui n'a pas de bonne version : essayée en premier à la prochaine lecture, et toujours comparée à
/// l'extrait officiel (un audio qui n'est pas le bon enregistrement reste écarté).
async fn use_source(State(s): State<AppState>, _: Owner, Path((source, source_id)): Path<(String, String)>, ApiJson(body): ApiJson<UseSourceIn>) -> Result<Json<Value>, ApiError> {
    check_len("url", &body.url, 8, 500)?;
    let video_id = source_from_url(&s, &body.url).await.map_err(|m| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, &m))?;
    repo::unreject_source(&s.db, &source, &source_id, &video_id).await.map_err(ApiError::internal)?;
    repo::stream_source_set(&s.db, &source, &source_id, &video_id).await.map_err(ApiError::internal)?;
    s.playback.allow_source(&source, &source_id, &video_id);
    tracing::info!("Source {video_id} choisie à la main pour {source}:{source_id}");
    Ok(Json(json!({ "video_id": video_id })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_valides() {
        let ok = ".youtube.com\tTRUE\t/\tTRUE\t0\tSID\tabc\n# commentaire\n#HttpOnly_.google.com\tTRUE\t/\tTRUE\t0\tHSID\tdef\n";
        assert_eq!(validate_cookies(ok), Ok(2));
        assert!(validate_cookies("pas un fichier\n").is_err());
        assert!(validate_cookies(".example.com\tTRUE\t/\tTRUE\t0\tA\tb\n").unwrap_err().starts_with("Aucun cookie YouTube"));
    }
}
