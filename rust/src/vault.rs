//! Coffre audio Drivecord : cache de second niveau des morceaux préparés (`app/services/audio_vault.py`).
//!
//! Chaque titre préparé est aussi envoyé (en morceaux, comme Drivecord) dans un salon Discord par webhook, et
//! retrouvé là quand le disque ne l'a plus : sans YouTube. Tout est « au mieux » : jamais obligatoire.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use sqlx::SqlitePool;
use tokio::{io::AsyncWriteExt, sync::Semaphore};

use crate::{
    discord_storage::{Chunk, DiscordStorage, StorageError},
    repo,
};

/// Au-delà, ce n'est plus un morceau (une émission, un mix de plusieurs heures).
const MAX_FILE_BYTES: u64 = 80 * 1024 * 1024;
const RESTORE_TIMEOUT: Duration = Duration::from_secs(25);
/// Copie introuvable deux fois de suite : on l'oublie.
const MAX_STRIKES: u32 = 2;
const BACKFILL_DELAY: Duration = Duration::from_secs(120);
const BACKFILL_BATCH: usize = 4;
const BACKFILL_PAUSE: Duration = Duration::from_secs(60);
const BACKFILL_IDLE: Duration = Duration::from_secs(3600);

type Key = (String, String, String, String);

pub struct Vault {
    db: SqlitePool,
    storage: DiscordStorage,
    /// `AUDIO_VAULT` : le coffre peut être coupé même avec un webhook.
    switch: bool,
    backfill_switch: bool,
    upload_slot: Semaphore,
    skipped: Mutex<HashSet<Key>>,
    pending: Mutex<HashSet<Key>>,
    strikes: Mutex<HashMap<Key, u32>>,
}

fn key(source: &str, source_id: &str, fmt: &str, quality: &str) -> Key {
    (source.into(), source_id.into(), fmt.into(), quality.into())
}

impl Vault {
    pub fn new(db: SqlitePool, webhook: Option<&str>, switch: bool, backfill_switch: bool) -> Self {
        Vault {
            db,
            storage: DiscordStorage::new(webhook),
            switch,
            backfill_switch,
            upload_slot: Semaphore::new(1),
            skipped: Default::default(),
            pending: Default::default(),
            strikes: Default::default(),
        }
    }

    pub fn with_key(mut self, key: Option<[u8; 32]>) -> Self {
        self.storage = self.storage.with_key(key);
        self
    }

    pub fn enabled(&self) -> bool {
        self.switch && self.storage.enabled()
    }

    pub async fn has(&self, source: &str, source_id: &str, fmt: &str, quality: &str) -> bool {
        self.enabled() && repo::vault_get(&self.db, source, source_id, fmt, quality).await.ok().flatten().is_some()
    }

    /// Envoie le fichier dans le salon et note où il est. `false` : rien envoyé (déjà là, vide, ou trop gros).
    async fn upload(&self, k: &Key, path: &Path, content_type: &str) -> Result<bool, String> {
        if repo::vault_get(&self.db, &k.0, &k.1, &k.2, &k.3).await.map_err(|e| e.to_string())?.is_some() {
            return Ok(false);
        }
        let Ok(meta) = tokio::fs::metadata(path).await else { return Ok(false) };
        if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
            return Ok(false);
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("audio");
        let chunks = self.storage.store_file(path, name).await.map_err(|e| e.to_string())?;
        let json = serde_json::to_string(&chunks).map_err(|e| e.to_string())?;
        repo::vault_set(&self.db, &k.0, &k.1, &k.2, &k.3, name, meta.len() as i64, &json, content_type).await.map_err(|e| e.to_string())?;
        tracing::info!("Coffre Drivecord : {}:{} mis de côté ({} Ko, {} morceau(x))", k.0, k.1, meta.len() / 1024, chunks.len());
        Ok(true)
    }

    /// Envoi en arrière-plan, un à la fois : la lecture n'attend jamais le coffre.
    pub fn spawn_upload(self: &Arc<Self>, source: &str, source_id: &str, fmt: &str, quality: &str, path: PathBuf, content_type: String) {
        if !self.enabled() {
            return;
        }
        let k = key(source, source_id, fmt, quality);
        if !self.pending.lock().unwrap().insert(k.clone()) {
            return;
        }
        let vault = self.clone();
        tokio::spawn(async move {
            let _slot = vault.upload_slot.acquire().await;
            if let Err(e) = vault.upload(&k, &path, &content_type).await {
                tracing::warn!("Coffre Drivecord : envoi de {}:{} impossible : {e}", k.0, k.1);
            }
            vault.pending.lock().unwrap().remove(&k);
        });
    }

