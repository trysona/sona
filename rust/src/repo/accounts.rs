//! Comptes de l'app et lien public « J'écoute ».

use sqlx::SqlitePool;

use super::{Result, now};
use crate::auth::Account;

pub async fn list_accounts(db: &SqlitePool) -> Result<Vec<Account>> {
    sqlx::query_as(
        "SELECT * FROM app_accounts
         ORDER BY CASE status WHEN 'pending' THEN 0 WHEN 'approved' THEN 1 ELSE 2 END, created_at DESC",
    )
    .fetch_all(db)
    .await
}

pub async fn account_by_id(db: &SqlitePool, id: i64) -> Result<Option<Account>> {
    sqlx::query_as("SELECT a.*, (SELECT uid FROM supabase_links WHERE account_id=a.id) AS supabase_uid FROM app_accounts a WHERE a.id=?").bind(id).fetch_optional(db).await
}

pub async fn account_by_user_id(db: &SqlitePool, user_id: i64) -> Result<Option<Account>> {
    sqlx::query_as("SELECT a.*, (SELECT uid FROM supabase_links WHERE account_id=a.id) AS supabase_uid FROM app_accounts a WHERE a.user_id=?").bind(user_id).fetch_optional(db).await
}

/// Refuser ou révoquer ferme aussi les sessions du compte.
pub async fn set_account_status(db: &SqlitePool, id: i64, status: &str, decided_by: Option<i64>) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE app_accounts SET status=?, decided_at=?, decided_by=? WHERE id=?")
        .bind(status)
        .bind(now())
        .bind(decided_by)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if status != "approved" {
        sqlx::query("DELETE FROM app_sessions WHERE account_id=?").bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await
}

pub async fn set_account_admin(db: &SqlitePool, id: i64, is_admin: bool) -> Result<()> {
    sqlx::query("UPDATE app_accounts SET is_admin=? WHERE id=?").bind(is_admin).bind(id).execute(db).await?;
    Ok(())
}

pub async fn delete_session(db: &SqlitePool, token_hash: &str) -> Result<()> {
    sqlx::query("DELETE FROM app_sessions WHERE token_hash=?").bind(token_hash).execute(db).await?;
    Ok(())
}

pub async fn public_link(db: &SqlitePool, user_id: i64) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT token FROM public_links WHERE user_id=?").bind(user_id).fetch_optional(db).await
}

pub async fn public_link_set(db: &SqlitePool, user_id: i64, token: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO public_links (user_id, token, created_at) VALUES (?, ?, ?)
         ON CONFLICT (user_id) DO UPDATE SET token=excluded.token, created_at=excluded.created_at",
    )
    .bind(user_id)
    .bind(token)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

pub async fn public_link_delete(db: &SqlitePool, user_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM public_links WHERE user_id=?").bind(user_id).execute(db).await?;
    Ok(())
}

pub async fn public_link_user(db: &SqlitePool, token: &str) -> Result<Option<i64>> {
    sqlx::query_scalar("SELECT user_id FROM public_links WHERE token=?").bind(token).fetch_optional(db).await
}

const ACCOUNT_USER_ID_BASE: i64 = 100_000_000_000;

/// Crée le compte à la première connexion (en attente, sauf admin), ou met à jour son profil et
/// sa clé Last.fm. Renvoie (compte, créé). Le premier admin garde les données de l'ancien jeton unique.
pub async fn upsert_account(
    db: &SqlitePool,
    username: &str,
    display_name: Option<&str>,
    avatar_url: Option<&str>,
    session_key: &str,
    is_admin: bool,
    legacy_user_id: i64,
) -> Result<(Account, bool)> {
    let mut tx = crate::db::write(db).await?;
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM app_accounts WHERE lastfm_username=? COLLATE NOCASE")
        .bind(username)
        .fetch_optional(&mut *tx)
        .await?;
    let (id, created) = match existing {
        Some(id) => {
            sqlx::query(
                "UPDATE app_accounts SET display_name=?, avatar_url=?, lastfm_session_key=COALESCE(?, lastfm_session_key),
                 is_admin=MAX(is_admin, ?), status=CASE WHEN ? THEN 'approved' ELSE status END WHERE id=?",
            )
            .bind(display_name)
            .bind(avatar_url)
            .bind(session_key)
            .bind(is_admin)
            .bind(is_admin)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            (id, false)
        }
        None => {
            let legacy_taken: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM app_accounts WHERE user_id=?").bind(legacy_user_id).fetch_optional(&mut *tx).await?;
            let next_id: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) + 1 FROM app_accounts").fetch_one(&mut *tx).await?;
            let user_id = if is_admin && legacy_taken.is_none() { legacy_user_id } else { ACCOUNT_USER_ID_BASE + next_id };
            let now = now();
            let r = sqlx::query(
                "INSERT INTO app_accounts (lastfm_username, display_name, avatar_url, status, is_admin, user_id,
                                           lastfm_session_key, created_at, decided_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(username)
            .bind(display_name)
            .bind(avatar_url)
            .bind(if is_admin { "approved" } else { "pending" })
            .bind(is_admin)
            .bind(user_id)
            .bind(session_key)
            .bind(&now)
            .bind(is_admin.then_some(now))
            .execute(&mut *tx)
            .await?;
            (r.last_insert_rowid(), true)
        }
    };
    let account = sqlx::query_as("SELECT * FROM app_accounts WHERE id=?").bind(id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok((account, created))
}

/// Nouvelle session : seule l'empreinte SHA-256 du jeton est gardée.
pub async fn create_session(db: &SqlitePool, account_id: i64) -> Result<String> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use rand::Rng;
    use sha2::{Digest, Sha256};
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let now = now();
    sqlx::query("INSERT INTO app_sessions (token_hash, account_id, created_at, last_used_at) VALUES (?, ?, ?, ?)")
        .bind(hex::encode(Sha256::digest(token.as_bytes())))
        .bind(account_id)
        .bind(&now)
        .bind(&now)
        .execute(db)
        .await?;
    Ok(token)
}

