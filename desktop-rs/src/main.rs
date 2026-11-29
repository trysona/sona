//! Sona pour Windows (prototype Tauri) : Sona web (dossier `web/`) dans une
//! fenêtre Windows, avec le pont `window.sonaDesktop` de l'app Electron.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_deep_link::DeepLinkExt;

const BRIDGE: &str = include_str!("bridge.js");

/// Les arguments désactivés sont ceux de Tauri (à redonner dès qu'on en ajoute).
/// Ensuite : zones de la page qui déplacent la fenêtre, musique sans clic, et
/// pas de ralentissement quand la fenêtre est cachée.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --enable-features=msWebView2EnableDraggableRegions \
    --autoplay-policy=no-user-gesture-required \
    --disable-background-timer-throttling --disable-renderer-backgrounding \
    --disable-backgrounding-occluded-windows";

/// Nom du PC dans Sona Connect : « DESKTOP-4F2K9QH » ne dit rien à personne.
fn device_name(host: &str) -> String {
    let upper = host.to_ascii_uppercase();
    let automatic = ["DESKTOP-", "LAPTOP-", "PC-", "WIN-"].iter().any(|prefix| {
        upper.strip_prefix(prefix).is_some_and(|rest| rest.len() >= 5 && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
    });
    if host.is_empty() || automatic { "PC Windows".into() } else { host.chars().take(40).collect() }
}

fn show(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn desktop_window(window: WebviewWindow, action: &str) {
    let _ = match action {
        "minimize" => window.minimize(),
        "maximize" if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        "maximize" => window.maximize(),
        // Fermer range dans la zone de notification : la musique continue.
        "close" => window.hide(),
        _ => Ok(()),
    };
}

#[tauri::command]
fn desktop_external(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = open::that_detached(url);
    }
}

/// État de lecture envoyé par la page. Prototype : seulement le titre de la fenêtre.
#[tauri::command]
fn desktop_state(window: WebviewWindow, state: Value) {
    let track = &state["track"];
    let title = match (track["title"].as_str(), track["artist"].as_str()) {
        (Some(t), Some(a)) => format!("{t} · {a} — Sona"),
        _ => "Sona".into(),
    };
    let _ = window.set_title(&title);
}

fn main() {
    tauri::Builder::default()
        // En premier : un second lancement (lien sona://) revient à la fenêtre ouverte.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show(app)))
        .plugin(tauri_plugin_deep_link::init())
        .invoke_handler(tauri::generate_handler![desktop_window, desktop_external, desktop_state])
        .setup(|app| {
            let info = json!({
                "version": app.package_info().version.to_string(),
                "platform": "win32",
                "acrylic": false,
                "server": "",
                "deviceName": device_name(&std::env::var("COMPUTERNAME").unwrap_or_default()),
                "dark": true,
            });
            let mut args = BROWSER_ARGS.to_string();
            // Vérification : inspecter la page par le protocole DevTools.
            if cfg!(feature = "inspect") {
                if let Ok(port) = std::env::var("SONA_CDP_PORT") {
                    args.push_str(&format!(" --remote-debugging-port={}", port.parse::<u16>()?));
                }
            }
            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Sona")
                .inner_size(1320.0, 860.0)
                .min_inner_size(940.0, 620.0)
                .decorations(false)
                .shadow(true)
                .use_https_scheme(true)
                .additional_browser_args(&args)
                .initialization_script(BRIDGE.replace("__INFO__", &info.to_string()))
                // La fenêtre ne quitte jamais Sona : le reste s'ouvre dans le navigateur.
                .on_navigation(|url| {
                    let ours = url.host_str() == Some("tauri.localhost");
                    if !ours {
                        desktop_external(url.as_str());
                    }
                    ours
                })
                .build()?;

            let handle = win.clone();
            win.on_window_event(move |event| match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = handle.hide();
                }
                WindowEvent::Resized(_) | WindowEvent::Focused(_) => {
                    let state = json!({
                        "maximized": handle.is_maximized().unwrap_or(false),
                        "fullscreen": handle.is_fullscreen().unwrap_or(false),
                        "focused": handle.is_focused().unwrap_or(true),
                    });
                    let _ = handle.emit("desktop:window", state);
                }
                _ => {}
            });

            // Retour de connexion `sona://auth/callback?…` : seul ce chemin est transmis à la page.
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    if url.scheme() == "sona" && url.host_str() == Some("auth") && url.path() == "/callback" && url.as_str().len() <= 2048 {
                        show(&handle);
                        let _ = handle.emit("desktop:deeplink", url.as_str());
                    }
                }
            });
            // Demandé à la main : `sona://` appartient sinon à l'app installée.
            if std::env::args().any(|a| a == "--register-protocol") {
                app.deep_link().register("sona")?;
            }

            let menu = Menu::with_items(app, &[
                &MenuItem::with_id(app, "open", "Ouvrir Sona", true, None::<&str>)?,
                &MenuItem::with_id(app, "toggle", "Lecture / pause", true, None::<&str>)?,
                &MenuItem::with_id(app, "next", "Suivant", true, None::<&str>)?,
                &MenuItem::with_id(app, "quit", "Quitter Sona", true, None::<&str>)?,
            ])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().cloned().ok_or("icône absente")?)
                .tooltip("Sona (prototype)")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show(app),
                    "quit" => app.exit(0),
                    action => {
                        let _ = app.emit("desktop:command", json!({ "action": action, "id": 0 }));
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("démarrage de Sona impossible");
}

#[cfg(test)]
mod tests {
    use super::device_name;

    #[test]
    fn nom_du_pc() {
        assert_eq!(device_name("DESKTOP-4F2K9QH"), "PC Windows");
        assert_eq!(device_name(""), "PC Windows");
        assert_eq!(device_name("PC-MAMAN"), "PC Windows"); // comme l'appli actuelle
        assert_eq!(device_name("PC-TV"), "PC-TV");
        assert_eq!(device_name("SALON"), "SALON");
    }
}
