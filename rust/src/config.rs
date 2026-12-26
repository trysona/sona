//! Réglages, lus dans les mêmes variables d'environnement que `app/config.py`.
//! Chaque phase du portage ajoute ici les champs dont elle a besoin.

use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Settings {
    /// Comptes (service `sona-accounts`) : adresse interne et secret partagé. Sans eux, seuls les anciens jetons fonctionnent.
    pub sona_accounts_url: Option<String>,
    pub sona_internal_secret: Option<String>,
    /// UUID Supabase du propriétaire (en minuscules) : lui seul gère la lecture (vide : tous les administrateurs).
    pub owner_uid: Option<String>,
    /// Clé de chiffrement de tout ce qui part sur Discord (32 octets).
    pub storage_key: Option<[u8; 32]>,
    /// Fichiers envoyés par les gens (« Mes fichiers ») et place permise par compte, en Mo.
    pub uploads_dir: PathBuf,
    pub upload_quota_mb: i64,
    /// Modèles de séparation du karaoké, place laissée aux pistes (Mo) et fils de calcul.
    pub models_dir: PathBuf,
    pub karaoke_cache_max_mb: u64,
    pub karaoke_threads: usize,
    /// Valeurs PUBLIQUES du projet Supabase, données aux apps natives par `GET /auth/config`.
    pub supabase_url: Option<String>,
    pub supabase_anon_key: Option<String>,
    /// Identifiant client Google (public) : les apps passent alors par trysona.fr au lieu de l'adresse Supabase.
    pub google_client_id: Option<String>,
    pub api_token: Option<String>,
    pub api_user_id: i64,
    /// À partir de cette date, le Sonadump de l'année en cours est consultable.
    pub sonadump_open_from: chrono::NaiveDate,
    pub lastfm_user: Option<String>,
    pub spotify_configured: bool,
    /// Dossier de musique locale configuré : le fichier lossless prime alors sur le cache, Python tranche.
    pub local_music_dir: Option<PathBuf>,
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
    /// Téléchargements en cours (un sous-dossier par téléchargement) et cache des fichiers préparés.
    pub downloads_dir: PathBuf,
    pub stream_cache_dir: PathBuf,
    pub exclusives_cache_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub stream_cache_max_mb: u64,
    /// Pistes du karaoké (Python) : « Mauvaise version ? » les efface aussi.
    pub karaoke_dir: PathBuf,
    pub ffmpeg_path: String,
    /// Fichier de cookies YouTube : `YOUTUBE_COOKIES_FILE`, sinon `data/cookies.txt` s'il existe.
    pub youtube_cookies_file: Option<PathBuf>,
    /// Coffre audio Drivecord : copie de secours des titres préparés (`AUDIO_VAULT=0` le coupe).
    pub audio_vault: bool,
    pub audio_vault_backfill: bool,
    /// Webhook du coffre : `AUDIO_VAULT_WEBHOOK`, sinon celui des exclusifs (`DISCORD_STORAGE_WEBHOOK`).
    pub vault_webhook: Option<String>,
    pub exclusives_webhook: Option<String>,
    /// `LYRICS_EXTRA_SOURCES` (actif par défaut) : NetEase, Musixmatch et Genius en plus de LRCLIB.
    pub lyrics_extra_sources: bool,
    pub musixmatch_token: Option<String>,
    /// Adresse du site web de Sona (`SONA_WEB_URL`), pour le QR code de connexion d'appareil.
    pub web_app_url: Option<String>,
    pub host: String,
    pub port: u16,
    /// API Python encore en service : reçoit tout ce que Rust ne sert pas encore.
    pub upstream: String,
}

fn var(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Le client Google (PUBLIC) du projet Supabase de Sona ; un autre projet donne le sien dans `GOOGLE_CLIENT_ID`.
const SONA_SUPABASE_URL: &str = "https://gllporndfbxalznddgfz.supabase.co";
const SONA_GOOGLE_CLIENT_ID: &str = "493672404640-pkii7a1i7aah1tee0spftlv5hsh19793.apps.googleusercontent.com";

/// `GOOGLE_CLIENT_ID`, sinon celui de Sona pour son projet Supabase. Variable présente mais vide : pas de client.
fn google_client(value: Option<String>, supabase_url: Option<String>) -> Option<String> {
    match value {
        None if supabase_url.is_some_and(|u| u.trim_end_matches('/') == SONA_SUPABASE_URL) => Some(SONA_GOOGLE_CLIENT_ID.into()),
        value => value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()),
    }
}

