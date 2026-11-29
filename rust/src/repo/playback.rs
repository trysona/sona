//! Requêtes de la lecture : cache audio, source retenue, sources écartées, analyse AutoMix, coffre Drivecord
//! (`app/db/repository.py`). Le cache de lecture (`stream_cache_get`) est dans `repo.rs`.

use sqlx::SqlitePool;

use super::{Result, now};
use crate::models::TrackInfo;

pub async fn stream_cache_set(db: &SqlitePool, source: &str, source_id: &str, format: &str, quality: &str, file_path: &str, content_type: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO stream_cache (source, source_id, format, quality, file_path, content_type, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(source, source_id, format, quality)
         DO UPDATE SET file_path=excluded.file_path, content_type=excluded.content_type",
    )
    .bind(source)
    .bind(source_id)
    .bind(format)
    .bind(quality)
    .bind(file_path)
    .bind(content_type)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

/// Oublie les fichiers en cache d'un morceau (tous formats) ; renvoie leurs chemins, à supprimer du disque.
pub async fn stream_cache_delete(db: &SqlitePool, source: &str, source_id: &str) -> Result<Vec<String>> {
    let paths: Vec<String> = sqlx::query_scalar("SELECT file_path FROM stream_cache WHERE source=? AND source_id=?").bind(source).bind(source_id).fetch_all(db).await?;
    sqlx::query("DELETE FROM stream_cache WHERE source=? AND source_id=?").bind(source).bind(source_id).execute(db).await?;
    Ok(paths)
}

pub async fn stream_source_get(db: &SqlitePool, source: &str, source_id: &str) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT video_id FROM stream_sources WHERE source=? AND source_id=?").bind(source).bind(source_id).fetch_optional(db).await
}

pub async fn stream_source_set(db: &SqlitePool, source: &str, source_id: &str, video_id: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO stream_sources (source, source_id, video_id, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(source, source_id) DO UPDATE SET video_id=excluded.video_id, updated_at=excluded.updated_at",
    )
    .bind(source)
    .bind(source_id)
    .bind(video_id)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

/// Oublie la source retenue pour ce morceau, si c'est bien `video_id`.
pub async fn stream_source_forget(db: &SqlitePool, source: &str, source_id: &str, video_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM stream_sources WHERE source=? AND source_id=? AND video_id=?").bind(source).bind(source_id).bind(video_id).execute(db).await?;
    Ok(())
}

pub async fn rejected_sources(db: &SqlitePool, source: &str, source_id: &str) -> Result<std::collections::HashSet<String>> {
    let ids: Vec<String> = sqlx::query_scalar("SELECT video_id FROM rejected_sources WHERE source=? AND source_id=?").bind(source).bind(source_id).fetch_all(db).await?;
    Ok(ids.into_iter().collect())
}

pub async fn reject_source(db: &SqlitePool, source: &str, source_id: &str, video_id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("INSERT OR IGNORE INTO rejected_sources (source, source_id, video_id, rejected_at) VALUES (?, ?, ?, ?)")
        .bind(source)
        .bind(source_id)
        .bind(video_id)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM stream_sources WHERE source=? AND source_id=? AND video_id=?").bind(source).bind(source_id).bind(video_id).execute(&mut *tx).await?;
    tx.commit().await
}

#[allow(dead_code)] // `use-source` (admin), encore chez Python
pub async fn unreject_source(db: &SqlitePool, source: &str, source_id: &str, video_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM rejected_sources WHERE source=? AND source_id=? AND video_id=?").bind(source).bind(source_id).bind(video_id).execute(db).await?;
    Ok(())
}

/// Fiche d'un titre déjà rencontré (playlist, écoutes) : de quoi le lire quand sa source d'origine ne le retrouve plus.
pub async fn known_track(db: &SqlitePool, source: &str, source_id: &str) -> Result<Option<TrackInfo>> {
    type Row = (String, String, Option<String>, Option<String>, Option<i64>, Option<String>, Option<String>, Option<String>);
    let from_row = |title_artist: Row| TrackInfo { release_date: None, popularity: None,
        source: source.to_owned(),
        source_id: source_id.to_owned(),
        title: title_artist.0,
        artist: title_artist.1,
        album: title_artist.2,
        year: title_artist.3,
        duration_seconds: title_artist.4,
        cover_url: title_artist.5,
        artist_source_id: title_artist.6,
        album_source_id: title_artist.7,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    };
    let row: Option<Row> = sqlx::query_as(
        "SELECT title, artist, album, year, duration_seconds, cover_url, artist_source_id, album_source_id
         FROM playlist_tracks WHERE source=? AND source_id=? LIMIT 1",
    )
    .bind(source)
    .bind(source_id)
    .fetch_optional(db)
    .await?;
    if let Some(r) = row {
        return Ok(Some(from_row(r)));
    }
    let row: Option<Row> = sqlx::query_as(
        "SELECT title, artist, album, NULL, duration_seconds, cover_url, artist_source_id, album_source_id
         FROM plays WHERE source=? AND source_id=? ORDER BY played_at DESC LIMIT 1",
    )
    .bind(source)
    .bind(source_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(from_row))
}

// -- Analyse AutoMix ---------------------------------------------------------

#[derive(sqlx::FromRow, Clone, Debug, Default, PartialEq)]
pub struct AnalysisRow {
    pub loudness: f64,
    pub start: f64,
    pub mix_out: f64,
    pub end_time: f64,
    pub duration: f64,
    pub bpm: Option<f64>,
    pub beat_offset: Option<f64>,
    pub downbeat: Option<f64>,
    pub key_camelot: Option<String>,
    pub key_name: Option<String>,
    pub key_confidence: Option<f64>,
    pub tempo_confidence: Option<f64>,
    pub version: Option<i64>,
}

pub async fn analysis_get(db: &SqlitePool, source: &str, source_id: &str) -> Result<Option<AnalysisRow>> {
    sqlx::query_as("SELECT loudness, start, mix_out, end_time, duration, bpm, beat_offset, downbeat, key_camelot, key_name, key_confidence, tempo_confidence, version FROM track_analysis WHERE source=? AND source_id=?")
        .bind(source)
        .bind(source_id)
        .fetch_optional(db)
        .await
}

pub async fn analysis_set(db: &SqlitePool, source: &str, source_id: &str, a: &AnalysisRow) -> Result<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO track_analysis (source, source_id, loudness, start, mix_out, end_time, duration, analyzed_at,
             bpm, beat_offset, downbeat, key_camelot, key_name, key_confidence, tempo_confidence, version)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(source)
    .bind(source_id)
    .bind(a.loudness)
    .bind(a.start)
    .bind(a.mix_out)
    .bind(a.end_time)
    .bind(a.duration)
    .bind(now())
    .bind(a.bpm)
    .bind(a.beat_offset)
    .bind(a.downbeat)
    .bind(&a.key_camelot)
    .bind(&a.key_name)
    .bind(a.key_confidence)
    .bind(a.tempo_confidence)
    .bind(a.version.unwrap_or(1))
    .execute(db)
    .await?;
    Ok(())
}

