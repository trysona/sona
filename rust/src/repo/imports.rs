//! Import de playlists : playlist « en cours », rapport titre par titre (`playlist_import_items`), corrections
//! (`app/db/repository.py`).

use sqlx::{AssertSqlSafe, Row, SqlitePool, sqlite::SqliteRow};

use super::{Result, Val, now};
use crate::models::TrackInfo;

/// Un titre de la playlist d'origine et ce que l'import en a fait.
#[derive(Clone)]
pub struct ImportItem {
    pub id: Option<i64>,
    #[allow(dead_code)]
    pub playlist_id: i64,
    pub position: i64,
    pub origin_key: String,
    pub original: TrackInfo,
    /// `found` (retenu sans doute), `uncertain` (à vérifier) ou `missing` (introuvable, ou retiré à la main).
    pub status: String,
    pub reason: Option<String>,
    pub matched: Option<TrackInfo>,
    pub entry_id: Option<i64>,
    pub fixed: bool,
}

/// Même texte que `json.dumps(asdict(track), ensure_ascii=False)` à l'espacement près (les deux relisent l'un l'autre).
fn to_json(t: &TrackInfo) -> String {
    serde_json::to_string(t).expect("fiche sérialisable")
}

fn from_row(r: &SqliteRow) -> Result<ImportItem> {
    let track = |raw: String| serde_json::from_str::<TrackInfo>(&raw).map_err(|e| sqlx::Error::Decode(Box::new(e)));
    Ok(ImportItem {
        id: Some(r.try_get("id")?),
        playlist_id: r.try_get("playlist_id")?,
        position: r.try_get("position")?,
        origin_key: r.try_get("origin_key")?,
        original: track(r.try_get("original")?)?,
        status: r.try_get("status")?,
        reason: r.try_get("reason")?,
        matched: r.try_get::<Option<String>, _>("matched")?.map(track).transpose()?,
        entry_id: r.try_get("entry_id")?,
        fixed: r.try_get::<i64, _>("fixed")? != 0,
    })
}

/// Playlist créée par un import (nom provisoire, origine, état « importing »).
pub async fn playlist_create_import(db: &SqlitePool, user_id: i64, name: &str, origin: &str, origin_url: Option<&str>) -> Result<i64> {
    let now = now();
    let r = sqlx::query(
        "INSERT INTO playlists (user_id, name, description, origin, origin_url, import_status, created_at, updated_at)
         VALUES (?, ?, NULL, ?, ?, 'importing', ?, ?)",
    )
    .bind(user_id)
    .bind(name)
    .bind(origin)
    .bind(origin_url)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await?;
    Ok(r.last_insert_rowid())
}

