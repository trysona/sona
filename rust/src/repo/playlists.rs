//! Playlists de l'app (`playlists`, `playlist_tracks`). L'import (rapport,
//! resynchronisation) reste à Python jusqu'à la phase 5.

use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, SqlitePool};

use super::{Result, now};
use crate::models::Track;

pub const PLAYLIST_VISIBILITIES: [&str; 3] = ["private", "friends", "collaborative"];

#[derive(sqlx::FromRow)]
pub struct Playlist {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub origin: Option<String>,
    pub origin_url: Option<String>,
    pub import_status: String,
    pub import_total: Option<i64>,
    pub import_done: i64,
    pub import_missing: i64,
    pub import_error: Option<String>,
    pub visibility: String,
    pub updated_at: String,
    pub import_uncertain: i64,
    pub import_added: i64,
    pub synced_at: Option<String>,
    /// Image choisie par la personne : fiche JSON écrite par Python (`services/playlist_covers`).
    pub custom_cover: Option<String>,
    #[sqlx(skip)]
    pub track_count: i64,
    #[sqlx(skip)]
    pub duration_seconds: i64,
    #[sqlx(skip)]
    pub covers: Vec<String>,
}

const COLUMNS: &str = "id, user_id, name, description, cover_url, origin, origin_url, import_status, \
    import_total, import_done, import_missing, import_error, visibility, updated_at, \
    import_uncertain, import_added, synced_at, custom_cover";

/// Nombre, durée et pochettes (4 distinctes parmi les 12 premières) des morceaux.
async fn extras(db: &SqlitePool, mut p: Playlist) -> Result<Playlist> {
    (p.track_count, p.duration_seconds) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(duration_seconds), 0) FROM playlist_tracks WHERE playlist_id=?",
    )
    .bind(p.id)
    .fetch_one(db)
    .await?;
    let covers: Vec<String> = sqlx::query_scalar(
        "SELECT cover_url FROM playlist_tracks WHERE playlist_id=? AND cover_url IS NOT NULL
         ORDER BY position LIMIT 12",
    )
    .bind(p.id)
    .fetch_all(db)
    .await?;
    for c in covers {
        if !p.covers.contains(&c) {
            p.covers.push(c);
        }
    }
    p.covers.truncate(4);
    Ok(p)
}

async fn one(db: &SqlitePool, row: Option<Playlist>) -> Result<Option<Playlist>> {
    match row {
        Some(p) => Ok(Some(extras(db, p).await?)),
        None => Ok(None),
    }
}

pub async fn playlist_get(db: &SqlitePool, user_id: i64, id: i64) -> Result<Option<Playlist>> {
    let row = sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM playlists WHERE id=? AND user_id=?")))
        .bind(id)
        .bind(user_id)
        .fetch_optional(db)
        .await?;
    one(db, row).await
}

/// Quel que soit le propriétaire : les droits sont vérifiés par l'appelant.
pub async fn playlist_by_id(db: &SqlitePool, id: i64) -> Result<Option<Playlist>> {
    let row = sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM playlists WHERE id=?")))
        .bind(id)
        .fetch_optional(db)
        .await?;
    one(db, row).await
}

/// Playlists du compte, plus celles que les autres ont ouvertes « à plusieurs ».
pub async fn playlist_list_with_collaborative(db: &SqlitePool, user_id: i64) -> Result<Vec<Playlist>> {
    let rows: Vec<Playlist> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM playlists WHERE user_id=? OR visibility='collaborative' ORDER BY updated_at DESC"
    )))
    .bind(user_id)
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for p in rows {
        out.push(extras(db, p).await?);
    }
    Ok(out)
}

pub async fn playlist_create(db: &SqlitePool, user_id: i64, name: &str, description: Option<&str>) -> Result<i64> {
    let now = now();
    let r = sqlx::query(
        "INSERT INTO playlists (user_id, name, description, origin, origin_url, import_status, created_at, updated_at)
         VALUES (?, ?, ?, NULL, NULL, 'done', ?, ?)",
    )
    .bind(user_id)
    .bind(name)
    .bind(description)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await?;
    Ok(r.last_insert_rowid())
}

/// Champs de `PATCH` : `None` = non fourni ; `description` peut être remise à vide.
pub struct PlaylistPatch {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub visibility: Option<String>,
}

