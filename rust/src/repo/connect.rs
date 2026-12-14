//! Appareils enregistrés de Sona Connect (`connect_saved`).

use sqlx::SqlitePool;

use super::{Result, now};

#[derive(sqlx::FromRow, Clone, Debug)]
pub struct SavedDevice {
    pub device_id: String,
    pub name: String,
    pub kind: String,
    pub saved_at: String,
    pub label: Option<String>,
}

pub async fn connect_saved(db: &SqlitePool, user_id: i64) -> Result<Vec<SavedDevice>> {
    sqlx::query_as("SELECT device_id, name, kind, saved_at, label FROM connect_saved WHERE user_id=? AND hidden=0 ORDER BY saved_at").bind(user_id).fetch_all(db).await
}

pub async fn connect_save(db: &SqlitePool, user_id: i64, device_id: &str, name: &str, kind: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO connect_saved (user_id, device_id, name, kind, saved_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (user_id, device_id) DO UPDATE SET name=excluded.name, kind=excluded.kind, hidden=0",
    )
    .bind(user_id)
    .bind(device_id)
    .bind(name)
    .bind(kind)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

/// Enregistre un appareil s'il ne l'est pas déjà — jamais un appareil oublié.
pub async fn connect_autosave(db: &SqlitePool, user_id: i64, device_id: &str, name: &str, kind: &str) -> Result<()> {
    sqlx::query(
        // 20 au plus, comme à la main : les réinstallations n'empilent pas les appareils sans fin.
        "INSERT INTO connect_saved (user_id, device_id, name, kind, saved_at) SELECT ?1, ?2, ?3, ?4, ?5
         WHERE (SELECT COUNT(*) FROM connect_saved WHERE user_id=?1 AND hidden=0) < 20
            OR EXISTS (SELECT 1 FROM connect_saved WHERE user_id=?1 AND device_id=?2)
         ON CONFLICT (user_id, device_id) DO UPDATE SET name=excluded.name",
    )
    .bind(user_id)
    .bind(device_id)
    .bind(name)
    .bind(kind)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

pub async fn connect_rename(db: &SqlitePool, user_id: i64, device_id: &str, label: Option<&str>) -> Result<bool> {
    Ok(sqlx::query("UPDATE connect_saved SET label=? WHERE user_id=? AND device_id=? AND hidden=0").bind(label).bind(user_id).bind(device_id).execute(db).await?.rows_affected() > 0)
}

pub async fn connect_forget(db: &SqlitePool, user_id: i64, device_id: &str) -> Result<()> {
    sqlx::query("UPDATE connect_saved SET hidden=1, label=NULL WHERE user_id=? AND device_id=?").bind(user_id).bind(device_id).execute(db).await?;
    Ok(())
}
