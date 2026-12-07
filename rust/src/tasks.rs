//! Tâches de fond du serveur (`app/services/backup.py`, `playlist_import.auto_sync_loop`, `playlists_fail_interrupted_imports`).
//!
//! Elles ne démarrent qu'avec `SONA_RUST_TASKS=1` : tant que l'API Python tourne, elle garde les siennes (sauvegardes, resynchronisation) et
//! les deux feraient le travail en double. À allumer quand Python n'est plus lancé (phase 7b).

use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use chrono::{SecondsFormat, Utc};
use sqlx::SqlitePool;

use crate::{
    app::AppState,
    import_playlist,
    repo::{self, Val},
};

/// Une sauvegarde par jour : au pire, on perd les écoutes de la journée.
const BACKUP_INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// Une semaine d'historique : de quoi remonter avant une bêtise repérée le lendemain.
const KEEP: usize = 7;
const PREFIX: &str = "sona-";
const SUFFIX: &str = ".db";
/// Resynchronisation automatique des playlists importées : toutes les 24 h, contrôlée toutes les heures.
const AUTO_SYNC_EVERY: Duration = Duration::from_secs(24 * 3600);
const AUTO_SYNC_CHECK: Duration = Duration::from_secs(3600);

/// Lance les tâches de fond (voir l'en-tête du module).
pub fn spawn_all(s: &AppState) {
    let tasks = std::env::var("SONA_RUST_TASKS").is_ok_and(|v| v == "1");
    if !tasks {
        return;
    }
    tracing::info!("Tâches de fond de Rust actives (sauvegardes, resynchronisation des playlists)");
    let db = s.db.clone();
    tokio::spawn(async move {
        // Un import coupé par un redémarrage ne reprendra pas.
        let _ = repo::playlists_fail_interrupted_imports(&db).await;
    });
    tokio::spawn(run_backups(s.db.clone(), s.settings.backup_dir.clone(), s.http.clone()));
    tokio::spawn(auto_sync_loop(s.clone()));
    tokio::spawn(crate::karaoke::run_nightly(s.clone()));
}

// ── Sauvegardes ──────────────────────────────────────────────────────────────

/// Sauvegardes présentes, de la plus ancienne à la plus récente.
fn existing_backups(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with(PREFIX) && n.ends_with(SUFFIX) && e.path().is_file()
        })
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    files.sort_by_key(|f| f.1);
    files
}

/// Temps à attendre avant la prochaine sauvegarde : 0 quand il n'y en a aucune ou que la dernière date de plus de `interval`.
fn until_due(dir: &Path, interval: Duration, now: SystemTime) -> Duration {
    match existing_backups(dir).last() {
        None => Duration::ZERO,
        Some((_, at)) => (*at + interval).duration_since(now).unwrap_or(Duration::ZERO),
    }
}

/// Supprime les sauvegardes les plus anciennes ; renvoie celles effacées.
fn prune(dir: &Path, keep: usize) -> Vec<PathBuf> {
    let backups = existing_backups(dir);
    let mut removed = Vec::new();
    for (path, _) in backups.iter().take(backups.len().saturating_sub(keep)) {
        match std::fs::remove_file(path) {
            Ok(()) => removed.push(path.clone()),
            Err(e) => tracing::warn!("Ancienne sauvegarde {} non supprimée : {e}", path.display()),
        }
    }
    removed
}

/// Copie cohérente de la base ouverte (`VACUUM INTO` : un simple `cp` pendant une écriture donnerait un fichier tronqué), puis ménage.
/// `None` si ça échoue : une sauvegarde ratée est un incident à signaler dans les journaux, pas de quoi arrêter le serveur.
pub async fn create_backup(db: &SqlitePool, dir: &Path) -> Option<PathBuf> {
    let made = async {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let stem = format!("{PREFIX}{}", Utc::now().format("%Y%m%d-%H%M%S"));
        // Deux sauvegardes dans la même seconde (démarrages rapprochés) ne doivent pas s'écraser.
        let mut destination = dir.join(format!("{stem}{SUFFIX}"));
        let mut index = 1;
        while destination.exists() {
            destination = dir.join(format!("{stem}-{index}{SUFFIX}"));
            index += 1;
        }
        sqlx::query("VACUUM INTO ?").bind(destination.to_string_lossy().into_owned()).execute(db).await.map_err(std::io::Error::other)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok::<_, std::io::Error>(destination)
    }
    .await;
    let destination = match made {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("Sauvegarde de la base impossible : {e}");
            return None;
        }
    };
    let removed = prune(dir, KEEP);
    let kb = std::fs::metadata(&destination).map_or(0, |m| m.len() / 1024);
    tracing::info!("Base sauvegardée dans {} ({kb} Ko){}", destination.display(), if removed.is_empty() { String::new() } else { format!(", {} ancienne(s) supprimée(s)", removed.len()) });
    Some(destination)
}

