//! Écoutes (`plays`) : ajout, lecture par période, séries (`app/db/repository.py`).

use sqlx::SqlitePool;

use super::Result;

const COLUMNS: &str = "played_at, title, artist, album, source, source_id, artist_source_id, album_source_id, cover_url, duration_seconds, listened_seconds, origin, lat, lon";

#[derive(sqlx::FromRow, Clone, Debug, PartialEq)]
pub struct Play {
    pub played_at: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub source: Option<String>,
    pub source_id: Option<String>,
    pub artist_source_id: Option<String>,
    pub album_source_id: Option<String>,
    pub cover_url: Option<String>,
    pub duration_seconds: Option<i64>,
    pub listened_seconds: Option<i64>,
    pub origin: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

/// Ajoute des écoutes ; les doublons exacts (même instant, titre, artiste) sont ignorés. Renvoie celles réellement ajoutées.
pub async fn plays_add(db: &SqlitePool, user_id: i64, plays: &[Play]) -> Result<Vec<Play>> {
    let mut added = Vec::new();
    let mut tx = db.begin().await?;
    for p in plays {
        let done = sqlx::query(sqlx::AssertSqlSafe(format!("INSERT OR IGNORE INTO plays (user_id, {COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")))
            .bind(user_id)
            .bind(&p.played_at)
            .bind(&p.title)
            .bind(&p.artist)
            .bind(&p.album)
            .bind(&p.source)
            .bind(&p.source_id)
            .bind(&p.artist_source_id)
            .bind(&p.album_source_id)
            .bind(&p.cover_url)
            .bind(p.duration_seconds)
            .bind(p.listened_seconds)
            .bind(&p.origin)
            .bind(p.lat)
            .bind(p.lon)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() > 0 {
            added.push(p.clone());
        }
    }
    tx.commit().await?;
    Ok(added)
}

/// Écoutes de [start, end[ (horodatages ISO UTC), ordre chronologique.
pub async fn plays_between(db: &SqlitePool, user_id: i64, start: Option<&str>, end: Option<&str>) -> Result<Vec<Play>> {
    let mut sql = format!("SELECT {COLUMNS} FROM plays WHERE user_id=?");
    if start.is_some() {
        sql += " AND played_at >= ?";
    }
    if end.is_some() {
        sql += " AND played_at < ?";
    }
    sql += " ORDER BY played_at";
    let mut q = sqlx::query_as::<_, Play>(sqlx::AssertSqlSafe(sql)).bind(user_id);
    if let Some(s) = start {
        q = q.bind(s.to_owned());
    }
    if let Some(e) = end {
        q = q.bind(e.to_owned());
    }
    q.fetch_all(db).await
}

pub async fn plays_recent(db: &SqlitePool, user_id: i64, limit: i64) -> Result<Vec<Play>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM plays WHERE user_id=? ORDER BY played_at DESC LIMIT ?"))).bind(user_id).bind(limit).fetch_all(db).await
}

/// Première écoute de chaque artiste (clé : `lower()` de SQLite, ASCII seulement, comme Python).
pub async fn plays_first_by_artist(db: &SqlitePool, user_id: i64) -> Result<std::collections::HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT lower(artist) AS k, MIN(played_at) AS first FROM plays WHERE user_id=? GROUP BY lower(artist)").bind(user_id).fetch_all(db).await?;
    Ok(rows.into_iter().collect())
}

/// Horodatages de toutes les écoutes (série de jours).
pub async fn plays_days(db: &SqlitePool, user_id: i64) -> Result<Vec<String>> {
    sqlx::query_scalar("SELECT played_at FROM plays WHERE user_id=? ORDER BY played_at").bind(user_id).fetch_all(db).await
}

/// Horodatage de la dernière écoute venue de `origin`.
pub async fn plays_latest(db: &SqlitePool, user_id: i64, origin: &str) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT MAX(played_at) FROM plays WHERE user_id=? AND origin=?").bind(user_id).bind(origin).fetch_one(db).await
}

pub async fn plays_timestamps(db: &SqlitePool, user_id: i64, origin: &str) -> Result<std::collections::HashSet<String>> {
    Ok(sqlx::query_scalar("SELECT played_at FROM plays WHERE user_id=? AND origin=?").bind(user_id).bind(origin).fetch_all(db).await?.into_iter().collect())
}

/// Titres les plus écoutés depuis `since`, tous comptes confondus (karaoké préparé la nuit).
pub async fn plays_top_tracks(db: &SqlitePool, since: &str, limit: i64) -> Result<Vec<(String, String)>> {
    sqlx::query_as(
        "SELECT source, source_id FROM plays WHERE source IS NOT NULL AND source_id IS NOT NULL AND played_at >= ?
         GROUP BY source, source_id ORDER BY COUNT(*) DESC, MAX(played_at) DESC LIMIT ?",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(db)
    .await
}
