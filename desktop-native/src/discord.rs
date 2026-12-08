//! Statut Discord « Écoute Sona » : parle au client Discord du PC par son tube nommé `discord-ipc-N`,
//! sans réseau. Repris de la version Tauri (desktop-rs/src/discord.rs).

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::watch;

/// Application Discord « Sona » : statut et logo pour tout le monde, sans réglage.
const APP_ID: &str = "1557013953190821979";
/// En pause depuis 5 min : plus de statut (comme Spotify).
const PAUSE_HIDE: Duration = Duration::from_secs(5 * 60);
const RETRY: Duration = Duration::from_secs(15);
const HANDSHAKE: i32 = 0;
const FRAME: i32 = 1;
const CLOSE: i32 = 2;
const PING: i32 = 3;
const PONG: i32 = 4;

#[derive(Default, Clone)]
struct Status {
    connected: bool,
    error: Option<String>,
}

#[derive(Default, Clone, PartialEq)]
struct Wanted {
    client_id: Option<String>,
    activity: Option<Value>,
}

pub struct Discord {
    wanted: watch::Sender<Wanted>,
    status: Arc<Mutex<Status>>,
    /// Début de la pause en cours.
    paused_at: Mutex<Option<std::time::Instant>>,
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn https(v: &Value) -> Option<&str> {
    v.as_str().filter(|u| u.starts_with("https://"))
}

/// Activité Discord pour un état de lecture (None : rien à montrer).
fn activity_for(state: &Value, now: i64) -> Option<Value> {
    let t = state.get("track").filter(|t| t.is_object())?;
    let paused = state["paused"].as_bool().unwrap_or(false);
    // Lecture sur un autre appareil (iPhone, site) : son nom au survol du logo.
    let place = match state["remoteDevice"].as_str() {
        Some(d) => format!("Sur {d}"),
        None => "Sur Sona pour Windows".into(),
    };
    let title = t["title"].as_str().filter(|s| !s.is_empty()).unwrap_or("Sona");
    let artist = cut(t["artist"].as_str().unwrap_or_default(), 100);
    let album = t["album"].as_str().filter(|s| !s.is_empty()).unwrap_or(title);
    let mut activity = json!({
        "type": 2, // « Écoute »
        "details": cut(title, 128),
        "assets": {
            "large_image": https(&t["cover_url"]).unwrap_or("sona"),
            "large_text": cut(album, 128),
            "small_image": "sona",
            "small_text": cut(&place, 128),
        },
        "instance": false,
    });
    let line = format!("{artist}{}", if paused { " · en pause" } else { "" });
    if !line.is_empty() {
        activity["state"] = cut(&line, 128).into();
    }
    // Boutons (vus par les autres) : page « J'écoute » en direct, et le titre.
    let buttons: Vec<Value> = [("listen", "Écouter avec moi"), ("track", "Écouter ce titre")]
        .iter()
        .filter_map(|(k, label)| https(&state["links"][*k]).map(|u| json!({ "label": label, "url": cut(u, 512) })))
        .collect();
    if !buttons.is_empty() {
        activity["buttons"] = buttons.into();
    }
    let duration = state["duration"].as_f64().filter(|d| *d > 0.0).or(t["duration_seconds"].as_f64()).unwrap_or(0.0);
    if !paused && duration > 0.0 {
        let start = now - (state["position"].as_f64().unwrap_or(0.0) * 1000.0).round() as i64;
        activity["timestamps"] = json!({ "start": start, "end": start + (duration * 1000.0).round() as i64 });
    }
    Some(activity)
}

/// Même statut à un cheveu près : les instants bougent un peu à chaque relevé,
/// on ne renvoie que si le titre change ou si la position saute (plus de 3 s).
fn same(a: &Option<Value>, b: &Option<Value>) -> bool {
    let strip = |v: &Option<Value>| {
        v.clone().map(|mut v| {
            let t = v.as_object_mut().and_then(|o| o.remove("timestamps"));
            (v, t.and_then(|t| t["start"].as_i64()))
        })
    };
    match (strip(a), strip(b)) {
        (None, None) => true,
        (Some((a, ta)), Some((b, tb))) => {
            a == b && match (ta, tb) {
                (Some(x), Some(y)) => (x - y).abs() < 3000,
                (None, None) => true,
                _ => false,
            }
        }
        _ => false,
    }
}

impl Discord {
    pub fn new() -> Discord {
        let (wanted, receiver) = watch::channel(Wanted::default());
        let status = Arc::new(Mutex::new(Status::default()));
        // À créer depuis le moteur réseau (`handle.enter()`).
        tokio::spawn(run(receiver, status.clone()));
        Discord { wanted, status, paused_at: Mutex::new(None) }
    }