pub async fn playlist_update(db: &SqlitePool, id: i64, patch: PlaylistPatch) -> Result<()> {
    let mut qb = sqlx::QueryBuilder::new("UPDATE playlists SET ");
    let mut set = qb.separated(", ");
    if let Some(name) = patch.name {
        set.push("name = ").push_bind_unseparated(name);
    }
    if let Some(description) = patch.description {
        set.push("description = ").push_bind_unseparated(description);
    }
    if let Some(visibility) = patch.visibility {
        set.push("visibility = ").push_bind_unseparated(visibility);
    }
    set.push("updated_at = ").push_bind_unseparated(now());
    qb.push(" WHERE id = ").push_bind(id);
    qb.build().execute(db).await?;
    Ok(())
}

/// Fiches des images choisies par ce compte, à effacer avec lui.
pub async fn custom_covers(db: &SqlitePool, user_id: i64) -> Result<Vec<String>> {
    sqlx::query_scalar("SELECT custom_cover FROM playlists WHERE user_id=? AND custom_cover IS NOT NULL").bind(user_id).fetch_all(db).await
}

pub async fn playlist_delete(db: &SqlitePool, user_id: i64, id: i64) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM playlist_tracks WHERE playlist_id IN (SELECT id FROM playlists WHERE id=? AND user_id=?)")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let gone = sqlx::query("DELETE FROM playlists WHERE id=? AND user_id=?").bind(id).bind(user_id).execute(&mut *tx).await?;
    if gone.rows_affected() > 0 {
        sqlx::query("UPDATE share_links SET revoked=1 WHERE kind='playlist' AND ref=?").bind(id.to_string()).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// Une entrée : le morceau recopié tel quel (ni BPM, ni artistes détaillés).
#[derive(Serialize)]
pub struct PlaylistEntry {
    pub entry_id: i64,
    pub track: Track,
}

#[derive(sqlx::FromRow)]
struct EntryRow {
    entry_id: i64,
    source: String,
    source_id: String,
    title: String,
    artist: String,
    album: Option<String>,
    year: Option<String>,
    duration_seconds: Option<i64>,
    cover_url: Option<String>,
    artist_source_id: Option<String>,
    album_source_id: Option<String>,
}

pub async fn playlist_tracks(db: &SqlitePool, playlist_id: i64) -> Result<Vec<PlaylistEntry>> {
    let rows: Vec<EntryRow> = sqlx::query_as(
        "SELECT id AS entry_id, source, source_id, title, artist, album, year, duration_seconds, cover_url,
                artist_source_id, album_source_id
         FROM playlist_tracks WHERE playlist_id=? ORDER BY position, id",
    )
    .bind(playlist_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| PlaylistEntry {
            entry_id: r.entry_id,
            track: Track { release_date: None, released: true,
                source: r.source,
                source_id: r.source_id,
                title: r.title,
                artist: r.artist,
                album: r.album,
                year: r.year,
                duration_seconds: r.duration_seconds,
                cover_url: r.cover_url,
                artist_source_id: r.artist_source_id,
                album_source_id: r.album_source_id,
                bpm: None,
                disc_number: None,
                track_number: None,
                artists: Vec::new(),
            },
        })
        .collect())
}

/// Morceau reçu de l'app : mêmes champs que `Track` ; ce qu'une playlist ne garde pas est ignoré.
#[derive(Deserialize)]
pub struct TrackIn {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<String>,
    pub duration_seconds: Option<i64>,
    pub cover_url: Option<String>,
    pub artist_source_id: Option<String>,
    pub album_source_id: Option<String>,
}