pub async fn analysis_delete(db: &SqlitePool, source: &str, source_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM track_analysis WHERE source=? AND source_id=?").bind(source).bind(source_id).execute(db).await?;
    Ok(())
}

// -- Coffre audio Drivecord --------------------------------------------------

#[derive(sqlx::FromRow, Clone, Debug)]
pub struct VaultRow {
    pub filename: String,
    pub size: i64,
    pub chunks: String,
    pub content_type: String,
}

pub async fn vault_get(db: &SqlitePool, source: &str, source_id: &str, format: &str, quality: &str) -> Result<Option<VaultRow>> {
    sqlx::query_as("SELECT filename, size, chunks, content_type FROM audio_vault WHERE source=? AND source_id=? AND format=? AND quality=?")
        .bind(source)
        .bind(source_id)
        .bind(format)
        .bind(quality)
        .fetch_optional(db)
        .await
}

#[allow(clippy::too_many_arguments)]
pub async fn vault_set(db: &SqlitePool, source: &str, source_id: &str, format: &str, quality: &str, filename: &str, size: i64, chunks: &str, content_type: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO audio_vault (source, source_id, format, quality, filename, size, chunks, content_type, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(source, source_id, format, quality)
         DO UPDATE SET filename=excluded.filename, size=excluded.size, chunks=excluded.chunks, content_type=excluded.content_type",
    )
    .bind(source)
    .bind(source_id)
    .bind(format)
    .bind(quality)
    .bind(filename)
    .bind(size)
    .bind(chunks)
    .bind(content_type)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

/// Oublie les copies d'un titre (tous formats) ; renvoie leurs morceaux (JSON), à effacer de Discord.
pub async fn vault_delete(db: &SqlitePool, source: &str, source_id: &str) -> Result<Vec<String>> {
    let rows: Vec<String> = sqlx::query_scalar("SELECT chunks FROM audio_vault WHERE source=? AND source_id=?").bind(source).bind(source_id).fetch_all(db).await?;
    sqlx::query("DELETE FROM audio_vault WHERE source=? AND source_id=?").bind(source).bind(source_id).execute(db).await?;
    Ok(rows)
}

#[derive(sqlx::FromRow, Clone, Debug)]
pub struct MissingRow {
    pub source: String,
    pub source_id: String,
    pub format: String,
    pub quality: String,
    pub file_path: String,
    pub content_type: String,
}

/// Titres du cache disque pas encore dans le coffre, les plus récents d'abord (rattrapage).
pub async fn vault_missing(db: &SqlitePool, limit: i64) -> Result<Vec<MissingRow>> {
    sqlx::query_as(
        "SELECT s.source, s.source_id, s.format, s.quality, s.file_path, s.content_type
         FROM stream_cache s
         LEFT JOIN audio_vault v ON v.source=s.source AND v.source_id=s.source_id AND v.format=s.format AND v.quality=s.quality
         WHERE v.source IS NULL
         ORDER BY s.created_at DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Réautorise toutes les sources écartées d'un titre ; renvoie leur nombre.
pub async fn unreject_sources(db: &SqlitePool, source: &str, source_id: &str) -> Result<u64> {
    Ok(sqlx::query("DELETE FROM rejected_sources WHERE source=? AND source_id=?").bind(source).bind(source_id).execute(db).await?.rows_affected())
}