    /// Activé avec un identifiant d'application (vide : celle de Sona).
    pub fn configure(&self, enabled: bool, client_id: &str) {
        let id = Some(client_id.trim()).filter(|s| !s.is_empty()).unwrap_or(APP_ID).to_string();
        let valid = (15..=25).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
        {
            let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
            status.error = (enabled && !valid).then(|| "Identifiant d'application Discord manquant ou invalide.".into());
        }
        let id = (enabled && valid).then_some(id);
        self.wanted.send_if_modified(|w| {
            let changed = w.client_id != id;
            w.client_id = id.clone();
            changed
        });
    }

    pub fn status(&self) -> Value {
        let status = self.status.lock().unwrap_or_else(|e| e.into_inner()).clone();
        json!({ "enabled": self.wanted.borrow().client_id.is_some(), "connected": status.connected, "error": status.error })
    }

    /// Nouvel état de lecture, appelé aussi régulièrement pendant la pause.
    pub fn update(&self, state: &Value) {
        let paused = state["track"].is_object() && state["paused"].as_bool().unwrap_or(false);
        let hidden = {
            let mut at = self.paused_at.lock().unwrap_or_else(|e| e.into_inner());
            if !paused {
                *at = None;
            }
            paused && at.get_or_insert_with(std::time::Instant::now).elapsed() >= PAUSE_HIDE
        };
        let activity = if hidden { None } else { activity_for(state, now_ms()) };
        self.wanted.send_if_modified(|w| {
            let changed = !same(&w.activity, &activity);
            if changed {
                w.activity = activity.clone();
            }
            changed
        });
    }
}

async fn write(pipe: &mut (impl AsyncWriteExt + Unpin), op: i32, data: &Value) -> std::io::Result<()> {
    let body = data.to_string().into_bytes();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(body.len() as i32).to_le_bytes());
    frame.extend_from_slice(&body);
    pipe.write_all(&frame).await
}

async fn read(pipe: &mut (impl AsyncReadExt + Unpin)) -> std::io::Result<(i32, Value)> {
    let op = pipe.read_i32_le().await?;
    let len = pipe.read_i32_le().await?;
    if !(0..=1 << 20).contains(&len) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; len as usize];
    pipe.read_exact(&mut body).await?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// Discord ouvert : un des dix tubes répond à la poignée de main.
async fn connect(client_id: &str) -> Option<NamedPipeClient> {
    for i in 0..10 {
        let Ok(mut pipe) = ClientOptions::new().open(format!(r"\\.\pipe\discord-ipc-{i}")) else { continue };
        if write(&mut pipe, HANDSHAKE, &json!({ "v": 1, "client_id": client_id })).await.is_ok() {
            return Some(pipe);
        }
    }
    None
}

async fn run(mut wanted: watch::Receiver<Wanted>, status: Arc<Mutex<Status>>) {
    let set = |connected: bool, error: Option<String>| {
        let mut s = status.lock().unwrap_or_else(|e| e.into_inner());
        s.connected = connected;
        s.error = error;
    };
    loop {
        let Some(client_id) = wanted.borrow_and_update().client_id.clone() else {
            status.lock().unwrap_or_else(|e| e.into_inner()).connected = false;
            if wanted.changed().await.is_err() {
                return;
            }
            continue;
        };
        let error = match connect(&client_id).await {
            None => Some("Discord n'est pas ouvert sur ce PC.".into()),
            Some(pipe) => session(pipe, &client_id, &mut wanted, &set).await,
        };
        let still_same = wanted.borrow().client_id.as_deref() == Some(&client_id);
        set(false, error.clone());
        if still_same {
            // Réessai dans 15 s, ou tout de suite si le réglage change.
            let retry = tokio::time::sleep(RETRY);
            tokio::pin!(retry);
            loop {
                tokio::select! {
                    _ = &mut retry => break,
                    changed = wanted.changed() => {
                        if changed.is_err() { return; }
                        if wanted.borrow().client_id.as_deref() != Some(&client_id) { break; }
                    }
                }
            }
        }
    }
}