/// Administrateurs du bot Telegram (leurs identifiants de conversation).
pub async fn list_admins(db: &SqlitePool) -> Result<Vec<i64>> {
    sqlx::query_scalar("SELECT user_id FROM allowed_users WHERE is_admin=1 ORDER BY added_at ASC").fetch_all(db).await
}

pub async fn set_account_sharing(db: &SqlitePool, id: i64, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE app_accounts SET share_listening=? WHERE id=?").bind(enabled).bind(id).execute(db).await?;
    Ok(())
}

pub async fn set_account_scrobbling(db: &SqlitePool, id: i64, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE app_accounts SET scrobble_to_lastfm=? WHERE id=?").bind(enabled).bind(id).execute(db).await?;
    Ok(())
}

static ACCOUNT_CREATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn account_for_uid(db: &SqlitePool, uid: &str) -> Result<Option<Account>> {
    sqlx::query_as("SELECT a.*, l.uid AS supabase_uid FROM supabase_links l JOIN app_accounts a ON a.id = l.account_id WHERE l.uid=?")
        .bind(uid)
        .fetch_optional(db)
        .await
}

/// Compte de données d'une personne Supabase, créé à sa première requête (accepté d'office : la modération est faite par
/// sona-accounts). Le pseudo Last.fm, obligatoire dans l'ancienne table, devient `sb:<uuid>`.
pub async fn ensure_account_for_uid(db: &SqlitePool, uid: &str, display_name: &str, avatar_url: Option<&str>, is_admin: bool) -> Result<Account> {
    // Deux premières requêtes simultanées ne doivent créer qu'un compte.
    let _one_at_a_time = ACCOUNT_CREATION.lock().await;
    if let Some(a) = account_for_uid(db, uid).await? {
        if a.display_name.as_deref() == Some(display_name) && a.avatar_url.as_deref() == avatar_url && a.is_admin == is_admin {
            return Ok(a);
        }
        sqlx::query("UPDATE app_accounts SET display_name=?, avatar_url=?, is_admin=? WHERE id=?")
            .bind(display_name)
            .bind(avatar_url)
            .bind(is_admin)
            .bind(a.id)
            .execute(db)
            .await?;
    } else {
        let mut tx = crate::db::write(db).await?;
        // Jamais réutilisé, même après une suppression : sinon le compte suivant héritait des données laissées sous ce numéro.
        let number: i64 = sqlx::query_scalar(
            "SELECT MAX(COALESCE((SELECT seq FROM sqlite_sequence WHERE name='app_accounts'), 0), COALESCE((SELECT MAX(id) FROM app_accounts), 0)) + 1",
        )
        .fetch_one(&mut *tx)
        .await?;
        let now = now();
        let id = sqlx::query(
            "INSERT INTO app_accounts (lastfm_username, display_name, avatar_url, status, is_admin, user_id, created_at, decided_at)
             VALUES (?, ?, ?, 'approved', ?, ?, ?, ?)",
        )
        .bind(format!("sb:{uid}"))
        .bind(display_name)
        .bind(avatar_url)
        .bind(is_admin)
        .bind(ACCOUNT_USER_ID_BASE + number)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        sqlx::query("INSERT INTO supabase_links (uid, account_id, created_at) VALUES (?, ?, ?)").bind(uid).bind(id).bind(&now).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    account_for_uid(db, uid).await?.ok_or(sqlx::Error::RowNotFound)
}

/// L'identifiant Supabase auquel un ancien compte est rattaché, s'il l'est.
pub async fn uid_linked_to(db: &SqlitePool, account_id: i64) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT uid FROM supabase_links WHERE account_id=?").bind(account_id).fetch_optional(db).await
}

pub async fn account_for_session(db: &SqlitePool, token: &str) -> Result<Option<Account>> {
    sqlx::query_as("SELECT a.*, (SELECT uid FROM supabase_links WHERE account_id = a.id) AS supabase_uid FROM app_sessions s JOIN app_accounts a ON a.id = s.account_id WHERE s.token_hash=?")
        .bind(hex::encode(<sha2::Sha256 as sha2::Digest>::digest(token.as_bytes())))
        .fetch_optional(db)
        .await
}

pub async fn account_by_username(db: &SqlitePool, username: &str) -> Result<Option<Account>> {
    sqlx::query_as("SELECT a.*, (SELECT uid FROM supabase_links WHERE account_id = a.id) AS supabase_uid FROM app_accounts a WHERE a.lastfm_username=? COLLATE NOCASE")
        .bind(username)
        .fetch_optional(db)
        .await
}
