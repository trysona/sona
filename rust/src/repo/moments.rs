//! Moments sur la timeline d'un titre (`track_moments`).

use sqlx::SqlitePool;

use super::{Result, now};

#[derive(sqlx::FromRow)]
pub struct Moment {
    pub id: i64,
    pub user_id: i64,
    pub position: f64,
    pub emoji: String,
    pub text: Option<String>,
}

pub async fn moment_add(db: &SqlitePool, user_id: i64, source: &str, source_id: &str, position: f64, emoji: &str, text: Option<&str>) -> Result<i64> {
    let r = sqlx::query("INSERT INTO track_moments (user_id, source, source_id, position, emoji, text, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(user_id)
        .bind(source)
        .bind(source_id)
        .bind(position)
        .bind(emoji)
        .bind(text)
        .bind(now())
        .execute(db)
        .await?;
    Ok(r.last_insert_rowid())
}

pub async fn moments_for(db: &SqlitePool, source: &str, source_id: &str, user_ids: &[i64]) -> Result<Vec<Moment>> {
    if user_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = sqlx::QueryBuilder::new("SELECT id, user_id, position, emoji, text FROM track_moments WHERE source=");
    qb.push_bind(source).push(" AND source_id=").push_bind(source_id).push(" AND user_id IN (");
    let mut ids = qb.separated(", ");
    for id in user_ids {
        ids.push_bind(*id);
    }
    qb.push(") ORDER BY position");
    qb.build_query_as().fetch_all(db).await
}

pub async fn moment_delete(db: &SqlitePool, user_id: i64, moment_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM track_moments WHERE id=? AND user_id=?").bind(moment_id).bind(user_id).execute(db).await?;
    Ok(())
}