/// Interrupteur « actif sauf 0 / false / non / no ».
fn flag(name: &str) -> bool {
    !matches!(var(name).map(|v| v.to_lowercase()).as_deref(), Some("0" | "false" | "non" | "no"))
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
        sona_accounts_url: var("SONA_ACCOUNTS_URL").map(|u| u.trim_end_matches('/').to_owned()),
        sona_internal_secret: var("INTERNAL_API_SECRET"),
        owner_uid: var("SONA_OWNER_UID").map(|u| u.to_lowercase()),
        supabase_url: var("SUPABASE_URL").map(|u| u.trim_end_matches('/').to_owned()),
        supabase_anon_key: var("SUPABASE_ANON_KEY"),
        google_client_id: google_client(env::var("GOOGLE_CLIENT_ID").ok(), var("SUPABASE_URL")),
        storage_key: var("STORAGE_KEY").map(|raw| {
            // Comme Python : une valeur mal formée arrête le démarrage.
            hex::decode(&raw).ok().and_then(|b| b.try_into().ok()).expect("STORAGE_KEY doit faire 64 caractères hexadécimaux (openssl rand -hex 32).")
        }),
        uploads_dir: var("UPLOADS_DIR").map_or_else(|| root.join("data/uploads"), |d| if Path::new(&d).is_absolute() { PathBuf::from(d) } else { root.join(d) }),
        upload_quota_mb: var("UPLOAD_QUOTA_MB").and_then(|v| v.parse().ok()).unwrap_or(1024),
        models_dir: var("MODELS_DIR").map_or_else(|| root.join("data/models"), |d| if Path::new(&d).is_absolute() { PathBuf::from(d) } else { root.join(d) }),
        karaoke_cache_max_mb: var("KARAOKE_CACHE_MAX_MB").and_then(|v| v.parse().ok()).unwrap_or(1500),
        karaoke_threads: var("KARAOKE_THREADS").and_then(|v| v.parse().ok()).unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(2))),
        api_token: var("API_TOKEN"),
        api_user_id: var("API_USER_ID").and_then(|v| v.parse().ok()).unwrap_or(1),
        sonadump_open_from: var("SONADUMP_OPEN_FROM").and_then(|v| v.parse().ok()).unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 12, 1).expect("date")),
        lastfm_user: var("LASTFM_USER"),
        spotify_configured: var("SPOTIFY_CLIENT_ID").is_some() && var("SPOTIFY_CLIENT_SECRET").is_some(),
        local_music_dir: var("LOCAL_MUSIC_DIR").map(|d| if Path::new(&d).is_absolute() { PathBuf::from(d) } else { root.join(d) }),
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
        downloads_dir: root.join("data").join("cache"),
        stream_cache_dir: root.join("data").join("stream_cache"),
        backup_dir: var("BACKUP_DIR").map_or_else(|| root.join("data").join("backups"), |d| if Path::new(&d).is_absolute() { d.into() } else { root.join(d) }),
        exclusives_cache_dir: var("EXCLUSIVES_CACHE_DIR").map_or_else(|| root.join("data").join("exclusives"), |d| if Path::new(&d).is_absolute() { d.into() } else { root.join(d) }),
        karaoke_dir: var("KARAOKE_DIR").map_or_else(|| root.join("data").join("karaoke"), |d| if Path::new(&d).is_absolute() { d.into() } else { root.join(d) }),
        stream_cache_max_mb: var("STREAM_CACHE_MAX_MB").and_then(|v| v.parse().ok()).unwrap_or(2048),
        ffmpeg_path: crate::ytdlp::resolve_ffmpeg(),
        youtube_cookies_file: {
            let file = var("YOUTUBE_COOKIES_FILE").map_or_else(|| root.join("data").join("cookies.txt"), PathBuf::from);
            let file = if file.is_absolute() { file } else { root.join(file) };
            file.is_file().then_some(file)
        },
        audio_vault: flag("AUDIO_VAULT"),
        audio_vault_backfill: flag("AUDIO_VAULT_BACKFILL"),
        web_app_url: var("SONA_WEB_URL").map(|u| u.trim_end_matches('/').to_owned()),
        exclusives_webhook: var("DISCORD_STORAGE_WEBHOOK"),
        lyrics_extra_sources: flag("LYRICS_EXTRA_SOURCES"),
        musixmatch_token: var("MUSIXMATCH_TOKEN"),
        vault_webhook: var("AUDIO_VAULT_WEBHOOK").or_else(|| var("DISCORD_STORAGE_WEBHOOK")),
        root,
        host: var("API_HOST").unwrap_or_else(|| "127.0.0.1".into()),
        port: var("API_PORT").and_then(|v| v.parse().ok()).unwrap_or(8000),
        upstream: var("PY_UPSTREAM")
            .unwrap_or_else(|| "http://127.0.0.1:8001".into())
            .trim_end_matches('/')
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_google_connu_pour_le_projet_de_sona() {
        let sona = Some(format!("{SONA_SUPABASE_URL}/"));
        assert_eq!(google_client(None, sona.clone()).as_deref(), Some(SONA_GOOGLE_CLIENT_ID));
        assert_eq!(google_client(Some(" ".into()), sona.clone()), None);
        assert_eq!(google_client(Some("autre".into()), sona).as_deref(), Some("autre"));
        assert_eq!(google_client(None, Some("https://x.supabase.co".into())), None);
    }
}
