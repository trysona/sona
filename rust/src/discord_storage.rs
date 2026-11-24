//! Stockage « Drivecord » : des fichiers découpés en morceaux de 9,5 Mio, envoyés dans un salon Discord par webhook
//! (`app/services/discord_storage.py`). Chaque morceau est la pièce jointe d'un message ; on garde son `message_id` /
//! `attachment_id` et la dernière URL CDN connue. Ces URL sont signées et expirent (~24 h) : au moment de relire, on
//! redemande le message au webhook pour en obtenir une fraîche. Sans chiffrement : ces fichiers ne servent qu'à Sona.

#![allow(dead_code)] // branché par le coffre audio (étape 3b-3) puis par les exclusifs (phase 5)

use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{io::AsyncReadExt, sync::Mutex};

/// 10 Mio = limite d'une pièce jointe (serveur sans boost) ; marge pour le multipart.
pub const CHUNK_SIZE: usize = (9.5 * 1024.0 * 1024.0) as usize;
const RETRIES: u32 = 8;
const BASE_DELAY: Duration = Duration::from_millis(500);
const MAX_DELAY: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum StorageError {
    /// Erreur 4xx : réessayer ne servirait à rien.
    Permanent(String),
    Other(String),
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Permanent(m) | StorageError::Other(m) => f.write_str(m),
        }
    }
}

enum Attempt {
    RetryAfter(f64),
    Failed(StorageError),
}

/// Même forme JSON que `Chunk.to_json()` de Python (les lignes `audio_vault` déjà en base se relisent telles quelles).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Chunk {
    pub index: usize,
    pub size: usize,
    pub message_id: String,
    pub attachment_id: String,
    pub url: String,
    #[serde(default)]
    pub expires_at: f64,
}

/// Expiration d'une URL CDN Discord (paramètre `ex`, secondes en hexadécimal).
pub fn cdn_expiry(url: &str) -> f64 {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.query_pairs().find(|(k, _)| k == "ex").map(|(_, v)| v.into_owned()))
        .and_then(|v| u64::from_str_radix(&v, 16).ok())
        .map_or(0.0, |s| s as f64)
}

fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

async fn check(resp: reqwest::Response) -> Result<reqwest::Response, Attempt> {
    let status = resp.status().as_u16();
    if status == 429 {
        let delay = resp.json::<Value>().await.ok().and_then(|v| v.get("retry_after").and_then(Value::as_f64)).unwrap_or(1.0);
        return Err(Attempt::RetryAfter(delay));
    }
    if status >= 500 {
        return Err(Attempt::Failed(StorageError::Other(format!("Discord {status}"))));
    }
    if status >= 400 {
        let body: String = resp.text().await.unwrap_or_default().chars().take(200).collect();
        return Err(Attempt::Failed(StorageError::Permanent(format!("Discord {status} : {body}"))));
    }
    Ok(resp)
}

pub struct DiscordStorage {
    webhook: String,
    http: reqwest::Client,
    /// Un seul webhook : le cadencer évite surtout de déclencher des 429.
    lock: Mutex<()>,
    /// Délai de base et plafond des réessais (réglables pour les tests).
    delays: (Duration, Duration),
}

