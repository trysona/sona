//! Mises à jour (port de updater.js) : `latest.json` de la version « windows » du
//! dépôt, lu au démarrage, au retour sur la fenêtre puis toutes les 2 minutes ; installateur vérifié par SHA-256.

use std::io::Write;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};

use crate::App;

const MANIFEST_URL: &str = "https://github.com/trysona/sona/releases/download/windows/latest.json";
const RELEASE_PAGE: &str = "https://github.com/trysona/sona/releases/tag/windows";
/// Au retour sur le PC ou sur la fenêtre : pas plus souvent que ça.
const AGAIN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Updater {
    state: Mutex<State>,
}

#[derive(Default, Clone)]
struct State {
    latest: Value,
    available: bool,
    checking: bool,
    last_check: Option<(Instant, u64)>,
    downloading: Option<f64>,
    error: Option<String>,
}

/// Compare deux numéros de version (1.0.9 < 1.0.10).
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| -> Vec<u64> {
        v.split(['.', '-', '+', ' ']).map(|x| x.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
    };
    let (mut a, mut b) = (parts(a), parts(b));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a.cmp(&b)
}

/// Pas d'installateur à relancer : on ouvre la page de téléchargement.
fn portable() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| !d.join("uninstall.exe").exists())).unwrap_or(true)
}

fn lock(app: &AppHandle) -> std::sync::MutexGuard<'_, State> {
    app.state::<App>().inner().updater.state.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn snapshot(app: &AppHandle) -> Value {
    let s = lock(app).clone();
    let settings = &app.state::<App>().settings;
    json!({
        "current": app.package_info().version.to_string(),
        "latest": s.latest, "available": s.available, "checking": s.checking,
        "lastCheck": s.last_check.map(|(_, ms)| ms), "downloading": s.downloading, "error": s.error,
        "portable": portable(),
        "autoCheck": settings.get("updatesCheck") != false,
        "autoInstall": settings.bool("updatesInstall"),
    })
}

fn push(app: &AppHandle) {
    let _ = app.emit("desktop:updates", snapshot(app));
}

async fn fetch_latest() -> Result<Value, String> {
    let offline = || "Impossible de joindre GitHub : vérifie ta connexion Internet, puis réessaie.".to_string();
    let stamp = crate::now_ms();
    let response = reqwest::get(format!("{MANIFEST_URL}?t={stamp}")).await.map_err(|_| offline())?;
    match response.status().as_u16() {
        404 => return Err("Aucune version publiée pour l'instant.".into()),
        code if !response.status().is_success() => return Err(format!("Serveur de mises à jour indisponible (code {code}).")),
        _ => {}
    }
    let latest: Value = response.json().await.map_err(|_| "Fichier de mise à jour illisible.".to_string())?;
    if latest["version"].is_string() && latest["setup"]["url"].is_string() {
        Ok(latest)
    } else {
        Err("Fichier de mise à jour illisible.".into())
    }
}

pub async fn check(app: AppHandle, manual: bool) {
    {
        let mut s = lock(&app);
        if s.checking {
            return;
        }
        s.checking = true;
        s.error = None;
    }
    push(&app);
    let result = fetch_latest().await;
    let current = app.package_info().version.to_string();
    let mut install_now = false;
    {
        let state = app.state::<App>();
        let mut s = lock(&app);
        s.checking = false;
        s.last_check = Some((Instant::now(), crate::now_ms()));
        match result {
            Err(e) => s.error = manual.then_some(e),
            Ok(latest) => {
                let version = latest["version"].as_str().unwrap_or_default().to_string();
                s.available = compare_versions(&version, &current).is_gt();
                s.latest = latest;
                if s.available {
                    if !manual && state.settings.bool("updatesInstall") && !portable() {
                        install_now = true;
                    } else if state.settings.str("updatesAnnounced") != version {
                        state.settings.set("updatesAnnounced", version.clone());
                        let body = if let Some(notes) = s.latest["notes"].as_str().filter(|n| !n.is_empty()) {
                            notes
                        } else if portable() {
                            "Télécharge la nouvelle version portable depuis Réglages › Sona pour Windows."
                        } else {
                            "Réglages › Sona pour Windows › Mettre à jour (une minute, Sona redémarre)."
                        };
                        crate::shell::notify(&app, &format!("Sona {version} est disponible"), body);
                    }
                }
            }
        }
    }
    push(&app);
    if install_now {
        tauri::async_runtime::spawn(async move {
            let _ = install(app).await;
        });
    }
}

