//! Liens de partage (`share_links`).

use sqlx::SqlitePool;

use super::{Result, now};

#[derive(sqlx::FromRow, Clone)]
pub struct ShareLink {
    pub token: String,
    pub user_id: i64,
    pub kind: String,
    pub source: String,
    #[sqlx(rename = "ref")]
    pub ref_: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub cover_url: Option<String>,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub revoked: i64,
    pub views: i64,
}

impl ShareLink {
    /// Ni révoqué ni expiré.
    pub fn active(&self) -> bool {
        self.revoked == 0 && self.expires_at.as_deref().is_none_or(|e| e > now().as_str())
    }
}

const COLUMNS: &str = "token, user_id, kind, source, ref, title, subtitle, cover_url, created_at, expires_at, revoked, views";

pub async fn share_create(db: &SqlitePool, l: &ShareLink) -> Result<()> {
    sqlx::query(
        "INSERT INTO share_links (token, user_id, kind, source, ref, title, subtitle, cover_url, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&l.token)
    .bind(l.user_id)
    .bind(&l.kind)
    .bind(&l.source)
    .bind(&l.ref_)
    .bind(&l.title)
    .bind(&l.subtitle)
    .bind(&l.cover_url)
    .bind(&l.created_at)
    .bind(&l.expires_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Lien, même révoqué ou expiré (l'appelant décide).
pub async fn share_get(db: &SqlitePool, token: &str) -> Result<Option<ShareLink>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM share_links WHERE token=?"))).bind(token).fetch_optional(db).await
}

pub async fn share_list(db: &SqlitePool, user_id: i64) -> Result<Vec<ShareLink>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM share_links WHERE user_id=? AND revoked=0 ORDER BY created_at DESC")))
        .bind(user_id)
        .fetch_all(db)
        .await
}

/// Lien sans expiration déjà créé pour ce contenu : on le redonne plutôt que d'en multiplier.
pub async fn share_find_active(db: &SqlitePool, user_id: i64, kind: &str, source: &str, ref_: &str) -> Result<Option<ShareLink>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM share_links WHERE user_id=? AND kind=? AND source=? AND ref=?
         AND revoked=0 AND expires_at IS NULL ORDER BY created_at DESC LIMIT 1"
    )))
    .bind(user_id)
    .bind(kind)
    .bind(source)
    .bind(ref_)
    .fetch_optional(db)
    .await
}

/// Une vue de plus (page publique).
pub async fn share_viewed(db: &SqlitePool, token: &str) -> Result<()> {
    sqlx::query("UPDATE share_links SET views=views+1, last_viewed_at=? WHERE token=?").bind(now()).bind(token).execute(db).await.map(|_| ())
}

pub async fn share_revoke(db: &SqlitePool, user_id: i64, token: &str) -> Result<bool> {
    let r = sqlx::query("UPDATE share_links SET revoked=1 WHERE token=? AND user_id=? AND revoked=0")
        .bind(token)
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}