impl DiscordStorage {
    pub fn new(webhook: Option<&str>) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(120)).connect_timeout(Duration::from_secs(15)).build().expect("client Discord");
        DiscordStorage { webhook: webhook.unwrap_or("").trim().to_owned(), http, lock: Mutex::new(()), delays: (BASE_DELAY, MAX_DELAY) }
    }

    pub fn enabled(&self) -> bool {
        !self.webhook.is_empty()
    }

    /// Réessais espacés (backoff exponentiel) ; un 429 attend le délai demandé par Discord ; une erreur 4xx n'est pas retentée.
    async fn retry<T, F, Fut>(&self, mut call: F) -> Result<T, StorageError>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<T, Attempt>>,
    {
        let mut last = String::new();
        for attempt in 0..RETRIES {
            match call().await {
                Ok(v) => return Ok(v),
                Err(Attempt::RetryAfter(delay)) => {
                    last = "Discord limite le débit (429)".into();
                    tokio::time::sleep(Duration::from_secs_f64(delay + 0.1)).await;
                }
                Err(Attempt::Failed(e @ StorageError::Permanent(_))) => return Err(e),
                Err(Attempt::Failed(StorageError::Other(m))) => {
                    last = m;
                    tokio::time::sleep((self.delays.0 * 2u32.pow(attempt)).min(self.delays.1)).await;
                }
            }
        }
        Err(StorageError::Other(if last.is_empty() { "Échec du stockage".into() } else { last }))
    }

    pub async fn put_chunk(&self, data: Vec<u8>, filename: &str, index: usize) -> Result<Chunk, StorageError> {
        if !self.enabled() {
            return Err(StorageError::Other("Stockage Discord non configuré (DISCORD_STORAGE_WEBHOOK).".into()));
        }
        let _guard = self.lock.lock().await;
        self.retry(|| async {
            let part = Part::bytes(data.clone()).file_name(filename.to_owned()).mime_str("application/octet-stream").expect("type MIME");
            let resp = self
                .http
                .post(&self.webhook)
                .query(&[("wait", "true")])
                .multipart(Form::new().part("files[0]", part))
                .send()
                .await
                .map_err(|e| Attempt::Failed(StorageError::Other(e.without_url().to_string())))?;
            let message: Value = check(resp).await?.json().await.map_err(|e| Attempt::Failed(StorageError::Other(e.to_string())))?;
            let att = message.get("attachments").and_then(Value::as_array).and_then(|a| a.first()).ok_or_else(|| Attempt::Failed(StorageError::Other("Morceau envoyé mais aucune pièce jointe renvoyée.".into())))?;
            let url = att.get("url").and_then(Value::as_str).unwrap_or("").to_owned();
            let text = |v: Option<&Value>| v.map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default();
            Ok(Chunk { index, size: data.len(), message_id: text(message.get("id")), attachment_id: text(att.get("id")), expires_at: cdn_expiry(&url), url })
        })
        .await
    }

    /// Envoie des octets en mémoire en morceaux de `CHUNK_SIZE` (pochettes) ; en cas d'échec, rien ne reste dans le salon.
    pub async fn store_bytes(&self, data: &[u8], filename: &str) -> Result<Vec<Chunk>, StorageError> {
        let mut chunks: Vec<Chunk> = Vec::new();
        for part in data.chunks(CHUNK_SIZE) {
            match self.put_chunk(part.to_vec(), &format!("{filename}.part{}", chunks.len()), chunks.len()).await {
                Ok(c) => chunks.push(c),
                Err(e) => {
                    self.delete(&chunks).await;
                    return Err(e);
                }
            }
        }
        Ok(chunks)
    }

    /// Envoie un fichier en morceaux de `CHUNK_SIZE`. En cas d'échec, les morceaux déjà envoyés sont effacés (pas d'orphelins).
    pub async fn store_file(&self, path: &Path, filename: &str) -> Result<Vec<Chunk>, StorageError> {
        let mut file = tokio::fs::File::open(path).await.map_err(|e| StorageError::Other(e.to_string()))?;
        let mut chunks: Vec<Chunk> = Vec::new();
        loop {
            let mut part = vec![0u8; CHUNK_SIZE];
            let mut filled = 0;
            while filled < CHUNK_SIZE {
                let n = file.read(&mut part[filled..]).await.map_err(|e| StorageError::Other(e.to_string()))?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled == 0 {
                return Ok(chunks);
            }
            part.truncate(filled);
            match self.put_chunk(part, &format!("{filename}.part{}", chunks.len()), chunks.len()).await {
                Ok(c) => chunks.push(c),
                Err(e) => {
                    self.delete(&chunks).await;
                    return Err(e);
                }
            }
        }
    }

    /// URL CDN utilisable maintenant (rafraîchie si elle expire dans moins d'une minute).
    pub async fn fresh_url(&self, chunk: &mut Chunk) -> Result<String, StorageError> {
        if chunk.expires_at != 0.0 && chunk.expires_at - now_secs() > 60.0 {
            return Ok(chunk.url.clone());
        }
        let _guard = self.lock.lock().await;
        let attachment_id = chunk.attachment_id.clone();
        let url = self
            .retry(|| async {
                let resp = self.http.get(format!("{}/messages/{}", self.webhook, chunk.message_id)).send().await.map_err(|e| Attempt::Failed(StorageError::Other(e.without_url().to_string())))?;
                let message: Value = check(resp).await?.json().await.map_err(|e| Attempt::Failed(StorageError::Other(e.to_string())))?;
                for att in message.get("attachments").and_then(Value::as_array).into_iter().flatten() {
                    let id = att.get("id").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default();
                    if id == attachment_id {
                        return Ok(att.get("url").and_then(Value::as_str).unwrap_or("").to_owned());
                    }
                }
                Err(Attempt::Failed(StorageError::Other("Pièce jointe introuvable dans le salon Discord.".into())))
            })
            .await?;
        chunk.expires_at = cdn_expiry(&url);
        chunk.url = url.clone();
        Ok(url)
    }

    pub async fn read(&self, chunk: &mut Chunk) -> Result<Vec<u8>, StorageError> {
        let mut last = String::new();
        for attempt in 0..RETRIES {
            let url = self.fresh_url(chunk).await?;
            let outcome = match self.http.get(&url).send().await {
                Err(e) => Err(Attempt::Failed(StorageError::Other(e.without_url().to_string()))),
                Ok(resp) if matches!(resp.status().as_u16(), 403 | 404) => {
                    chunk.expires_at = 0.0; // lien périmé : le prochain essai en redemande un
                    Err(Attempt::Failed(StorageError::Other(format!("Discord {}", resp.status().as_u16()))))
                }
                Ok(resp) => match check(resp).await {
                    Ok(r) => r.bytes().await.map(|b| b.to_vec()).map_err(|e| Attempt::Failed(StorageError::Other(e.to_string()))),
                    Err(e) => Err(e),
                },
            };
            match outcome {
                Ok(bytes) => return Ok(bytes),
                Err(Attempt::RetryAfter(delay)) => {
                    last = "Discord limite le débit (429)".into();
                    tokio::time::sleep(Duration::from_secs_f64(delay + 0.1)).await;
                }
                Err(Attempt::Failed(e @ StorageError::Permanent(_))) => return Err(e),
                Err(Attempt::Failed(StorageError::Other(m))) => {
                    last = m;
                    tokio::time::sleep((self.delays.0 * 2u32.pow(attempt)).min(self.delays.1)).await;
                }
            }
        }
        Err(StorageError::Other(last))
    }

    /// Efface les messages (au mieux : un échec n'empêche pas le reste).
    pub async fn delete(&self, chunks: &[Chunk]) {
        for chunk in chunks {
            let _guard = self.lock.lock().await;
            match self.http.delete(format!("{}/messages/{}", self.webhook, chunk.message_id)).send().await {
                Ok(r) if !matches!(r.status().as_u16(), 200 | 204 | 404) => tracing::info!("Suppression du message Discord {} : {}", chunk.message_id, r.status().as_u16()),
                Ok(_) => {}
                Err(e) => tracing::info!("Suppression du message Discord {} impossible : {}", chunk.message_id, e.without_url()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as StdMutex};

    use axum::{
        Json, Router,
        extract::{Multipart, Path as AxPath, State},
        http::StatusCode,
        routing::{delete, get, post},
    };
    use serde_json::json;

    use super::*;

    #[derive(Default)]
    struct Fake {
        messages: StdMutex<Vec<(String, Vec<u8>)>>,
        limited: StdMutex<u32>,
        deleted: StdMutex<Vec<String>>,
        base: StdMutex<String>,
    }

    /// Faux Discord : stocke les pièces jointes, répond 429 une fois, renvoie des URL « signées » valables.
    async fn serve(fake: Arc<Fake>) -> String {
        let app = Router::new()
            .route("/hook", post(|State(f): State<Arc<Fake>>, mut mp: Multipart| async move {
                {
                    let mut limited = f.limited.lock().unwrap();
                    if *limited > 0 {
                        *limited -= 1;
                        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"retry_after": 0.01})));
                    }
                }
                let field = mp.next_field().await.unwrap().unwrap();
                let name = field.file_name().unwrap().to_owned();
                let data = field.bytes().await.unwrap().to_vec();
                let mut m = f.messages.lock().unwrap();
                m.push((name, data));
                let id = m.len();
                let ex = format!("{:x}", 4_000_000_000u64);
                (StatusCode::OK, Json(json!({"id": id.to_string(), "attachments": [{"id": format!("a{id}"), "url": format!("{}/cdn/{id}?ex={ex}", f.base.lock().unwrap())}]})))
            }))
            .route("/hook/messages/{id}", get(|State(f): State<Arc<Fake>>, AxPath(id): AxPath<String>| async move {
                let ex = format!("{:x}", 4_100_000_000u64);
                Json(json!({"attachments": [{"id": format!("a{id}"), "url": format!("{}/cdn/{id}?ex={ex}", f.base.lock().unwrap())}]}))
            }))
            .route("/hook/messages/{id}", delete(|State(f): State<Arc<Fake>>, AxPath(id): AxPath<String>| async move {
                f.deleted.lock().unwrap().push(id);
                StatusCode::NO_CONTENT
            }))
            .route("/cdn/{id}", get(|State(f): State<Arc<Fake>>, AxPath(id): AxPath<String>| async move {
                match f.messages.lock().unwrap().get(id.parse::<usize>().unwrap() - 1) {
                    Some((_, data)) => (StatusCode::OK, data.clone()),
                    None => (StatusCode::NOT_FOUND, Vec::new()),
                }
            }))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(fake.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        *fake.base.lock().unwrap() = base.clone();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        format!("{base}/hook")
    }

    #[tokio::test]
    async fn envoi_relecture_et_suppression() {
        let fake = Arc::new(Fake::default());
        *fake.limited.lock().unwrap() = 1; // le premier envoi est limité en débit (429) puis réussit
        let mut storage = DiscordStorage::new(Some(&serve(fake.clone()).await));
        storage.delays = (Duration::from_millis(1), Duration::from_millis(5));
        assert!(storage.enabled() && !DiscordStorage::new(Some("  ")).enabled());

        // Un fichier de 2 morceaux et demi : découpé en CHUNK_SIZE.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("t.m4a");
        let data: Vec<u8> = (0..(CHUNK_SIZE * 2 + 1000)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let mut chunks = storage.store_file(&file, "t.m4a").await.unwrap();
        assert_eq!((chunks.len(), chunks[0].size, chunks[2].size), (3, CHUNK_SIZE, 1000));
        assert_eq!(fake.messages.lock().unwrap()[1].0, "t.m4a.part1");
        assert_eq!(chunks[0].expires_at, 4_000_000_000.0);

        // Relecture : octets identiques ; une URL périmée est redemandée au message.
        let mut back = Vec::new();
        for c in &mut chunks {
            if c.index == 1 {
                c.expires_at = 1.0; // expirée : fresh_url redemande le message
            }
            back.extend(storage.read(c).await.unwrap());
        }
        assert_eq!(back, data);
        assert_eq!(chunks[1].expires_at, 4_100_000_000.0);

        // JSON compatible avec celui que Python a écrit en base.
        let json = serde_json::to_string(&chunks[0]).unwrap();
        assert!(json.starts_with(r#"{"index":0,"size":9961472,"message_id":"1","attachment_id":"a1","url":"#), "{json}");
        let python: Chunk = serde_json::from_str(r#"{"index": 0, "size": 5, "message_id": "9", "attachment_id": "8", "url": "http://x", "expires_at": 0.0}"#).unwrap();
        assert_eq!(python.message_id, "9");

        storage.delete(&chunks).await;
        assert_eq!(*fake.deleted.lock().unwrap(), ["1", "2", "3"]);
        // Message disparu côté Discord : lecture impossible, sans boucler à l'infini.
        let mut gone = Chunk { index: 0, size: 1, message_id: "99".into(), attachment_id: "a99".into(), url: String::new(), expires_at: 0.0 };
        assert!(storage.read(&mut gone).await.is_err());
    }
}
