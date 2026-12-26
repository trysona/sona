mod app;
mod artwork;
mod artist_photos;
mod audio_analysis;
mod audio_features;
mod audio_match;
mod accounts;
mod apple;
mod apple_motion;
mod apple_playlist;
mod tasks;
mod youtube_session;
mod lyrics;
mod local_library;
mod audio_probe;
mod import_playlist;
mod artist_bio;
mod cache;
mod auth;
mod config;
mod connect;
mod device_login;
mod db;
mod deezer;
mod discord_storage;
mod download;
mod faststart;
mod http;
mod karaoke;
mod separation;
mod radio_covers;
mod shazam;
mod lastfm;
mod limits;
mod links;
mod media;
mod party;
mod station;
mod musicbrainz;
mod models;
mod playback;
mod presence;
mod radio_mix;
mod random_py;
mod recap;
mod privacy;
mod proxy;
mod preview;
mod repo;
mod resolver;
mod search;
mod sources;
mod spotify;
mod social;
mod sonadump;
mod stats;
mod stream_health;
mod vault;
mod tv_cast;
mod versions;
mod ytdlp;
mod ytmusic;
mod routes;

use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // `sona separate …` : le calcul du karaoké, dans son propre processus (sa sortie est lue par le serveur).
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "separate") {
        std::process::exit(separation::command(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "mask") {
        std::process::exit(separation::mask_command(&args[2..]));
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let settings = config::load();
    if settings.api_token.is_none() {
        tracing::warn!("API_TOKEN manquant dans .env : seules les connexions Last.fm de l'app sont acceptées.");
    }
    let db = db::connect(&settings.database_path).await?;
    let addr = format!("{}:{}", settings.host, settings.port);
    tracing::info!("API Sona (Rust) sur {addr}, reste relayé à {}", settings.upstream);

    let lastfm = match (&settings.lastfm_api_key, &settings.lastfm_api_secret) {
        (Some(k), Some(s)) => Some(Arc::new(lastfm::Lastfm::new(&settings.lastfm_base, k, s))),
        _ => None,
    };
    let base = |var: &str, default: &str| std::env::var(var).unwrap_or_else(|_| default.into());
    for dir in [&settings.downloads_dir, &settings.stream_cache_dir] {
        std::fs::create_dir_all(dir)?;
    }
    let ytdlp = ytdlp::Ytdlp::locate(&settings.root, &settings.ffmpeg_path);
    if ytdlp.is_none() {
        tracing::warn!("yt-dlp introuvable : la lecture reste à Python.");
    }
    let playback = playback::Playback::new(
        ytdlp,
        ytmusic::YtMusic::new(&base("YTMUSIC_API_BASE", "https://music.youtube.com")),
        media::Soundcloud::new(),
        vault::Vault::new(db.clone(), settings.vault_webhook.as_deref(), settings.audio_vault, settings.audio_vault_backfill).with_key(settings.storage_key),
        playback::server_version(&settings.root),
    );
    let lyrics = lyrics::build(db.clone(), settings.lyrics_extra_sources, settings.musixmatch_token.as_deref(), &|var| std::env::var(var).ok());
    playback.set_cookies(settings.youtube_cookies_file.clone());
    let accounts = match (&settings.sona_accounts_url, &settings.sona_internal_secret) {
        (Some(url), Some(secret)) => Some(Arc::new(accounts::SonaAccounts::new(url, secret))),
        _ => None,
    };
    let state = app::AppState {
        karaoke: Default::default(),
        tv: Default::default(),
        parties: Default::default(),
        devices: Default::default(),
        connect: Default::default(),
        accounts,
        queries: Default::default(),
        suggest: Default::default(),
        settings: Arc::new(settings),
        db,
        http: app::http_client(),
        deezer: Arc::new(deezer::Deezer::new(&base("DEEZER_API_BASE", "https://api.deezer.com"))),
        apple: Arc::new(apple::Apple::new(&base("APPLE_API_BASE", "https://itunes.apple.com"))),
        spotify: Arc::new(spotify::Spotify::new(&base("SPOTIFY_WEB_BASE", "https://open.spotify.com"))),
        musicbrainz: Arc::new(musicbrainz::MusicBrainz::new(&base("MUSICBRAINZ_API_BASE", "https://musicbrainz.org/ws/2"))),
        lastfm,
        playback: Arc::new(playback),
        presence: Default::default(),
        lastfm_sync: Default::default(),
        lastfm_imports: Default::default(),
        tastes: Default::default(),
        photos: Default::default(),
        mixes: Default::default(),
        lyrics,
    };
    tokio::spawn(playback::watch_streaming(state.clone()));
    let cache = state.settings.stream_cache_dir.clone();
    tokio::task::spawn_blocking(move || {
        let done = faststart::optimize_all(&cache);
        if done > 0 {
            tracing::info!("{done} fichiers du cache démarrent plus vite (index au début)");
        }
    });
    // Sessions et stations : reprise après redémarrage, puis sauvegarde et répertoire.
    routes::station_restore(&state).await;
    tokio::spawn(routes::station_task(state.clone()));
    // Une session YouTube morte se voit au démarrage plutôt qu'au premier téléchargement raté.
    youtube_session::schedule_check(&state, "démarrage");
    tasks::spawn_all(&state);
    // Le rattrapage du coffre est aussi fait par Python tant qu'il tourne : un seul des deux à la fois.
    if std::env::var("SONA_RUST_VAULT_BACKFILL").is_ok_and(|v| v == "1") {
        tokio::spawn(state.playback.vault.clone().backfill_loop());
    }
    axum::serve(tokio::net::TcpListener::bind(&addr).await?, app::router(state)).await?;
    Ok(())
}

#[cfg(test)]
mod tests_phase1;

#[cfg(test)]
mod tests_phase2;

#[cfg(test)]
mod tests_phase3;
#[cfg(test)]
mod tests_privacy;
