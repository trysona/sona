//! Les réglages du lecteur gardés d'un lancement à l'autre.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(default)]
pub struct Prefs {
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { volume: 0.8, shuffle: false, repeat: false }
    }
}

pub fn load(dir: &Path) -> Prefs {
    std::fs::read(dir.join("lecteur.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(dir: &Path, prefs: Prefs) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(text) = serde_json::to_vec(&prefs) {
        let _ = std::fs::write(dir.join("lecteur.json"), text);
    }
}
