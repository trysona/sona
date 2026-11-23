mod app;
mod artwork;
mod audio_analysis;
mod audio_match;
mod apple;
mod cache;
mod auth;
mod config;
mod db;
mod deezer;
mod discord_storage;
mod download;
mod http;
mod lastfm;
mod links;
mod media;
mod musicbrainz;
mod models;
mod proxy;
mod preview;
mod repo;
mod resolver;
mod search;
mod sources;
mod spotify;
mod stream_health;
mod versions;
mod ytdlp;
mod ytmusic;
mod routes;

use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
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
    let state = app::AppState {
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
    };
    axum::serve(tokio::net::TcpListener::bind(&addr).await?, app::router(state)).await?;
    Ok(())
}

#[cfg(test)]
mod tests_phase1;

#[cfg(test)]
mod tests_phase2;
