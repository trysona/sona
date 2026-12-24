//! Requêtes SQL portées de `app/db/repository.py`, à l'identique (mêmes
//! tables, mêmes tris). Chaque phase y ajoute ce dont ses routes ont besoin.

use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::models::{Track, TrackInfo};

mod accounts;
mod imports;
mod local;
mod exclusives;
mod moments;
mod playback;
mod plays;
mod playlists;
mod shares;
pub use accounts::*;
mod connect;
pub use connect::*;
mod uploads;
pub use uploads::*;
mod tv;
pub use tv::*;
pub use imports::*;
pub use local::*;
pub use exclusives::*;
pub use moments::*;
pub use playback::*;
pub use plays::*;
pub use playlists::*;
pub use shares::*;

type Result<T> = std::result::Result<T, sqlx::Error>;

/// `datetime.now(timezone.utc).isoformat()`, avec les microsecondes.
pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, false)
}

// -- Réglages -----------------------------------------------------------

#[derive(sqlx::FromRow, Serialize)]
pub struct UserSettings {
    pub quality: String,
    pub format: String,
    pub autoplay: bool,
    pub sosie_enabled: bool,
    pub sosie_show_location: bool,
}

pub const QUALITY_CHOICES: [&str; 3] = ["lossless", "best", "standard"];
pub const FORMAT_CHOICES: [&str; 2] = ["auto", "mp3"];

async fn ensure_user(db: &SqlitePool, user_id: i64) -> Result<()> {
    sqlx::query("INSERT OR IGNORE INTO users (user_id, created_at) VALUES (?, ?)")
        .bind(user_id)
        .bind(now())
        .execute(db)
        .await?;
    Ok(())
}

pub async fn get_settings(db: &SqlitePool, user_id: i64) -> Result<UserSettings> {
    ensure_user(db, user_id).await?;
    sqlx::query_as("SELECT quality, format, autoplay, sosie_enabled, sosie_show_location FROM users WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(db)
        .await
}

/// `column` vient du code (jamais de la requête) : `quality`, `format` ou `autoplay`.
pub async fn set_setting<'q, V>(db: &SqlitePool, user_id: i64, column: &'static str, value: V) -> Result<()>
where
    V: sqlx::Encode<'q, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite> + 'q,
{
    // Sans ligne existante, l'UPDATE ne toucherait rien (voir `ensure_user`).
    ensure_user(db, user_id).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE users SET {column} = ? WHERE user_id = ?")))
        .bind(value)
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(())
}

// -- Historique ---------------------------------------------------------

#[derive(sqlx::FromRow, Serialize)]
pub struct HistoryItem {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub cover_url: Option<String>,
    pub viewed_at: String,
}

pub async fn history_list(db: &SqlitePool, user_id: i64, offset: i64, limit: i64) -> Result<(Vec<HistoryItem>, i64)> {
    let total = sqlx::query_scalar("SELECT COUNT(*) FROM history WHERE user_id=?")
        .bind(user_id)
        .fetch_one(db)
        .await?;
    let items = sqlx::query_as(
        "SELECT source, source_id, title, subtitle, cover_url, viewed_at
         FROM history WHERE user_id=? ORDER BY viewed_at DESC LIMIT ? OFFSET ?",
    )
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    Ok((items, total))
}

pub async fn history_clear(db: &SqlitePool, user_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM history WHERE user_id=?").bind(user_id).execute(db).await?;
    Ok(())
}

// -- Bibliothèque -------------------------------------------------------

pub const VALID_KINDS: [&str; 3] = ["track", "album", "artist"];

#[derive(sqlx::FromRow)]
struct LibraryRow {
    kind: String,
    source: String,
    source_id: String,
    title: String,
    subtitle: Option<String>,
    cover_url: Option<String>,
    added_at: String,
    data: Option<String>,
}

/// `LibraryItemOut` : la fiche complète du titre (`track`) quand elle est gardée.
#[derive(Serialize)]
pub struct LibraryItem {
    kind: String,
    pub source: String,
    pub source_id: String,
    title: String,
    subtitle: Option<String>,
    cover_url: Option<String>,
    added_at: String,
    track: Option<Track>,
}

