//! Fichiers envoyés (« Mes fichiers »), export et suppression des données d'une personne, rattachement d'un ancien compte.

use sqlx::{AssertSqlSafe, SqlitePool};

use super::{Result, now};

/// Tables portant les données d'une personne (`_USER_TABLES`).
const USER_TABLES: [&str; 11] = ["uploads", "users", "library", "history", "plays", "playlists", "track_moments", "tv_screens", "public_links", "connect_saved", "share_links"];

#[derive(sqlx::FromRow, Clone)]
pub struct Upload {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_seconds: i64,
    pub mime: String,
    pub size: i64,
    pub path: String,
    pub chunks: Option<String>,
}

const COLUMNS: &str = "id, title, artist, album, duration_seconds, mime, size, path, chunks";

pub async fn upload_usage(db: &SqlitePool, user_id: i64) -> Result<(i64, i64)> {
    sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(size), 0) FROM uploads WHERE user_id=?").bind(user_id).fetch_one(db).await
}

/// Enregistre le fichier si la place le permet (vérification et écriture en une instruction).
pub async fn upload_add(db: &SqlitePool, user_id: i64, u: &Upload, max_files: i64, max_bytes: i64) -> Result<bool> {
    let done = sqlx::query(
        "INSERT INTO uploads (id, user_id, title, artist, album, duration_seconds, mime, size, path, chunks, created_at)
         SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
         WHERE (SELECT COUNT(*) FROM uploads WHERE user_id=?) < ? AND (SELECT COALESCE(SUM(size), 0) FROM uploads WHERE user_id=?) + ? <= ?",
    )
    .bind(&u.id)
    .bind(user_id)
    .bind(&u.title)
    .bind(&u.artist)
    .bind(&u.album)
    .bind(u.duration_seconds)
    .bind(&u.mime)
    .bind(u.size)
    .bind(&u.path)
    .bind(&u.chunks)
    .bind(now())
    .bind(user_id)
    .bind(max_files)
    .bind(user_id)
    .bind(u.size)
    .bind(max_bytes)
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}

pub async fn upload_list(db: &SqlitePool, user_id: i64) -> Result<Vec<Upload>> {
    sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM uploads WHERE user_id=? ORDER BY created_at DESC, rowid DESC"))).bind(user_id).fetch_all(db).await
}

/// Retire le fichier, ses favoris et ses places dans les playlists ; rend sa fiche.
pub async fn upload_delete(db: &SqlitePool, user_id: i64, id: &str) -> Result<Option<Upload>> {
    let row: Option<Upload> = sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM uploads WHERE id=? AND user_id=?"))).bind(id).bind(user_id).fetch_optional(db).await?;
    if row.is_some() {
        let mut tx = db.begin().await?;
        sqlx::query("DELETE FROM library WHERE source='upload' AND source_id=?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM playlist_tracks WHERE source='upload' AND source_id=?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM uploads WHERE id=?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    Ok(row)
}

/// Les lignes d'une requête en JSON, sans les colonnes secrètes : la base construit elle-même les objets.
async fn rows_as_json(db: &SqlitePool, table: &str, hidden: &[&str], filter: &str, user_id: i64) -> Result<serde_json::Value> {
    let columns: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!("SELECT name FROM pragma_table_info('{table}') ORDER BY cid"))).fetch_all(db).await?;
    let pairs = columns.iter().filter(|c| !hidden.contains(&c.as_str())).map(|c| format!("'{c}', t.\"{c}\"")).collect::<Vec<_>>().join(", ");
    let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!("SELECT json_object({pairs}) FROM {table} t {filter}"))).bind(user_id).fetch_all(db).await?;
    Ok(rows.iter().filter_map(|r| serde_json::from_str::<serde_json::Value>(r).ok()).collect())
}

