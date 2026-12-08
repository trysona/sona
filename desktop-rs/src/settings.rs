//! Réglages de l'app : même fichier et mêmes clés que l'app Electron
//! (`%APPDATA%\Sona\settings.json`, lu aussi par le plugin Stream Deck).
//! Rien de secret côté compte : la session reste dans le stockage de la page.

use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{json, Map, Value};

pub struct Settings {
    file: PathBuf,
    values: Mutex<Map<String, Value>>,
}

fn defaults() -> Value {
    json!({
        "closeToTray": true, "launchAtLogin": false,
        "remoteEnabled": true, "remotePort": 7650, "remoteKey": "",
        "serverUrl": "", "deviceName": "",
        "bounds": null, "maximized": false, "miniBounds": null, "trayHintShown": false,
        "discordEnabled": true, "discordClientId": "",
        "shortcuts": {},
        "pauseOnLock": true, "resumeOnUnlock": true, "pauseOnHeadphones": true,
        "gameMode": true, "micWatch": true,
        "coverWallpaper": false, "wallpaperOriginal": null,
        "taskbarProgress": true,
    })
}

impl Settings {
    pub fn load(dir: PathBuf) -> Self {
        let file = dir.join("settings.json");
        let saved: Map<String, Value> =
            std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut values = defaults().as_object().cloned().unwrap_or_default();
        let had_default_app = saved.contains_key("discordDefaultApp");
        values.extend(saved);
        let settings = Settings { file, values: Mutex::new(values) };
        // Avant l'application Discord de Sona, le statut restait coupé tant qu'on n'avait pas créé la sienne.
        if !had_default_app {
            if settings.str("discordClientId").is_empty() {
                settings.set("discordEnabled", true);
            }
            settings.set("discordDefaultApp", true);
        }
        if settings.str("remoteKey").is_empty() {
            settings.set("remoteKey", new_key());
        }
        settings
    }

    pub fn get(&self, key: &str) -> Value {
        self.values.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned().unwrap_or(Value::Null)
    }

    pub fn bool(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }

    pub fn str(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or_default().to_string()
    }

    /// Écrit tout de suite, par renommage : un arrêt brutal ne laisse jamais un fichier à moitié écrit.
    pub fn set(&self, key: &str, value: impl Into<Value>) {
        let mut values = self.values.lock().unwrap_or_else(|e| e.into_inner());
        values.insert(key.to_string(), value.into());
        let Ok(text) = serde_json::to_vec_pretty(&*values) else { return };
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.file.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.file);
        }
    }
}

/// Clé d'association de la télécommande : 128 bits, lisible dans une adresse.
fn new_key() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 22];
    getrandom::fill(&mut bytes).expect("générateur aléatoire de Windows");
    bytes.iter().map(|b| ALPHABET[(b & 63) as usize] as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garde_les_cles_inconnues_et_cree_la_cle() {
        let dir = std::env::temp_dir().join(format!("sona-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.json"), r#"{"remotePort": 9000, "iphoneAuto": false}"#).unwrap();
        let s = Settings::load(dir.clone());
        assert_eq!(s.get("remotePort"), 9000);
        assert_eq!(s.get("iphoneAuto"), false);
        assert!(s.bool("closeToTray"));
        assert_eq!(s.str("remoteKey").len(), 22);
        let again = Settings::load(dir.clone());
        assert_eq!(again.str("remoteKey"), s.str("remoteKey"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