impl From<LibraryRow> for LibraryItem {
    fn from(r: LibraryRow) -> Self {
        // Fiche illisible : ignorée, la bibliothèque s'affiche quand même.
        let track = r.data.and_then(|d| serde_json::from_str::<TrackInfo>(&d).ok()).map(Track::from);
        LibraryItem {
            kind: r.kind,
            source: r.source,
            source_id: r.source_id,
            title: r.title,
            subtitle: r.subtitle,
            cover_url: r.cover_url,
            added_at: r.added_at,
            track,
        }
    }
}

pub async fn library_list(
    db: &SqlitePool,
    user_id: i64,
    kind: &str,
    offset: i64,
    limit: i64,
) -> Result<(Vec<LibraryItem>, i64)> {
    let total = sqlx::query_scalar("SELECT COUNT(*) FROM library WHERE user_id=? AND kind=?")
        .bind(user_id)
        .bind(kind)
        .fetch_one(db)
        .await?;
    let rows: Vec<LibraryRow> = sqlx::query_as(
        "SELECT kind, source, source_id, title, subtitle, cover_url, added_at, data
         FROM library WHERE user_id=? AND kind=?
         ORDER BY added_at DESC LIMIT ? OFFSET ?",
    )
    .bind(user_id)
    .bind(kind)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    Ok((rows.into_iter().map(Into::into).collect(), total))
}

/// Consultation d'une fiche : à jour si déjà vue (`history_add` côté Python).
pub async fn history_add(
    db: &SqlitePool,
    user_id: i64,
    source: &str,
    source_id: &str,
    title: &str,
    subtitle: Option<&str>,
    cover_url: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO history (user_id, source, source_id, title, subtitle, cover_url, viewed_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(user_id, source, source_id)
         DO UPDATE SET viewed_at=excluded.viewed_at, title=excluded.title,
                       subtitle=excluded.subtitle, cover_url=excluded.cover_url",
    )
    .bind(user_id)
    .bind(source)
    .bind(source_id)
    .bind(title)
    .bind(subtitle)
    .bind(cover_url)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

/// Complète la fiche d'un titre ajouté avant qu'on la garde.
pub async fn library_fill_track(db: &SqlitePool, user_id: i64, track: &TrackInfo) -> Result<()> {
    let json = serde_json::to_string(track).unwrap_or_default();
    sqlx::query(
        "UPDATE library SET data=? WHERE user_id=? AND kind='track' AND source=? AND source_id=? AND data IS NULL",
    )
    .bind(json)
    .bind(user_id)
    .bind(&track.source)
    .bind(&track.source_id)
    .execute(db)
    .await?;
    Ok(())
}

/// Entrée de `lyrics_cache` (`lyrics_cache_peek`) : `expired` = `expires_at <= maintenant`.
pub struct LyricsCache {
    pub payload: Option<serde_json::Value>,
    pub source: Option<String>,
    pub language: Option<String>,
    pub expired: bool,
}

pub async fn lyrics_cache_peek(db: &SqlitePool, key: &str) -> Result<Option<LyricsCache>> {
    let row: Option<(Option<String>, Option<String>, Option<String>, String)> =
        sqlx::query_as("SELECT payload, source, language, expires_at FROM lyrics_cache WHERE cache_key=?")
            .bind(key)
            .fetch_optional(db)
            .await?;
    Ok(row.map(|(payload, source, language, expires_at)| LyricsCache {
        payload: payload.and_then(|p| serde_json::from_str(&p).ok()),
        source,
        language,
        expired: expires_at <= now(),
    }))
}

/// `payload` : `None` = on sait qu'il n'y en a pas (absence mémorisée) ; expire dans `ttl`.
pub async fn lyrics_cache_set(db: &SqlitePool, key: &str, payload: Option<&serde_json::Value>, source: Option<&str>, language: Option<&str>, ttl: std::time::Duration) -> Result<()> {
    let fetched = Utc::now();
    let expires = fetched + chrono::Duration::from_std(ttl).unwrap_or_default();
    let iso = |t: chrono::DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Micros, false);
    sqlx::query(
        "INSERT INTO lyrics_cache (cache_key, payload, source, language, fetched_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(cache_key) DO UPDATE SET payload=excluded.payload, source=excluded.source, language=excluded.language,
         fetched_at=excluded.fetched_at, expires_at=excluded.expires_at",
    )
    .bind(key)
    .bind(payload.map(|p| p.to_string()))
    .bind(source)
    .bind(language)
    .bind(iso(fetched))
    .bind(iso(expires))
    .execute(db)
    .await
    .map(|_| ())
}

