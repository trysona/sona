//! Mises à jour : `latest.json` de la version « windows-native » du dépôt, installateur vérifié par SHA-256.
//! Rien n'y est publié tant que la variable WINDOWS_NATIVE_PUBLIE du dépôt n'est pas « oui ».

use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::api;

const RELEASE: &str = "https://github.com/trysona/sona/releases/download/windows-native/";

/// Numéro donné par la fabrication sur GitHub ; en local, celui du projet.
pub const VERSION: &str = match option_env!("SONA_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Deserialize, Clone, Debug)]
pub struct Latest {
    pub version: String,
    url: String,
    sha256: String,
}

fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let mut p: Vec<u64> = v.split('.').map(|x| x.parse().unwrap_or(0)).collect();
        p.resize(3, 0);
        p
    };
    parts(a) > parts(b)
}

/// Une version plus récente que la nôtre, s'il y en a une.
pub async fn check() -> Result<Option<Latest>, String> {
    let offline = |_| "GitHub injoignable.".to_string();
    let response = api::http().get(format!("{RELEASE}latest.json")).send().await.map_err(offline)?;
    match response.status().as_u16() {
        404 => return Ok(None),
        code if !response.status().is_success() => return Err(format!("Erreur {code}")),
        _ => {}
    }
    let latest: Latest = response.json().await.map_err(|_| "Fichier de mise à jour illisible.".to_string())?;
    Ok(Some(latest).filter(|l| newer(&l.version, VERSION)))
}

/// Seul un fichier de notre page de versions, à l'empreinte annoncée, est exécuté.
fn verified(latest: &Latest, bytes: &[u8]) -> bool {
    let digest: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    latest.url.starts_with(RELEASE) && !latest.url.contains("..") && latest.sha256.eq_ignore_ascii_case(&digest)
}

/// Télécharge puis lance l'installateur en silence ; l'appelant doit alors quitter.
pub async fn install(latest: &Latest) -> Result<(), String> {
    if !latest.url.starts_with(RELEASE) {
        return Err("Adresse de mise à jour inattendue.".into());
    }
    let failed = |_| "Téléchargement impossible.".to_string();
    let response = api::http().get(&latest.url).timeout(Duration::from_secs(300)).send().await.map_err(failed)?;
    let bytes = response.error_for_status().map_err(failed)?.bytes().await.map_err(failed)?;
    if !verified(latest, &bytes) {
        return Err("Le fichier téléchargé ne correspond pas à la version publiée : mise à jour annulée.".into());
    }
    let dir = std::env::temp_dir().join("Sona-natif");
    let file = dir.join("Sona-Rust-Setup.exe");
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, &bytes)).map_err(|e| e.to_string())?;
    std::process::Command::new(file).arg("/S").spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_et_empreinte() {
        assert!(newer("2.7.10", "2.7.9") && newer("2.7.1", "2.6.0") && !newer("2.6", "2.6.0"));
        let good = Latest { version: "9".into(), url: format!("{RELEASE}a.exe"), sha256: "2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824".into() };
        assert!(verified(&good, b"hello"));
        assert!(!verified(&good, b"autre"));
        assert!(!verified(&Latest { url: "https://exemple.invalid/a.exe".into(), ..good }, b"hello"));
    }
}
