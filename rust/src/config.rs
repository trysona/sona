//! Réglages, lus dans les mêmes variables d'environnement que `app/config.py`.
//! Chaque phase du portage ajoute ici les champs dont elle a besoin.

use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub api_token: Option<String>,
    pub api_user_id: i64,
    pub lastfm_user: Option<String>,
    pub spotify_configured: bool,
    /// Dossier de musique locale configuré : le fichier lossless prime alors sur le cache, Python tranche.
    pub local_music_dir: bool,
    /// Adresse publique de l'API pour fabriquer les liens de partage (sans « / » final).
    pub share_base_url: Option<String>,
    pub bot_token: Option<String>,
    /// Pseudos Last.fm administrateurs (acceptés d'office), en minuscules.
    pub admin_lastfm_users: Vec<String>,
    pub lastfm_base: String,
    pub telegram_base: String,
    pub lastfm_api_key: Option<String>,
    pub lastfm_api_secret: Option<String>,
    pub root: PathBuf,
    pub database_path: PathBuf,
    pub host: String,
    pub port: u16,
    /// API Python encore en service : reçoit tout ce que Rust ne sert pas encore.
    pub upstream: String,
}

fn var(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Racine du dépôt : `SONA_ROOT`, sinon le dossier courant (ou son parent
/// quand on lance `cargo run` depuis `rust/`).
fn root() -> PathBuf {
    if let Some(r) = var("SONA_ROOT") {
        return r.into();
    }
    let cwd = env::current_dir().expect("dossier courant illisible");
    match cwd.file_name().and_then(|n| n.to_str()) {
        Some("rust") => cwd.parent().map(Path::to_path_buf).unwrap_or(cwd),
        _ => cwd,
    }
}

pub fn load() -> Settings {
    let root = root();
    // Comme `load_dotenv` : n'écrase pas l'environnement déjà posé.
    let _ = dotenvy::from_path(root.join(".env"));

    let db = PathBuf::from(var("DATABASE_PATH").unwrap_or_else(|| "data/sona.db".into()));
    Settings {
        api_token: var("API_TOKEN"),
        api_user_id: var("API_USER_ID").and_then(|v| v.parse().ok()).unwrap_or(1),
        lastfm_user: var("LASTFM_USER"),
        spotify_configured: var("SPOTIFY_CLIENT_ID").is_some() && var("SPOTIFY_CLIENT_SECRET").is_some(),
        local_music_dir: var("LOCAL_MUSIC_DIR").is_some(),
        share_base_url: var("SHARE_BASE_URL").map(|u| u.trim_end_matches('/').to_owned()),
        bot_token: var("BOT_TOKEN"),
        admin_lastfm_users: var("ADMIN_LASTFM_USERS")
            .or_else(|| var("LASTFM_USER"))
            .unwrap_or_default()
            .split(',')
            .map(|n| n.trim().to_lowercase())
            .filter(|n| !n.is_empty())
            .collect(),
        lastfm_base: var("LASTFM_API_BASE").unwrap_or_else(|| "https://ws.audioscrobbler.com/2.0/".into()),
        telegram_base: var("TELEGRAM_API_BASE").unwrap_or_else(|| "https://api.telegram.org".into()),
        lastfm_api_key: var("LASTFM_API_KEY"),
        lastfm_api_secret: var("LASTFM_API_SECRET"),
        database_path: if db.is_absolute() { db } else { root.join(db) },
        root,
        host: var("API_HOST").unwrap_or_else(|| "127.0.0.1".into()),
        port: var("API_PORT").and_then(|v| v.parse().ok()).unwrap_or(8000),
        upstream: var("PY_UPSTREAM")
            .unwrap_or_else(|| "http://127.0.0.1:8001".into())
            .trim_end_matches('/')
            .to_owned(),
    }
}
