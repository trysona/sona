//! Les réglages du lecteur gardés d'un lancement à l'autre.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(default)]
pub struct Prefs {
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: bool,
    /// Taille de la fenêtre (0 : celle par défaut).
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { volume: 0.8, shuffle: false, repeat: false, width: 0.0, height: 0.0, maximized: false }
    }
}

impl Prefs {
    /// Une taille plus petite que le minimum de la fenêtre (réduite, jamais montrée) n'est pas retenue.
    pub fn remember(&mut self, width: f32, height: f32, maximized: bool) {
        self.maximized = maximized;
        if !maximized && self.fits(width, height) {
            (self.width, self.height) = (width, height);
        }
    }

    pub fn fits(&self, width: f32, height: f32) -> bool {
        (940.0..=8000.0).contains(&width) && (620.0..=8000.0).contains(&height)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taille_de_fenetre_retenue() {
        let mut prefs = Prefs::default();
        prefs.remember(1500.0, 900.0, false);
        prefs.remember(0.0, 0.0, false);
        prefs.remember(2560.0, 1400.0, true);
        assert_eq!((prefs.width, prefs.height, prefs.maximized), (1500.0, 900.0, true));
        // Un ancien fichier, sans taille, garde les réglages par défaut.
        let old: Prefs = serde_json::from_str(r#"{"volume":0.5}"#).unwrap();
        assert!(!old.fits(old.width, old.height));
    }
}