/// Télécharge l'installateur, vérifie son empreinte, le lance en silence et quitte.
pub async fn install(app: AppHandle) -> Result<(), String> {
    if portable() {
        let _ = open::that_detached(RELEASE_PAGE);
        return Ok(());
    }
    if lock(&app).downloading.is_some() {
        return Ok(());
    }
    // La version connue a pu être remplacée depuis : on relit avant de télécharger.
    let fresh = fetch_latest().await?;
    lock(&app).latest = fresh;
    let latest = {
        let mut s = lock(&app);
        if s.downloading.is_some() {
            return Ok(());
        }
        let url = s.latest["setup"]["url"].as_str().unwrap_or_default();
        if !url.starts_with("https://") {
            return Err("Aucune mise à jour à installer.".into());
        }
        s.downloading = Some(0.0);
        s.error = None;
        s.latest.clone()
    };
    push(&app);
    let result = download(&app, &latest).await;
    match &result {
        Ok(()) => app.exit(0),
        Err(e) => {
            let mut s = lock(&app);
            s.downloading = None;
            s.error = Some(e.clone());
        }
    }
    push(&app);
    result
}

async fn download(app: &AppHandle, latest: &Value) -> Result<(), String> {
    let version: String = latest["version"].as_str().unwrap_or_default().chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let dir = std::env::temp_dir().join("Sona");
    let dest = dir.join(format!("Sona-Setup-{version}.exe"));
    let disk = |e: std::io::Error| format!("Écriture impossible : {e}");
    std::fs::create_dir_all(&dir).map_err(disk)?;
    let net = |e: reqwest::Error| format!("Téléchargement impossible : {e}");
    let url = latest["setup"]["url"].as_str().unwrap_or_default();
    let mut response = reqwest::get(url).await.map_err(net)?.error_for_status().map_err(net)?;
    let total = response.content_length().or(latest["setup"]["size"].as_u64()).unwrap_or(0);
    let mut file = std::fs::File::create(&dest).map_err(disk)?;
    let mut hash = Sha256::new();
    let (mut received, mut last) = (0u64, Instant::now());
    while let Some(chunk) = response.chunk().await.map_err(net)? {
        hash.update(&chunk);
        received += chunk.len() as u64;
        file.write_all(&chunk).map_err(disk)?;
        if total > 0 && last.elapsed() > Duration::from_millis(150) {
            last = Instant::now();
            lock(app).downloading = Some(received as f64 / total as f64);
            push(app);
        }
    }
    drop(file);
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !latest["setup"]["sha256"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&digest)) {
        let _ = std::fs::remove_file(&dest);
        return Err("Le fichier téléchargé ne correspond pas à la version publiée : mise à jour annulée.".into());
    }
    lock(app).downloading = Some(1.0);
    push(app);
    // L'installateur ferme l'ancienne version, s'installe au même endroit et relance Sona (--force-run,
    // comme l'app Electron : la même commande installe les deux).
    std::process::Command::new(&dest).args(["/S", "--force-run"]).spawn().map_err(disk)?;
    Ok(())
}

fn auto(app: &AppHandle) -> bool {
    crate::released(app) && app.state::<App>().settings.get("updatesCheck") != false
}

/// Réveil du PC, fenêtre rouverte : on revérifie si la dernière recherche date un peu.
pub fn maybe_check(app: &AppHandle) {
    if auto(app) && lock(app).last_check.is_none_or(|(at, _)| at.elapsed() > AGAIN) {
        tauri::async_runtime::spawn(check(app.clone(), false));
    }
}

pub fn init(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut wait = Duration::from_secs(5);
        loop {
            tokio::time::sleep(wait).await;
            wait = Duration::from_secs(120);
            if auto(&app) {
                check(app.clone(), false).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::compare_versions;
    use std::cmp::Ordering::*;

    #[test]
    fn numeros_de_version() {
        assert_eq!(compare_versions("1.0.9", "1.0.10"), Less);
        assert_eq!(compare_versions("2.5.200", "2.5.199"), Greater);
        assert_eq!(compare_versions("2.5", "2.5.0"), Equal);
        assert_eq!(compare_versions("3.0.0-beta", "2.9"), Greater);
    }
}