/// Toutes les données musicales de la personne, sans jetons ni clés.
pub async fn export_user_data(db: &SqlitePool, user_id: i64) -> Result<serde_json::Value> {
    let mut out = serde_json::Map::new();
    for table in USER_TABLES {
        let hidden: &[&str] = match table {
            "tv_screens" => &["lounge_token"],
            "uploads" => &["path", "chunks"],
            _ => &[],
        };
        out.insert(table.into(), rows_as_json(db, table, hidden, "WHERE t.user_id=?", user_id).await?);
    }
    let filter = "JOIN playlists p ON p.id = t.playlist_id WHERE p.user_id=? ORDER BY t.playlist_id, t.position";
    out.insert("playlist_tracks".into(), rows_as_json(db, "playlist_tracks", &[], filter, user_id).await?);
    Ok(out.into())
}

/// Supprime TOUT ce que le serveur musique garde sur la personne (le compte lui-même compris).
pub async fn delete_user_data(db: &SqlitePool, user_id: i64) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM sosie_matches WHERE user_id=? OR match_user_id=?").bind(user_id).bind(user_id).execute(&mut *tx).await?;
    for sql in [
        "DELETE FROM playlist_import_items WHERE playlist_id IN (SELECT id FROM playlists WHERE user_id=?)",
        "DELETE FROM playlist_tracks WHERE playlist_id IN (SELECT id FROM playlists WHERE user_id=?)",
    ] {
        sqlx::query(sql).bind(user_id).execute(&mut *tx).await?;
    }
    for table in USER_TABLES {
        sqlx::query(AssertSqlSafe(format!("DELETE FROM {table} WHERE user_id=?"))).bind(user_id).execute(&mut *tx).await?;
    }
    for sql in [
        "DELETE FROM app_sessions WHERE account_id IN (SELECT id FROM app_accounts WHERE user_id=?)",
        "DELETE FROM supabase_links WHERE account_id IN (SELECT id FROM app_accounts WHERE user_id=?)",
        "DELETE FROM app_accounts WHERE user_id=?",
    ] {
        sqlx::query(sql).bind(user_id).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// Rattache un compte Supabase à un ancien compte (et à toutes ses données). Ce qui a été fait avec le compte provisoire créé à la
/// première requête passe sur l'ancien, puis le provisoire est supprimé.
pub async fn relink_uid(db: &SqlitePool, uid: &str, account_id: i64) -> Result<()> {
    let mut tx = crate::db::write(db).await?;
    let previous: Option<i64> = sqlx::query_scalar("SELECT account_id FROM supabase_links WHERE uid=?").bind(uid).fetch_optional(&mut *tx).await?;
    sqlx::query("DELETE FROM supabase_links WHERE uid=?").bind(uid).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO supabase_links (uid, account_id, created_at) VALUES (?, ?, ?)").bind(uid).bind(account_id).bind(now()).execute(&mut *tx).await?;
    if let Some(previous) = previous.filter(|p| *p != account_id) {
        let old: Option<i64> = sqlx::query_scalar("SELECT user_id FROM app_accounts WHERE id=? AND lastfm_username LIKE 'sb:%'").bind(previous).fetch_optional(&mut *tx).await?;
        let kept: Option<i64> = sqlx::query_scalar("SELECT user_id FROM app_accounts WHERE id=?").bind(account_id).fetch_optional(&mut *tx).await?;
        if let (Some(old), Some(kept)) = (old, kept) {
            for table in USER_TABLES {
                // En cas de doublon (même favori des deux côtés), celui de l'ancien compte reste.
                sqlx::query(AssertSqlSafe(format!("UPDATE OR IGNORE {table} SET user_id=? WHERE user_id=?"))).bind(kept).bind(old).execute(&mut *tx).await?;
                sqlx::query(AssertSqlSafe(format!("DELETE FROM {table} WHERE user_id=?"))).bind(old).execute(&mut *tx).await?;
            }
        }
        sqlx::query("DELETE FROM app_accounts WHERE id=? AND lastfm_username LIKE 'sb:%'").bind(previous).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM app_sessions WHERE account_id=?").bind(previous).execute(&mut *tx).await?;
    }
    tx.commit().await
}
