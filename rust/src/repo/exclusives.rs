//! Exclus (`exclusives`, `exclusive_versions`, `artist_personas`) : lecture et métadonnées (`app/db/repository.py`).

use std::collections::HashMap;

use sqlx::{AssertSqlSafe, SqlitePool};

use super::Result;

#[derive(sqlx::FromRow, Clone)]
pub struct Exclusive {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_source: Option<String>,
    pub artist_source_id: Option<String>,
    pub year: Option<String>,
    pub kind: String,
    pub duration_seconds: Option<i64>,
    pub mime: String,
    pub filename: String,
    pub size: i64,
    pub chunks: String,
    pub codec: Option<String>,
    pub lossless: i64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub cover_chunks: Option<String>,
    pub cover_mime: Option<String>,
    pub persona: Option<String>,
    pub album: Option<String>,
    pub album_kind: Option<String>,
    pub track_number: Option<i64>,
    pub release_order: Option<i64>,
}

/// Version ajoutée d'un exclu (autre fichier, autre qualité).
#[derive(sqlx::FromRow, Clone)]
pub struct ExclusiveVersion {
    pub id: String,
    pub exclusive_id: String,
    pub codec: Option<String>,
    pub lossless: i64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub mime: String,
    pub filename: String,
    pub size: i64,
    pub chunks: String,
}

const COLUMNS: &str = "id, title, artist, artist_source, artist_source_id, year, kind, duration_seconds, mime, filename, size, chunks, codec, lossless, \
    bitrate, sample_rate, bit_depth, cover_chunks, cover_mime, persona, album, album_kind, track_number, release_order";

/// Valeur d'une colonne à modifier.
pub enum Val {
    Text(Option<String>),
    Int(Option<i64>),
}

pub async fn exclusive_get(db: &SqlitePool, id: &str) -> Result<Option<Exclusive>> {
    sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM exclusives WHERE id=?"))).bind(id).fetch_optional(db).await
}

/// Tous les exclus, ou ceux d'un artiste (par fiche, sinon par nom exact sans casse).
pub async fn exclusive_list(db: &SqlitePool, artist: Option<(&str, &str, &str)>) -> Result<Vec<Exclusive>> {
    match artist.filter(|(_, source_id, _)| !source_id.is_empty()) {
        Some((source, source_id, name)) => {
            sqlx::query_as(AssertSqlSafe(format!(
                "SELECT {COLUMNS} FROM exclusives WHERE (artist_source=? AND artist_source_id=?) \
                 OR (artist_source_id IS NULL AND artist=? COLLATE NOCASE) ORDER BY COALESCE(year,'') DESC, created_at DESC"
            )))
            .bind(source)
            .bind(source_id)
            .bind(name)
            .fetch_all(db)
            .await
        }
        None => sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM exclusives ORDER BY created_at DESC"))).fetch_all(db).await,
    }
}

/// Versions ajoutées, par exclu (ordre de création).
pub async fn exclusive_versions(db: &SqlitePool, id: Option<&str>) -> Result<HashMap<String, Vec<ExclusiveVersion>>> {
    let cols = "id, exclusive_id, codec, lossless, bitrate, sample_rate, bit_depth, mime, filename, size, chunks";
    let rows: Vec<ExclusiveVersion> = match id {
        Some(id) => sqlx::query_as(AssertSqlSafe(format!("SELECT {cols} FROM exclusive_versions WHERE exclusive_id=? ORDER BY created_at"))).bind(id).fetch_all(db).await?,
        None => sqlx::query_as(AssertSqlSafe(format!("SELECT {cols} FROM exclusive_versions ORDER BY created_at"))).fetch_all(db).await?,
    };
    let mut grouped: HashMap<String, Vec<ExclusiveVersion>> = HashMap::new();
    for r in rows {
        grouped.entry(r.exclusive_id.clone()).or_default().push(r);
    }
    Ok(grouped)
}

