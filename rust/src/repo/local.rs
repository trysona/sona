//! Musique locale (`local_tracks`) : `app/db/repository.py`.

use std::collections::HashMap;

use sqlx::{AssertSqlSafe, SqlitePool};

use super::Result;

#[derive(sqlx::FromRow, Clone, Default)]
pub struct LocalRow {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<String>,
    pub duration_seconds: Option<i64>,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub codec: String,
    pub lossless: i64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub size: i64,
    pub mtime: f64,
    pub norm: String,
    pub isrc: Option<String>,
}

const COLUMNS: &str = "id, path, title, artist, album, year, duration_seconds, track_number, disc_number, codec, lossless, bitrate, sample_rate, bit_depth, size, mtime, norm, isrc";

/// chemin relatif → (taille, mtime) : de quoi ne relire que ce qui a changé.
pub async fn local_known(db: &SqlitePool) -> Result<HashMap<String, (i64, f64)>> {
    let rows: Vec<(String, i64, f64)> = sqlx::query_as("SELECT path, size, mtime FROM local_tracks").fetch_all(db).await?;
    Ok(rows.into_iter().map(|(p, s, m)| (p, (s, m))).collect())
}

pub async fn local_upsert(db: &SqlitePool, rows: &[LocalRow]) -> Result<()> {
    let mut tx = db.begin().await?;
    for r in rows {
        sqlx::query(AssertSqlSafe(format!("INSERT OR REPLACE INTO local_tracks ({COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")))
            .bind(&r.id)
            .bind(&r.path)
            .bind(&r.title)
            .bind(&r.artist)
            .bind(&r.album)
            .bind(&r.year)
            .bind(r.duration_seconds)
            .bind(r.track_number)
            .bind(r.disc_number)
            .bind(&r.codec)
            .bind(r.lossless)
            .bind(r.bitrate)
            .bind(r.sample_rate)
            .bind(r.bit_depth)
            .bind(r.size)
            .bind(r.mtime)
            .bind(&r.norm)
            .bind(&r.isrc)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

pub async fn local_delete_paths(db: &SqlitePool, paths: &[String]) -> Result<()> {
    let mut tx = db.begin().await?;
    for p in paths {
        sqlx::query("DELETE FROM local_tracks WHERE path=?").bind(p).execute(&mut *tx).await?;
    }
    tx.commit().await
}

pub async fn local_get(db: &SqlitePool, id: &str) -> Result<Option<LocalRow>> {
    sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM local_tracks WHERE id=?"))).bind(id).fetch_optional(db).await
}

/// Meilleure version locale d'un titre : ISRC d'abord, sinon nom normalisé ; lossless avant le reste.
pub async fn local_find(db: &SqlitePool, norm: &str, isrc: Option<&str>) -> Result<Option<LocalRow>> {
    if let Some(isrc) = isrc.filter(|i| !i.is_empty()) {
        let row = sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM local_tracks WHERE isrc=? ORDER BY lossless DESC, bitrate DESC LIMIT 1"))).bind(isrc.to_uppercase()).fetch_optional(db).await?;
        if row.is_some() {
            return Ok(row);
        }
    }
    sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM local_tracks WHERE norm=? ORDER BY lossless DESC, bitrate DESC LIMIT 1"))).bind(norm).fetch_optional(db).await
}

pub async fn local_list(db: &SqlitePool, q: &str, offset: i64, limit: i64) -> Result<(Vec<LocalRow>, i64)> {
    let like = if q.trim().is_empty() { "%".to_owned() } else { format!("%{}%", q.trim().to_lowercase()) };
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM local_tracks WHERE norm LIKE ? OR LOWER(COALESCE(album,'')) LIKE ?").bind(&like).bind(&like).fetch_one(db).await?;
    let rows = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM local_tracks WHERE norm LIKE ? OR LOWER(COALESCE(album,'')) LIKE ?
         ORDER BY artist COLLATE NOCASE, COALESCE(album,'') COLLATE NOCASE, disc_number, track_number, title COLLATE NOCASE LIMIT ? OFFSET ?"
    )))
    .bind(&like)
    .bind(&like)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    Ok((rows, total))
}