/// Ajoute à la fin, dans l'ordre donné.
pub async fn playlist_add_tracks(db: &SqlitePool, playlist_id: i64, tracks: &[TrackIn]) -> Result<()> {
    if tracks.is_empty() {
        return Ok(());
    }
    let mut tx = crate::db::write(db).await?;
    let last: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) FROM playlist_tracks WHERE playlist_id=?")
        .bind(playlist_id)
        .fetch_one(&mut *tx)
        .await?;
    let now = now();
    for (i, t) in tracks.iter().enumerate() {
        sqlx::query(
            "INSERT INTO playlist_tracks (playlist_id, position, source, source_id, title, artist, album,
                 year, duration_seconds, cover_url, artist_source_id, album_source_id, added_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(playlist_id)
        .bind(last + 1 + i as i64)
        .bind(&t.source)
        .bind(&t.source_id)
        .bind(&t.title)
        .bind(&t.artist)
        .bind(&t.album)
        .bind(&t.year)
        .bind(t.duration_seconds)
        .bind(&t.cover_url)
        .bind(&t.artist_source_id)
        .bind(&t.album_source_id)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE playlists SET updated_at=? WHERE id=?").bind(&now).bind(playlist_id).execute(&mut *tx).await?;
    tx.commit().await
}

pub async fn playlist_remove_entry(db: &SqlitePool, playlist_id: i64, entry_id: i64) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM playlist_tracks WHERE playlist_id=? AND id=?")
        .bind(playlist_id)
        .bind(entry_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE playlists SET updated_at=? WHERE id=?").bind(now()).bind(playlist_id).execute(&mut *tx).await?;
    tx.commit().await
}

/// `entry_ids` d'abord, dans cet ordre (doublons et inconnus écartés) ; les
/// entrées absentes de la liste gardent leur ordre, à la suite.
pub async fn playlist_reorder(db: &SqlitePool, playlist_id: i64, entry_ids: &[i64]) -> Result<()> {
    let current: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM playlist_tracks WHERE playlist_id=? ORDER BY position, id")
            .bind(playlist_id)
            .fetch_all(db)
            .await?;
    let mut ordered: Vec<i64> = Vec::with_capacity(current.len());
    for e in entry_ids {
        if current.contains(e) && !ordered.contains(e) {
            ordered.push(*e);
        }
    }
    let rest: Vec<i64> = current.iter().copied().filter(|e| !ordered.contains(e)).collect();
    ordered.extend(rest);

    let mut tx = db.begin().await?;
    for (i, e) in ordered.iter().enumerate() {
        sqlx::query("UPDATE playlist_tracks SET position=? WHERE id=? AND playlist_id=?")
            .bind(i as i64)
            .bind(e)
            .bind(playlist_id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE playlists SET updated_at=? WHERE id=?").bind(now()).bind(playlist_id).execute(&mut *tx).await?;
    tx.commit().await
}

/// Playlists qu'un compte a ouvertes à ses amis ou « à plusieurs ».
pub async fn playlists_shared_by(db: &SqlitePool, user_id: i64) -> Result<Vec<Playlist>> {
    let rows: Vec<Playlist> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM playlists WHERE user_id=? AND visibility IN ('friends', 'collaborative') ORDER BY updated_at DESC"
    )))
    .bind(user_id)
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for p in rows {
        out.push(extras(db, p).await?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ajouts_simultanes_sans_verrou_ni_doublon_de_position() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        // Sans synchronisation disque : sur un disque lent (WSL, CI), vingt écritures dépasseraient les 5 s d'attente.
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(&path).create_if_missing(true).busy_timeout(std::time::Duration::from_secs(5))
            .synchronous(sqlx::sqlite::SqliteSynchronous::Off);
        let db = SqlitePool::connect_with(options).await.unwrap();
        sqlx::raw_sql(
            "CREATE TABLE playlists (id INTEGER PRIMARY KEY, updated_at TEXT);
             CREATE TABLE playlist_tracks (id INTEGER PRIMARY KEY, playlist_id, position, source, source_id, title, artist, album,
                 year, duration_seconds, cover_url, artist_source_id, album_source_id, added_at);",
        )
        .execute(&db)
        .await
        .unwrap();
        let one = || TrackIn { source: "d".into(), source_id: "1".into(), title: "t".into(), artist: "a".into(), album: None, year: None,
            duration_seconds: None, cover_url: None, artist_source_id: None, album_source_id: None };
        let jobs: Vec<_> = (0..20).map(|_| { let db = db.clone(); let t = one(); tokio::spawn(async move { playlist_add_tracks(&db, 1, &[t]).await }) }).collect();
        for job in jobs {
            job.await.unwrap().unwrap();
        }
        let positions: i64 = sqlx::query_scalar("SELECT COUNT(DISTINCT position) FROM playlist_tracks").fetch_one(&db).await.unwrap();
        assert_eq!(positions, 20);
    }
}