impl LibraryItem {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn subtitle(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }
}

/// Ce qu'on ajoute à la bibliothèque (`_item_from_object` côté Python).
pub enum NewItem {
    Track(TrackInfo),
    Album(crate::models::AlbumInfo),
    Artist(crate::models::ArtistInfo),
}

/// Ajoute à la bibliothèque ; faux si l'élément y était déjà.
pub async fn library_add(db: &SqlitePool, user_id: i64, kind: &str, item: &NewItem) -> Result<bool> {
    library_add_at(db, user_id, kind, item, None).await
}

/// Un titre de même nom et même artiste est-il déjà dans la bibliothèque (quelle que soit sa source) ?
pub async fn library_has_title(db: &SqlitePool, user_id: i64, title: &str, artist: &str) -> Result<bool> {
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM library WHERE user_id=? AND kind='track' AND lower(title)=lower(?) AND lower(subtitle) LIKE lower(?) || '%' LIMIT 1",
    )
    .bind(user_id)
    .bind(title)
    .bind(artist)
    .fetch_optional(db)
    .await?;
    Ok(found.is_some())
}

/// Comme `library_add`, avec la date d'ajout d'origine (import des titres aimés).
pub async fn library_add_at(db: &SqlitePool, user_id: i64, kind: &str, item: &NewItem, added_at: Option<&str>) -> Result<bool> {
    let (source, source_id, title, subtitle, cover, data) = match item {
        NewItem::Track(t) => {
            let subtitle = match &t.album {
                Some(a) => format!("{} • {a}", t.artist),
                None => t.artist.clone(),
            };
            (&t.source, &t.source_id, &t.title, Some(subtitle), t.cover_url.clone(), serde_json::to_string(t).ok())
        }
        NewItem::Album(a) => (&a.source, &a.source_id, &a.title, Some(a.artist.clone()), a.cover_url.clone(), None),
        NewItem::Artist(a) => (&a.source, &a.source_id, &a.name, None, a.picture_url.clone(), None),
    };
    let r = sqlx::query(
        "INSERT OR IGNORE INTO library (user_id, kind, source, source_id, title, subtitle, cover_url, added_at, data)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(kind)
    .bind(source)
    .bind(source_id)
    .bind(title)
    .bind(subtitle)
    .bind(cover.filter(|c| !c.is_empty()))
    .bind(added_at.map_or_else(now, str::to_owned))
    .bind(data)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn library_get(db: &SqlitePool, user_id: i64, kind: &str, source: &str, source_id: &str) -> Result<Option<LibraryItem>> {
    let row: Option<LibraryRow> = sqlx::query_as(
        "SELECT kind, source, source_id, title, subtitle, cover_url, added_at, data
         FROM library WHERE user_id=? AND kind=? AND source=? AND source_id=?",
    )
    .bind(user_id)
    .bind(kind)
    .bind(source)
    .bind(source_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(Into::into))
}

pub async fn library_remove(db: &SqlitePool, user_id: i64, kind: &str, source: &str, source_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM library WHERE user_id=? AND kind=? AND source=? AND source_id=?")
        .bind(user_id)
        .bind(kind)
        .bind(source)
        .bind(source_id)
        .execute(db)
        .await?;
    Ok(())
}

/// `(chemin du fichier, type)` d'un morceau déjà préparé pour ce format et cette qualité.
pub async fn stream_cache_get(db: &SqlitePool, source: &str, source_id: &str, format: &str, quality: &str) -> Result<Option<(String, String)>> {
    sqlx::query_as("SELECT file_path, content_type FROM stream_cache WHERE source=? AND source_id=? AND format=? AND quality=?")
        .bind(source)
        .bind(source_id)
        .bind(format)
        .bind(quality)
        .fetch_optional(db)
        .await
}