/// Une connexion, jusqu'à sa fermeture (erreur renvoyée) ou un changement de réglage.
async fn session(
    pipe: NamedPipeClient,
    client_id: &str,
    wanted: &mut watch::Receiver<Wanted>,
    set: &impl Fn(bool, Option<String>),
) -> Option<String> {
    let (mut reader, mut writer) = tokio::io::split(pipe);
    // La lecture dans sa propre tâche : `read` ne supporte pas d'être interrompue au milieu d'un message.
    let (tx, mut messages) = tokio::sync::mpsc::channel(8);
    let reading = tokio::spawn(async move {
        while let Ok(message) = read(&mut reader).await {
            if tx.send(message).await.is_err() {
                break;
            }
        }
    });
    let mut ready = false;
    let mut error = None;
    let mut nonce = 0u64;
    loop {
        let push = tokio::select! {
            message = messages.recv() => match message {
                None => break,
                Some((PING, data)) => {
                    if write(&mut writer, PONG, &data).await.is_err() { break; }
                    false
                }
                Some((CLOSE, data)) => {
                    error = Some(match data["message"].as_str() {
                        Some(m) => format!("Discord refuse : {m}"),
                        None => "Discord a fermé la connexion.".into(),
                    });
                    break;
                }
                Some((_, data)) if data["evt"] == "READY" => {
                    ready = true;
                    set(true, None);
                    // Rien en lecture : rien à effacer non plus.
                    wanted.borrow_and_update().activity.is_some()
                }
                Some((_, data)) => {
                    if data["evt"] == "ERROR" {
                        set(ready, Some(format!("Discord : {}", data["data"]["message"].as_str().unwrap_or("erreur"))));
                    }
                    false
                }
            },
            changed = wanted.changed() => {
                if changed.is_err() || wanted.borrow().client_id.as_deref() != Some(client_id) { break; }
                ready
            }
        };
        if push {
            nonce += 1;
            let activity = wanted.borrow_and_update().activity.clone();
            let mut args = json!({ "pid": std::process::id() });
            if let Some(a) = activity {
                args["activity"] = a;
            }
            let message = json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce.to_string() });
            if write(&mut writer, FRAME, &message).await.is_err() {
                break;
            }
        }
    }
    reading.abort();
    error.or_else(|| Some("Discord n'est pas ouvert sur ce PC.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activite_titre_en_lecture() {
        let state = json!({
            "track": { "title": "Titre", "artist": "Artiste", "cover_url": "https://img/c.jpg" },
            "paused": false, "position": 10, "duration": 200,
            "links": { "track": "https://sona/t", "listen": "javascript:non" },
        });
        let a = activity_for(&state, 1_000_000).unwrap();
        assert_eq!(a["details"], "Titre");
        assert_eq!(a["state"], "Artiste");
        assert_eq!(a["assets"]["large_image"], "https://img/c.jpg");
        assert_eq!(a["timestamps"], json!({ "start": 990_000, "end": 1_190_000 }));
        assert_eq!(a["buttons"], json!([{ "label": "Écouter ce titre", "url": "https://sona/t" }]));
        assert!(same(&Some(a.clone()), &activity_for(&state, 1_002_000)));
        assert!(!same(&Some(a), &activity_for(&state, 1_004_000)));
    }

    #[test]
    fn pause_et_rien() {
        let state = json!({ "track": { "title": "T", "artist": "A" }, "paused": true, "remoteDevice": "iPhone", "duration": 100 });
        let a = activity_for(&state, 0).unwrap();
        assert_eq!(a["state"], "A · en pause");
        assert_eq!(a["assets"]["small_text"], "Sur iPhone");
        assert!(a.get("timestamps").is_none());
        assert!(activity_for(&json!({ "track": null }), 0).is_none());
    }
}