/// Colonnes d'import et de description (noms du code, jamais de la requête) ; met aussi à jour `updated_at`.
pub async fn playlist_update_fields(db: &SqlitePool, id: i64, mut fields: Vec<(&'static str, Val)>) -> Result<()> {
    fields.push(("updated_at", Val::Text(Some(now()))));
    let sets: Vec<String> = fields.iter().map(|(k, _)| format!("{k}=?")).collect();
    let mut q = sqlx::query(AssertSqlSafe(format!("UPDATE playlists SET {} WHERE id=?", sets.join(", "))));
    for (_, v) in fields {
        q = match v {
            Val::Text(t) => q.bind(t),
            Val::Int(n) => q.bind(n),
        };
    }
    q.bind(id).execute(db).await.map(|_| ())
}

pub async fn playlist_clear_tracks(db: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM playlist_tracks WHERE playlist_id=?").bind(id).execute(db).await.map(|_| ())
}

/// Ajoute à la fin, dans l'ordre donné ; renvoie les identifiants des entrées créées.
pub async fn playlist_add_infos(db: &SqlitePool, playlist_id: i64, tracks: &[TrackInfo]) -> Result<Vec<i64>> {
    if tracks.is_empty() {
        return Ok(Vec::new());
    }
    let mut tx = crate::db::write(db).await?;
    let last: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) FROM playlist_tracks WHERE playlist_id=?").bind(playlist_id).fetch_one(&mut *tx).await?;
    let now = now();
    let mut ids = Vec::with_capacity(tracks.len());
    for (i, t) in tracks.iter().enumerate() {
        let r = sqlx::query(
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
        ids.push(r.last_insert_rowid());
    }
    sqlx::query("UPDATE playlists SET updated_at=? WHERE id=?").bind(&now).bind(playlist_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(ids)
}

/// Remplace le morceau d'une entrée, à la même place. Faux si l'entrée n'existe plus.
pub async fn playlist_replace_entry(db: &SqlitePool, playlist_id: i64, entry_id: i64, t: &TrackInfo) -> Result<bool> {
    let mut tx = db.begin().await?;
    let r = sqlx::query(
        "UPDATE playlist_tracks SET source=?, source_id=?, title=?, artist=?, album=?, year=?,
         duration_seconds=?, cover_url=?, artist_source_id=?, album_source_id=? WHERE playlist_id=? AND id=?",
    )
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
    .bind(playlist_id)
    .bind(entry_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE playlists SET updated_at=? WHERE id=?").bind(now()).bind(playlist_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(r.rows_affected() > 0)
}

pub async fn import_items_add(db: &SqlitePool, playlist_id: i64, items: &[ImportItem]) -> Result<()> {
    let mut tx = db.begin().await?;
    let now = now();
    for item in items {
        sqlx::query(
            "INSERT INTO playlist_import_items
             (playlist_id, position, origin_key, original, status, reason, matched, entry_id, fixed, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(playlist_id)
        .bind(item.position)
        .bind(&item.origin_key)
        .bind(to_json(&item.original))
        .bind(&item.status)
        .bind(&item.reason)
        .bind(item.matched.as_ref().map(to_json))
        .bind(item.entry_id)
        .bind(i64::from(item.fixed))
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub async fn import_items(db: &SqlitePool, playlist_id: i64, status: Option<&str>) -> Result<Vec<ImportItem>> {
    let rows = match status.filter(|s| !s.is_empty()) {
        Some(s) => sqlx::query("SELECT * FROM playlist_import_items WHERE playlist_id=? AND status=? ORDER BY position, id").bind(playlist_id).bind(s).fetch_all(db).await?,
        None => sqlx::query("SELECT * FROM playlist_import_items WHERE playlist_id=? ORDER BY position, id").bind(playlist_id).fetch_all(db).await?,
    };
    rows.iter().map(from_row).collect()
}

pub async fn import_item(db: &SqlitePool, playlist_id: i64, item_id: i64) -> Result<Option<ImportItem>> {
    let row = sqlx::query("SELECT * FROM playlist_import_items WHERE playlist_id=? AND id=?").bind(playlist_id).bind(item_id).fetch_optional(db).await?;
    row.as_ref().map(from_row).transpose()
}

pub async fn import_item_update(db: &SqlitePool, item_id: i64, status: &str, reason: Option<&str>, matched: Option<&TrackInfo>, entry_id: Option<i64>, fixed: bool) -> Result<()> {
    sqlx::query("UPDATE playlist_import_items SET status=?, reason=?, matched=?, entry_id=?, fixed=?, updated_at=? WHERE id=?")
        .bind(status)
        .bind(reason)
        .bind(matched.map(to_json))
        .bind(entry_id)
        .bind(i64::from(fixed))
        .bind(now())
        .bind(item_id)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn import_counts(db: &SqlitePool, playlist_id: i64) -> Result<std::collections::HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as("SELECT status, COUNT(*) FROM playlist_import_items WHERE playlist_id=? GROUP BY status").bind(playlist_id).fetch_all(db).await?;
    Ok(rows.into_iter().collect())
}

/// Playlists importées depuis un lien, pas resynchronisées depuis `synced_before` (ni en cours d'import) : (id, nom, lien d'origine).
pub async fn playlists_to_sync(db: &SqlitePool, synced_before: &str) -> Result<Vec<(i64, String, String)>> {
    sqlx::query_as(
        "SELECT id, name, origin_url FROM playlists WHERE origin_url IS NOT NULL AND import_status != 'importing'
         AND COALESCE(synced_at, created_at) < ? ORDER BY COALESCE(synced_at, created_at)",
    )
    .bind(synced_before)
    .fetch_all(db)
    .await
}

/// Au démarrage : un import resté « en cours » a été coupé par un redémarrage du serveur, il ne reprendra pas.
/// Les playlists neuves qu'un import raté a laissées vides sont retirées.
pub async fn playlists_fail_interrupted_imports(db: &SqlitePool) -> Result<()> {
    sqlx::query("UPDATE playlists SET import_status='failed', import_error='Import interrompu (redémarrage du serveur) : relance-le.' WHERE import_status='importing'").execute(db).await?;
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM playlists WHERE import_status='failed'").fetch_all(db).await?;
    for id in ids {
        playlist_delete_if_empty(db, id).await?;
    }
    Ok(())
}

/// Retire une playlist dont l'import n'a jamais abouti et n'a rien donné ; `false` si elle est gardée.
pub async fn playlist_delete_if_empty(db: &SqlitePool, id: i64) -> Result<bool> {
    let gone = sqlx::query(
        "DELETE FROM playlists WHERE id=? AND import_status IN ('importing', 'failed') AND synced_at IS NULL
         AND NOT EXISTS (SELECT 1 FROM playlist_tracks t WHERE t.playlist_id=playlists.id)
         AND NOT EXISTS (SELECT 1 FROM playlist_import_items i WHERE i.playlist_id=playlists.id)",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(gone.rows_affected() > 0)
}