    /// Envoie au plus `batch` titres du cache disque pas encore dans le coffre (les plus récents d'abord).
    pub async fn backfill_once(&self, batch: usize) -> usize {
        if !self.enabled() || !self.backfill_switch {
            return 0;
        }
        let skipped = self.skipped.lock().unwrap().len();
        let Ok(rows) = repo::vault_missing(&self.db, (batch + skipped) as i64).await else { return 0 };
        let mut sent = 0;
        for row in rows {
            if sent >= batch {
                break;
            }
            let k = key(&row.source, &row.source_id, &row.format, &row.quality);
            if self.skipped.lock().unwrap().contains(&k) || !self.pending.lock().unwrap().insert(k.clone()) {
                continue;
            }
            let outcome = {
                let _slot = self.upload_slot.acquire().await;
                self.upload(&k, Path::new(&row.file_path), &row.content_type).await
            };
            self.pending.lock().unwrap().remove(&k);
            match outcome {
                Ok(true) => sent += 1,
                Ok(false) => {
                    self.skipped.lock().unwrap().insert(k);
                }
                Err(e) => {
                    tracing::warn!("Coffre Drivecord : rattrapage de {}:{} impossible : {e}", k.0, k.1);
                    break;
                }
            }
        }
        if sent > 0 {
            tracing::info!("Coffre Drivecord : rattrapage, {sent} titre(s) de plus mis de côté");
        }
        sent
    }

    /// Tâche de fond : met peu à peu de côté les titres déjà présents sur le disque.
    pub async fn backfill_loop(self: Arc<Self>) {
        tokio::time::sleep(BACKFILL_DELAY).await;
        loop {
            let sent = self.backfill_once(BACKFILL_BATCH).await;
            tokio::time::sleep(if sent > 0 { BACKFILL_PAUSE } else { BACKFILL_IDLE }).await;
        }
    }

    /// Rassemble le titre depuis Drivecord sur le disque. `make_path(suffixe)` donne où l'écrire. `None` : pas de
    /// copie, ou illisible (le téléchargement habituel prend alors le relais).
    pub async fn restore(&self, source: &str, source_id: &str, fmt: &str, quality: &str, make_path: impl Fn(&str) -> PathBuf) -> Option<(PathBuf, String)> {
        if !self.enabled() {
            return None;
        }
        let row = repo::vault_get(&self.db, source, source_id, fmt, quality).await.ok().flatten()?;
        let k = key(source, source_id, fmt, quality);
        let suffix = Path::new(&row.filename).extension().and_then(|e| e.to_str()).map_or(String::new(), |e| format!(".{e}"));
        let target = make_path(&suffix);
        let partial = PathBuf::from(format!("{}.part", target.display()));
        let result: Result<(), String> = async {
            let mut chunks: Vec<Chunk> = serde_json::from_str(&row.chunks).map_err(|e| e.to_string())?;
            if let Some(dir) = target.parent() {
                tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
            }
            let gather = async {
                let mut out = tokio::fs::File::create(&partial).await.map_err(|e| e.to_string())?;
                for chunk in &mut chunks {
                    out.write_all(&self.storage.read(chunk).await.map_err(|e: StorageError| e.to_string())?).await.map_err(|e| e.to_string())?;
                }
                out.flush().await.map_err(|e| e.to_string())
            };
            tokio::time::timeout(RESTORE_TIMEOUT, gather).await.map_err(|_| "délai dépassé".to_owned())??;
            if tokio::fs::metadata(&partial).await.map_err(|e| e.to_string())?.len() as i64 != row.size {
                return Err("taille différente de l'original".into());
            }
            tokio::fs::rename(&partial, &target).await.map_err(|e| e.to_string())
        }
        .await;
        match result {
            Ok(()) => {
                self.strikes.lock().unwrap().remove(&k);
                tracing::info!("Coffre Drivecord : {source}:{source_id} retrouvé, sans passer par YouTube");
                Some((target, row.content_type))
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&partial).await;
                let strikes = {
                    let mut all = self.strikes.lock().unwrap();
                    let n = all.entry(k.clone()).or_insert(0);
                    *n += 1;
                    *n
                };
                tracing::info!("Coffre Drivecord : {source}:{source_id} illisible ({e}), essai {strikes}");
                if strikes >= MAX_STRIKES {
                    self.strikes.lock().unwrap().remove(&k);
                    self.forget(source, source_id).await;
                }
                None
            }
        }
    }

    /// Oublie les copies d'un titre (mauvaise version signalée, copie perdue) et efface leurs messages.
    pub async fn forget(&self, source: &str, source_id: &str) {
        let rows = repo::vault_delete(&self.db, source, source_id).await.unwrap_or_default();
        if !self.storage.enabled() {
            return;
        }
        for row in rows {
            match serde_json::from_str::<Vec<Chunk>>(&row) {
                Ok(chunks) => self.storage.delete(&chunks).await,
                Err(e) => tracing::info!("Coffre Drivecord : effacement des messages de {source}:{source_id} impossible : {e}"),
            }
        }
    }
}