pub async fn persona_list(db: &SqlitePool, source: &str, source_id: &str) -> Result<Vec<String>> {
    sqlx::query_scalar("SELECT name FROM artist_personas WHERE source=? AND source_id=? ORDER BY position, name").bind(source).bind(source_id).fetch_all(db).await
}

/// Remplace les identités d'un artiste (l'ordre donné est celui de la page).
pub async fn persona_set(db: &SqlitePool, source: &str, source_id: &str, names: &[String]) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM artist_personas WHERE source=? AND source_id=?").bind(source).bind(source_id).execute(&mut *tx).await?;
    for (i, name) in names.iter().enumerate() {
        sqlx::query("INSERT INTO artist_personas (source, source_id, name, position) VALUES (?, ?, ?, ?)").bind(source).bind(source_id).bind(name).bind(i as i64).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// `fields` : colonnes autorisées uniquement (les noms viennent du code, jamais de la requête).
pub async fn exclusive_update(db: &SqlitePool, id: &str, fields: Vec<(&'static str, Val)>) -> Result<()> {
    if fields.is_empty() {
        return Ok(());
    }
    let sets: Vec<String> = fields.iter().map(|(k, _)| format!("{k}=?")).collect();
    let sql = format!("UPDATE exclusives SET {} WHERE id=?", sets.join(", "));
    let mut q = sqlx::query(AssertSqlSafe(sql));
    for (_, v) in fields {
        q = match v {
            Val::Text(t) => q.bind(t),
            Val::Int(n) => q.bind(n),
        };
    }
    q.bind(id).execute(db).await.map(|_| ())
}

pub async fn exclusive_add(db: &SqlitePool, r: &Exclusive) -> Result<()> {
    sqlx::query(
        "INSERT INTO exclusives (id, title, artist, artist_source, artist_source_id, year, kind, duration_seconds, mime, filename, size, chunks,
         codec, lossless, bitrate, sample_rate, bit_depth, cover_chunks, cover_mime, persona, album, album_kind, track_number, release_order)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&r.id)
    .bind(&r.title)
    .bind(&r.artist)
    .bind(&r.artist_source)
    .bind(&r.artist_source_id)
    .bind(&r.year)
    .bind(&r.kind)
    .bind(r.duration_seconds)
    .bind(&r.mime)
    .bind(&r.filename)
    .bind(r.size)
    .bind(&r.chunks)
    .bind(&r.codec)
    .bind(r.lossless)
    .bind(r.bitrate)
    .bind(r.sample_rate)
    .bind(r.bit_depth)
    .bind(&r.cover_chunks)
    .bind(&r.cover_mime)
    .bind(&r.persona)
    .bind(&r.album)
    .bind(&r.album_kind)
    .bind(r.track_number)
    .bind(r.release_order)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn exclusive_version_add(db: &SqlitePool, v: &ExclusiveVersion) -> Result<()> {
    sqlx::query("INSERT INTO exclusive_versions (id, exclusive_id, codec, lossless, bitrate, sample_rate, bit_depth, mime, filename, size, chunks) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&v.id)
        .bind(&v.exclusive_id)
        .bind(&v.codec)
        .bind(v.lossless)
        .bind(v.bitrate)
        .bind(v.sample_rate)
        .bind(v.bit_depth)
        .bind(&v.mime)
        .bind(&v.filename)
        .bind(v.size)
        .bind(&v.chunks)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn exclusive_version_delete(db: &SqlitePool, exclusive_id: &str, version_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM exclusive_versions WHERE id=? AND exclusive_id=?").bind(version_id).bind(exclusive_id).execute(db).await.map(|_| ())
}

pub async fn exclusive_delete(db: &SqlitePool, id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM exclusive_versions WHERE exclusive_id=?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM exclusives WHERE id=?").bind(id).execute(&mut *tx).await?;
    // Plus de fichier à lire : il sort aussi des playlists, comme un envoi supprimé.
    sqlx::query("DELETE FROM playlist_tracks WHERE source='exclusive' AND source_id=?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM library WHERE kind='track' AND source='exclusive' AND source_id=?").bind(id).execute(&mut *tx).await?;
    tx.commit().await
}
