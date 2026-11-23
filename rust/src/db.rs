//! Base SQLite partagée avec le Python : ici on ouvre seulement. Le schéma et
//! les migrations restent à `app/db/database.py` tant qu'il tourne.

use std::{path::Path, time::Duration};

use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

pub async fn connect(path: &Path) -> anyhow::Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .foreign_keys(true)
        // Même délai que le module sqlite3 de Python : deux processus écrivent.
        .busy_timeout(Duration::from_secs(5));
    Ok(SqlitePoolOptions::new().max_connections(5).connect_with(options).await?)
}
