//! Playlist Spotify complète : par son lien, Spotify n'en donne que 100 titres.
//! Exportify (exportify.net) s'ouvre dans sa propre fenêtre, sans aucun accès à
//! l'app ; son export est lancé et le fichier CSV intercepté.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::webview::DownloadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::oneshot;

const LABEL: &str = "spotify";

type Slot = Arc<Mutex<Option<oneshot::Sender<Option<String>>>>>;

/// La première réponse gagne : le fichier, ou rien si la fenêtre est fermée avant.
fn finish(slot: &Slot, csv: Option<String>) {
    if let Some(sender) = slot.lock().ok().and_then(|mut s| s.take()) {
        let _ = sender.send(csv);
    }
}

/// Le script injecté, pour un identifiant Spotify et rien d'autre.
fn script(id: &str) -> Option<String> {
    let valid = !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then(|| include_str!("spotify.js").replace("__PLAYLIST__", id))
}

/// Le contenu du fichier d'Exportify, ou `None` si la fenêtre est fermée sans export.
#[tauri::command]
pub async fn desktop_spotify_export(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let script = script(&id).ok_or("Playlist Spotify invalide")?;
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    // Son propre profil : la session Spotify reste d'une fois sur l'autre.
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(LABEL);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("playlist.csv");
    let (sender, receiver) = oneshot::channel();
    let slot: Slot = Arc::new(Mutex::new(Some(sender)));
    let (downloaded, handle) = (slot.clone(), app.clone());
    let url = "https://exportify.net/".parse().map_err(|_| "Adresse invalide")?;
    let window = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url))
        .title("Spotify : récupération de ta playlist")
        .inner_size(720.0, 760.0)
        .data_directory(dir)
        .initialization_script(script)
        .on_download(move |_, event| {
            match event {
                DownloadEvent::Requested { destination, .. } => *destination = file.clone(),
                DownloadEvent::Finished { success, .. } => {
                    let csv = success.then(|| std::fs::read_to_string(&file).ok()).flatten();
                    let _ = std::fs::remove_file(&file);
                    if csv.is_some() {
                        finish(&downloaded, csv);
                        let handle = handle.clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            if let Some(w) = handle.get_webview_window(LABEL) {
                                let _ = w.destroy();
                            }
                        });
                    }
                }
                _ => {}
            }
            true
        })
        .build()
        .map_err(|e| e.to_string())?;
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            finish(&slot, None);
        }
    });
    Ok(receiver.await.unwrap_or(None))
}

#[cfg(test)]
mod tests {
    #[test]
    fn seul_un_identifiant_entre_dans_le_script() {
        assert!(super::script("37i9dQZF1DXcBWIGoYBM5M").is_some_and(|s| s.contains("const id = \"37i9dQZF1DXcBWIGoYBM5M\"")));
        for bad in ["", "a\"; alert(1); //", "../x", &"a".repeat(41)] {
            assert!(super::script(bad).is_none(), "{bad}");
        }
    }
}
