//! Sona Connect : le PC apparaît parmi les appareils du compte, l'iPhone le voit et le pilote (même protocole
//! que la page web : `/connect/sync` en attente longue, plus un envoi immédiat à chaque changement ici).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::Notify;

use crate::api::{config, http, ApiError};
use crate::{live, MainWindow, Shared};

/// L'identifiant de cet appareil, gardé d'un lancement à l'autre.
pub fn device_id(dir: &Path) -> String {
    let file = dir.join("appareil.txt");
    if let Some(id) = std::fs::read_to_string(&file).ok().map(|s| s.trim().to_string()).filter(|s| s.len() >= 6) {
        return id;
    }
    let id = format!("pc-{:016x}", getrandom::u64().unwrap_or(0));
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&file, &id);
    id
}

async fn sync(shared: &Arc<Shared>, id: &str, token: &str, wait: u64) -> Result<Value, ApiError> {
    let claim = shared.claim.swap(false, std::sync::atomic::Ordering::SeqCst);
    let body = json!({
        "device_id": id, "name": live::device_name(shared), "kind": "desktop",
        "state": live::connect_state(shared), "claim": claim, "wait": wait,
    });
    let response = http()
        .post(format!("{}/connect/sync", config().server))
        .bearer_auth(token)
        .json(&body)
        .timeout(Duration::from_secs(wait + 20))
        .send()
        .await
        .map_err(|e| ApiError::Other(format!("Serveur injoignable : {e}")))?;
    match response.status().as_u16() {
        401 => Err(ApiError::Unauthorized),
        code if !response.status().is_success() => Err(ApiError::Other(format!("Connect : erreur {code}"))),
        _ => response.json().await.map_err(|e| ApiError::Other(format!("Connect : réponse illisible ({e})"))),
    }
}

/// Les commandes reçues partent vers le fil de l'interface, une par une et dans l'ordre.
fn deliver(window: &slint::Weak<MainWindow>, answer: &Value) {
    for command in answer["commands"].as_array().into_iter().flatten() {
        let text = command.to_string();
        let _ = window.upgrade_in_event_loop(move |ui| ui.invoke_remote_command(text.into()));
    }
}

/// Les deux boucles : écoute (le serveur répond dès qu'une commande arrive) et annonce des changements.
pub fn start(window: slint::Weak<MainWindow>, shared: Arc<Shared>, changed: Arc<Notify>, handle: &tokio::runtime::Handle) {
    let id = device_id(&shared.dir);
    {
        let (window, shared, id) = (window.clone(), shared.clone(), id.clone());
        handle.spawn(async move {
            loop {
                let Some(token) = shared.token().await else {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                };
                match sync(&shared, &id, &token, 25).await {
                    Ok(answer) => deliver(&window, &answer),
                    Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
                }
            }
        });
    }
    handle.spawn(async move {
        loop {
            changed.notified().await;
            // Plusieurs changements rapprochés : un seul envoi.
            tokio::time::sleep(Duration::from_millis(150)).await;
            if let Some(token) = shared.token().await {
                if let Ok(answer) = sync(&shared, &id, &token, 0).await {
                    deliver(&window, &answer);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiant_stable() {
        let dir = std::env::temp_dir().join(format!("sona-connect-{}", std::process::id()));
        let first = device_id(&dir);
        assert!(first.starts_with("pc-") && first.len() >= 6 && first.len() <= 64);
        assert_eq!(device_id(&dir), first);
        let _ = std::fs::remove_dir_all(dir);
    }
}
