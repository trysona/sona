//! Écrans TV associés (`tv_screens`).

use sqlx::SqlitePool;

use super::{Result, now};

/// (identifiant, nom, date d'association), le plus récent d'abord.
pub async fn tv_screens(db: &SqlitePool, user_id: i64) -> Result<Vec<(String, String, String)>> {
    sqlx::query_as("SELECT screen_id, name, linked_at FROM tv_screens WHERE user_id=? ORDER BY linked_at DESC").bind(user_id).fetch_all(db).await
}

pub async fn tv_screen_token(db: &SqlitePool, user_id: i64, screen_id: &str) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT lounge_token FROM tv_screens WHERE user_id=? AND screen_id=?").bind(user_id).bind(screen_id).fetch_optional(db).await
}

pub async fn tv_screen_add(db: &SqlitePool, user_id: i64, screen_id: &str, name: &str, token: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO tv_screens (user_id, screen_id, name, lounge_token, linked_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(user_id, screen_id) DO UPDATE SET name=excluded.name, lounge_token=excluded.lounge_token, linked_at=excluded.linked_at",
    )
    .bind(user_id)
    .bind(screen_id)
    .bind(name)
    .bind(token)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

pub async fn tv_screen_set_token(db: &SqlitePool, user_id: i64, screen_id: &str, token: &str) -> Result<()> {
    sqlx::query("UPDATE tv_screens SET lounge_token=? WHERE user_id=? AND screen_id=?").bind(token).bind(user_id).bind(screen_id).execute(db).await?;
    Ok(())
}

pub async fn tv_screen_remove(db: &SqlitePool, user_id: i64, screen_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM tv_screens WHERE user_id=? AND screen_id=?").bind(user_id).bind(screen_id).execute(db).await?;
    Ok(())
}