/// Copie hors du serveur : URL d'écriture (« pre-authenticated request ») d'un bucket Oracle Object Storage, finissant par « /o/ ».
/// Ne lève jamais : un envoi raté est signalé dans les journaux, la copie locale reste.
pub async fn upload_backup(http: &reqwest::Client, path: &Path, url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    let target = format!("{}/{}.gz", url.trim_end_matches('/'), path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let result: Result<usize, String> = async {
        let raw = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&raw).map_err(|e| e.to_string())?;
        let body = enc.finish().map_err(|e| e.to_string())?;
        let size = body.len();
        let resp = http.put(&target).timeout(Duration::from_secs(120)).header("Content-Type", "application/gzip").body(body).send().await.map_err(|e| e.without_url().to_string())?;
        resp.error_for_status().map_err(|e| e.without_url().to_string())?;
        Ok(size)
    }
    .await;
    match result {
        Ok(size) => {
            tracing::info!("Sauvegarde envoyée hors du serveur ({} Ko)", size / 1024);
            true
        }
        Err(e) => {
            tracing::warn!("Envoi de la sauvegarde hors du serveur impossible : {e}");
            false
        }
    }
}

/// Sauvegarde dès maintenant si la dernière date de plus d'un jour, puis une fois par jour. Une sauvegarde ratée n'interrompt pas la boucle.
async fn run_backups(db: SqlitePool, dir: PathBuf, http: reqwest::Client) {
    loop {
        let delay = until_due(&dir, BACKUP_INTERVAL, SystemTime::now());
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
            continue;
        }
        if let Some(created) = create_backup(&db, &dir).await {
            upload_backup(&http, &created, &std::env::var("BACKUP_UPLOAD_URL").unwrap_or_default()).await;
        }
        tokio::time::sleep(BACKUP_INTERVAL).await;
    }
}

// ── Resynchronisation des playlists importées ────────────────────────────────

/// Toutes les heures : les playlists importées depuis un lien et pas resynchronisées depuis un jour récupèrent leurs nouveaux titres,
/// l'une après l'autre (sans bousculer les quotas des plateformes). Seules les sources lues par Rust le sont ici.
async fn auto_sync_loop(s: AppState) {
    loop {
        tokio::time::sleep(AUTO_SYNC_CHECK).await;
        let before = (Utc::now() - chrono::Duration::from_std(AUTO_SYNC_EVERY).unwrap_or_default()).to_rfc3339_opts(SecondsFormat::Micros, false);
        let due = match repo::playlists_to_sync(&s.db, &before).await {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("Resynchronisation automatique des playlists : {e}");
                continue;
            }
        };
        for (id, name, origin_url) in due {
            let Some(link) = import_playlist::detect_link(&origin_url, !s.settings.spotify_configured).await else {
                tracing::debug!("Resynchronisation de « {name} » : source non lue par Rust, ignorée");
                continue;
            };
            let prepared = repo::playlist_update_fields(
                &s.db,
                id,
                vec![("import_status", Val::Text(Some("importing".into()))), ("import_total", Val::Int(None)), ("import_done", Val::Int(Some(0))), ("import_error", Val::Text(None))],
            )
            .await;
            if let Err(e) = prepared {
                tracing::warn!("Resynchronisation de « {name} » impossible : {e}");
                continue;
            }
            import_playlist::run_import_now(s.clone(), id, Some(link), true, None).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn sauvegardes_et_menage() {
        let dir = std::env::temp_dir().join(format!("sona-backups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(until_due(&dir, BACKUP_INTERVAL, SystemTime::now()), Duration::ZERO);
        for i in 0..10 {
            let p = dir.join(format!("{PREFIX}2026010{i}-000000{SUFFIX}"));
            std::fs::write(&p, b"x").unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + i * 100)).unwrap();
        }
        std::fs::write(dir.join("autre.txt"), b"x").unwrap();
        assert_eq!(existing_backups(&dir).len(), 10);
        let removed = prune(&dir, KEEP);
        assert_eq!(removed.len(), 3);
        assert_eq!(existing_backups(&dir).len(), 7);
        assert!(dir.join("autre.txt").exists());
        // La dernière date de 1 700 000 900 s : elle est « due » un jour plus tard.
        let last = UNIX_EPOCH + Duration::from_secs(1_700_000_900);
        assert_eq!(until_due(&dir, BACKUP_INTERVAL, last + Duration::from_secs(3600)), Duration::from_secs(24 * 3600 - 3600));
        assert_eq!(until_due(&dir, BACKUP_INTERVAL, last + Duration::from_secs(2 * 86400)), Duration::ZERO);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
