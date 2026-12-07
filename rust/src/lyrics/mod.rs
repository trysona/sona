//! Paroles : fournisseurs (LRCLIB, NetEase, Musixmatch, Genius), choix de la meilleure réponse et cache en base.

pub mod genius;
pub mod lrclib;
pub mod model;
pub mod musixmatch;
pub mod netease;
pub mod service;

use std::sync::Arc;

use sqlx::SqlitePool;

/// Service des paroles : NetEase, Musixmatch et Genius seulement avec `LYRICS_EXTRA_SOURCES` (actif par défaut), comme Python.
/// `base` : adresses des fournisseurs (variables `*_BASE` des essais ; `None` = les vraies).
pub fn build(db: SqlitePool, extra: bool, musixmatch_token: Option<&str>, base: &dyn Fn(&str) -> Option<String>) -> Arc<service::LyricsService> {
    Arc::new(service::LyricsService::new(
        db,
        Arc::new(lrclib::Lrclib::new(base("LRCLIB_API_BASE").as_deref())),
        extra.then(|| Arc::new(netease::Netease::new(base("NETEASE_API_BASE").as_deref()))),
        extra.then(|| Arc::new(musixmatch::Musixmatch::new(musixmatch_token, base("MUSIXMATCH_API_BASE").as_deref()))),
        extra.then(|| Arc::new(genius::Genius::new(base("GENIUS_BASE").as_deref()))),
    ))
}
