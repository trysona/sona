//! La coquille de l'app : fenêtre, zone de notification, barre des tâches,
//! mini-lecteur, raccourcis, notifications et état de lecture (port de main.js).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::menu::{IconMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::NewWindowResponse;
use tauri::window::{Effect, EffectsBuilder, ProgressBarState, ProgressBarStatus};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::win::{self, ThumbButton};
use crate::media;
use crate::{lock, App};

const BRIDGE: &str = include_str!("bridge.js");

/// Les fonctions désactivées sont celles de Tauri (à redonner dès qu'on en ajoute).
/// Ensuite : zones de la page qui déplacent la fenêtre, musique sans clic, et
/// pas de ralentissement quand la fenêtre est cachée. `HardwareMediaKeyHandling` est coupé : le moteur
/// n'ouvre plus sa propre séance dans le panneau multimédia de Windows (« msedgewebview2.exe »),
/// Sona s'y présente lui-même (media.rs).
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,HardwareMediaKeyHandling \
    --enable-features=msWebView2EnableDraggableRegions \
    --autoplay-policy=no-user-gesture-required \
    --disable-background-timer-throttling --disable-renderer-backgrounding \
    --disable-backgrounding-occluded-windows";

pub const ACTIONS: [(&str, &str); 8] = [
    ("toggle", "Lecture / pause"),
    ("next", "Titre suivant"),
    ("previous", "Titre précédent"),
    ("volumeUp", "Volume +"),
    ("volumeDown", "Volume −"),
    ("volumePreset", "Volume : préréglage suivant"),
    ("like", "J'aime"),
    ("show", "Afficher Sona"),
];

pub const JUMP_ACTIONS: [(&str, &str); 4] =
    [("toggle", "Lecture / pause"), ("next", "Titre suivant"), ("previous", "Titre précédent"), ("mini", "Mini-lecteur")];

/// Vrai verre dépoli de Windows (acrylique) : Windows 11 22H2 et plus.
pub fn acrylic() -> bool {
    windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_string("CurrentBuildNumber"))
        .ok()
        .and_then(|b| b.parse::<u32>().ok())
        .is_some_and(|b| b >= 22621)
}

/// Nom du PC dans Sona Connect : « DESKTOP-4F2K9QH » ne dit rien à personne.
fn automatic_name(host: &str) -> bool {
    let upper = host.to_ascii_uppercase();
    ["DESKTOP-", "LAPTOP-", "PC-", "WIN-"].iter().any(|prefix| {
        upper.strip_prefix(prefix).is_some_and(|rest| rest.len() >= 5 && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
    })
}

fn pick_name(custom: &str, host: &str) -> String {
    if !custom.trim().is_empty() {
        custom.trim().chars().take(60).collect()
    } else if host.is_empty() || automatic_name(host) {
        "PC Windows".into()
    } else {
        host.chars().take(40).collect()
    }
}

pub fn device_name(app: &AppHandle) -> String {
    pick_name(&app.state::<App>().settings.str("deviceName"), &std::env::var("COMPUTERNAME").unwrap_or_default())
}

// ── Commandes vers la page (Stream Deck, mini-lecteur, barre des tâches) ─

/// Demande une action à la page sans attendre sa réponse.
pub fn send_command(app: &AppHandle, mut body: Value) {
    body["id"] = 0.into();
    let _ = app.emit_to("main", "desktop:command", body);
}

pub fn control(app: &AppHandle, action: &str) {
    send_command(app, json!({ "action": action }));
}

/// Demande une action à la page et attend sa réponse. Jamais depuis le fil de l'interface.
pub fn page_command(app: &AppHandle, mut body: Value, timeout: Duration) -> Result<Value, String> {
    if app.get_webview_window("main").is_none() {
        return Err("Sona est fermé sur le PC.".into());
    }
    let state = app.state::<App>();
    let id = state.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = std::sync::mpsc::channel();
    lock(&state.pending).insert(id, tx);
    body["id"] = id.into();
    let _ = app.emit_to("main", "desktop:command", body);
    let result = rx.recv_timeout(timeout).unwrap_or_else(|_| Err("Sona ne répond pas.".into()));
    lock(&state.pending).remove(&id);
    result
}

// ── État de lecture ────────────────────────────────────────────────────

/// L'état, position remise à l'heure (elle avance toute seule pendant la lecture).
fn advance(mut live: Value, elapsed: f64) -> Value {
    let mut position = live["position"].as_f64().unwrap_or(0.0);
    if live["paused"].as_bool() != Some(true) && live["track"].is_object() {
        position += elapsed;
    }
    if let Some(duration) = live["duration"].as_f64().filter(|d| *d > 0.0) {
        position = position.min(duration);
    }
    live["position"] = position.into();
    live
}

/// La file, les autres appareils et les paroles mot à mot ne servent qu'à la télécommande.
fn summary(state: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for key in ["track", "position", "duration", "paused", "remoteDevice", "volume", "liked", "links"] {
        if let Some(value) = state.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    Value::Object(out)
}

fn snapshot(app: &AppHandle, select: fn(&Value) -> Value) -> Value {
    let now = lock(&app.state::<App>().now).clone();
    match now {
        Some((state, at)) => advance(select(&state), at.elapsed().as_secs_f64()),
        None => json!({ "track": null }),
    }
}

pub fn playback(app: &AppHandle) -> Value {
    snapshot(app, summary)
}

pub fn live_state(app: &AppHandle) -> Value {
    let mut live = snapshot(app, Value::clone);
    live["device"] = device_name(app).into();
    live
}

pub fn refresh_playback(app: &AppHandle) {
    let live = playback(app);
    if !live["track"].is_object() {
        return;
    }
    app.state::<App>().discord.update(&live);
    // Les changements de pause, de thème et de réglages sont déjà appliqués dès leur réception.
    if live["paused"] != true {
        taskbar_from(app, false, &live);
    }
}

/// Nouvel état envoyé par la page : tout ce qui l'affiche est mis à jour.
pub fn report(app: &AppHandle, state: Value) {
    let app_state = app.state::<App>();
    let valid = state.is_object();
    let mut live = if valid { advance(state, 0.0) } else { json!({ "track": null }) };
    live["device"] = device_name(app).into();
    let live = Arc::new(live);
    *lock(&app_state.now) = valid.then(|| (Arc::clone(&live), Instant::now()));
    if let Some(remote) = &*lock(&app_state.remote) {
        remote.broadcast(&live);
    }
    if let Some(mini) = app.get_webview_window("mini") {
        let _ = mini.emit_to("mini", "mini:state", summary(&live));
    }
    if let Some(media) = &*lock(&app_state.media) {
        if let Err(e) = media.update(&live) {
            eprintln!("panneau multimédia : {e}");
        }
    }
    app_state.discord.update(&live);
    app_state.wallpaper.update(&live, || {
        let monitor = app.get_webview_window("main")?.primary_monitor().ok()??;
        Some((monitor.size().width, monitor.size().height))
    });
    tray_from(app, false, &live);
    taskbar_from(app, false, &live);
    if let Some(win) = app.get_webview_window("main") {
        let title = match (live["track"]["title"].as_str(), live["track"]["artist"].as_str()) {
            (Some(t), Some(a)) => format!("{t} · {a} — Sona"),
            _ => "Sona".into(),
        };
        let _ = win.set_title(&title);
    }
}

// ── Notifications ──────────────────────────────────────────────────────

/// Notification Windows ; un clic ramène Sona. En mode jeu : rien par-dessus le jeu.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if app.state::<App>().game_active.load(Ordering::SeqCst) {
        return;
    }
    // Sans installateur, Windows ne connaît pas l'identifiant de Sona : celui de PowerShell dépanne.
    let id = if crate::released(app) { app.config().identifier.as_str() } else { tauri_winrt_notification::Toast::POWERSHELL_APP_ID };
    let handle = app.clone();
    let _ = tauri_winrt_notification::Toast::new(id)
        .title(title)
        .text1(body)
        .on_activated(move |_| {
            show(&handle);
            Ok(())
        })
        .show();
}

// ── Fenêtre principale ─────────────────────────────────────────────────

pub fn show(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        update_taskbar(app, true);
    }
}

fn light_theme(app: &AppHandle) -> bool {
    app.get_webview_window("main").and_then(|w| w.theme().ok()) == Some(Theme::Light)
}

/// Zones de travail des écrans, en pixels logiques : (x, y, largeur, hauteur).
fn work_areas(win: &WebviewWindow) -> Vec<(f64, f64, f64, f64)> {
    win.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let (s, a) = (m.scale_factor(), m.work_area());
            (a.position.x as f64 / s, a.position.y as f64 / s, a.size.width as f64 / s, a.size.height as f64 / s)
        })
        .collect()
}

/// Assez de la fenêtre reste visible sur un des écrans.
fn visible_on(areas: &[(f64, f64, f64, f64)], (x, y, w, h): (f64, f64, f64, f64)) -> bool {
    let _ = h;
    areas.iter().any(|&(ax, ay, aw, ah)| x < ax + aw - 80.0 && x + w > ax + 80.0 && y >= ay - 10.0 && y < ay + ah - 80.0)
}

fn saved_bounds(value: &Value) -> Option<(f64, f64, f64, f64)> {
    Some((value["x"].as_f64()?, value["y"].as_f64()?, value["width"].as_f64()?, value["height"].as_f64()?))
}

/// Une taille retenue qui remplit ou dépasse l'écran (écran changé, ancien défaut)
/// est ignorée : « restaurer » ne changerait rien de visible.
fn fits(areas: &[(f64, f64, f64, f64)], (_, _, w, h): (f64, f64, f64, f64)) -> bool {
    areas.iter().any(|&(_, _, aw, ah)| w <= aw && h <= ah && (w < aw || h < ah))
}

/// Taille minimale jamais plus grande que l'écran (petit écran ou zoom 125-150 %).
/// Seulement quand elle change, jamais agrandie ni en plein écran : sous Windows,
/// la reposer redimensionne la fenêtre et casse l'agrandissement en cours.
fn fit_minimum(win: &WebviewWindow) {
    if win.is_maximized().unwrap_or(true) || win.is_fullscreen().unwrap_or(true) {
        return;
    }
    if let Ok(Some(m)) = win.current_monitor() {
        let size = m.work_area().size.to_logical::<f64>(m.scale_factor());
        let wanted = (size.width.min(940.0), size.height.min(620.0));
        let state = win.state::<App>();
        let changed = std::mem::replace(&mut *lock(&state.min_size), wanted) != wanted;
        if changed {
            let _ = win.set_min_size(Some(LogicalSize::new(wanted.0, wanted.1)));
        }
    }
}

/// Note la taille et la place de la fenêtre (appelé régulièrement et à la fermeture).
pub fn save_bounds(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let state = app.state::<App>();
    if !state.bounds_dirty.swap(false, Ordering::SeqCst) {
        return;
    }
    if win.is_maximized().unwrap_or(false) || win.is_minimized().unwrap_or(true) || win.is_fullscreen().unwrap_or(true) || !win.is_visible().unwrap_or(false) {
        return;
    }
    if let (Ok(scale), Ok(pos), Ok(size)) = (win.scale_factor(), win.outer_position(), win.inner_size()) {
        let (pos, size) = (pos.to_logical::<f64>(scale), size.to_logical::<f64>(scale));
        state.settings.set("bounds", json!({ "x": pos.x.round(), "y": pos.y.round(), "width": size.width.round(), "height": size.height.round() }));
    }
}

pub fn toggle_fullscreen(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let state = app.state::<App>();
    if win.is_fullscreen().unwrap_or(false) {
        let _ = win.set_fullscreen(false);
        if state.was_maximized.swap(false, Ordering::SeqCst) {
            let _ = win.maximize();
        }
    } else {
        // Le plein écran ressort exactement comme on y était entré.
        let maximized = win.is_maximized().unwrap_or(false);
        state.was_maximized.store(maximized, Ordering::SeqCst);
        if maximized {
            let _ = win.unmaximize();
        }
        let _ = win.set_fullscreen(true);
    }
}

fn close_requested(app: &AppHandle) {
    let state = app.state::<App>();
    state.bounds_dirty.store(true, Ordering::SeqCst);
    save_bounds(app);
    if !state.settings.bool("closeToTray") {
        app.exit(0);
        return;
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
        win::thumb_buttons_lost();
    }
    if !state.settings.bool("trayHintShown") {
        state.settings.set("trayHintShown", true);
        notify(app, "Sona continue en arrière-plan", "La musique continue. Sona est dans la zone de notification, à côté de l'horloge.");
    }
}

/// Les arguments du moteur web, les mêmes pour toutes les fenêtres (même profil).
fn browser_args() -> String {
    let mut args = BROWSER_ARGS.to_string();
    // Vérification pendant le développement : inspecter la page par le protocole DevTools.
    if cfg!(feature = "inspect") {
        if let Some(port) = std::env::var("SONA_CDP_PORT").ok().and_then(|p| p.parse::<u16>().ok()) {
            args.push_str(&format!(" --remote-debugging-port={port}"));
        }
    }
    args
}

pub fn create_window(app: &AppHandle, hidden: bool) -> tauri::Result<()> {
    let state = app.state::<App>();
    let info = json!({
        "version": app.package_info().version.to_string(),
        "platform": "win32",
        "acrylic": acrylic(),
        "server": state.settings.str("serverUrl"),
        "deviceName": device_name(app),
        "dark": true,
    });
    // Premier démarrage après l'app Electron : sa session et ses réglages sont repris avant que la page se lance.
    let old_storage = (crate::released(app) && !state.settings.bool("storageImported"))
        .then(|| crate::legacy::read(&crate::data_dir(app).join("Local Storage").join("leveldb")))
        .filter(|values| !values.is_empty());
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()));
    if let Some(values) = old_storage {
        builder = builder.initialization_script(crate::legacy::script(&values));
    }
    let win = builder
        .title("Sona")
        .inner_size(1320.0, 860.0)
        .center()
        .decorations(false)
        .shadow(true)
        .visible(false)
        // Le fond de Sona avant que la page soit peinte, au lieu d'un éclair blanc.
        .background_color(tauri::window::Color(11, 11, 16, 255))
        .use_https_scheme(true)
        .additional_browser_args(&browser_args())
        .initialization_script(BRIDGE.replace("__INFO__", &info.to_string()))
        // La fenêtre ne quitte jamais Sona : le reste s'ouvre dans le navigateur.
        .on_navigation(|url| {
            let ours = url.host_str() == Some("tauri.localhost");
            if !ours {
                crate::open_web(url.as_str());
            }
            ours
        })
        .on_new_window(|url, _| {
            crate::open_web(url.as_str());
            NewWindowResponse::Deny
        })
        .on_page_load(|win, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                crate::page_loaded(win.app_handle());
            } else {
                // La page se recharge : plus de commande en attente de réponse.
                for (_, reply) in lock(&win.state::<App>().pending).drain() {
                    let _ = reply.send(Err("Sona redémarre".into()));
                }
            }
        })
        .build()?;

    let areas = work_areas(&win);
    if let Some(bounds) = saved_bounds(&state.settings.get("bounds")).filter(|b| visible_on(&areas, *b) && fits(&areas, *b)) {
        let _ = win.set_position(LogicalPosition::new(bounds.0, bounds.1));
        let _ = win.set_size(LogicalSize::new(bounds.2, bounds.3));
    }
    fit_minimum(&win);
    // Sona s'ouvre toujours en grand ; la taille notée sert quand on la réduit.
    let _ = win.maximize();
    if hidden {
        let _ = win.hide();
    }

    let handle = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close_requested(&handle);
        }
        WindowEvent::Resized(_) | WindowEvent::Moved(_) | WindowEvent::Focused(_) => {
            let Some(win) = handle.get_webview_window("main") else { return };
            if matches!(event, WindowEvent::Moved(_)) {
                fit_minimum(&win);
            }
            if !matches!(event, WindowEvent::Focused(_)) {
                handle.state::<App>().bounds_dirty.store(true, Ordering::SeqCst);
            }
            if matches!(event, WindowEvent::Focused(true)) {
                crate::updater::maybe_check(&handle);
                update_taskbar(&handle, true);
            }
            let window = json!({
                "maximized": win.is_maximized().unwrap_or(false),
                "fullscreen": win.is_fullscreen().unwrap_or(false),
                "focused": win.is_focused().unwrap_or(true),
            });
            let _ = handle.emit_to("main", "desktop:window", window);
        }
        WindowEvent::ThemeChanged(theme) => {
            let _ = handle.emit_to("main", "desktop:theme", *theme == Theme::Dark);
            update_tray(&handle, true);
            update_taskbar(&handle, true);
        }
        _ => {}
    });

    // Panneau multimédia de Windows : Sona s'y présente lui-même (sinon « msedgewebview2.exe »).
    let buttons = app.clone();
    match media::Media::new(win.hwnd()?, move |action| control(&buttons, action)) {
        Ok(media) => *lock(&state.media) = Some(media),
        Err(e) => eprintln!("panneau multimédia indisponible : {e}"),
    }
    let handle = app.clone();
    win::watch_window(win.hwnd()?, move |event| {
        let app = handle.clone();
        // Hors de la procédure de fenêtre : certaines réactions renvoient des messages.
        tauri::async_runtime::spawn(async move { crate::system_event(&app, event) });
    });
    if !hidden {
        win.show()?;
    }
    Ok(())
}

// ── Zone de notification ───────────────────────────────────────────────

fn glyph_image(name: &str, light: bool) -> tauri::image::Image<'static> {
    tauri::image::Image::new_owned(crate::glyphs::glyph(name, 16, light), 16, 16)
}

fn tray_menu(app: &AppHandle, live: &Value, light: bool, mini: bool) -> tauri::Result<Menu<tauri::Wry>> {
    let mut items: Vec<Box<dyn IsMenuItem<tauri::Wry>>> = Vec::new();
    let text = |s: &str| -> String { s.chars().take(60).collect() };
    if let Some(title) = live["track"]["title"].as_str() {
        let mut artist = live["track"]["artist"].as_str().unwrap_or_default().to_string();
        if let Some(device) = live["remoteDevice"].as_str() {
            artist = format!("{artist} · sur {device}");
        }
        let paused = live["paused"] == true;
        items.push(Box::new(MenuItem::with_id(app, "title", text(title), false, None::<&str>)?));
        items.push(Box::new(MenuItem::with_id(app, "artist", text(&artist), false, None::<&str>)?));
        items.push(Box::new(PredefinedMenuItem::separator(app)?));
        for (id, label, glyph) in [
            ("toggle", if paused { "Lecture" } else { "Pause" }, if paused { "play" } else { "pause" }),
            ("next", "Suivant", "next"),
            ("previous", "Précédent", "previous"),
        ] {
            items.push(Box::new(IconMenuItem::with_id(app, id, label, true, Some(glyph_image(glyph, light)), None::<&str>)?));
        }
        items.push(Box::new(PredefinedMenuItem::separator(app)?));
    }
    for (id, label) in [
        ("open", "Ouvrir Sona"),
        ("mini", if mini { "Fermer le mini-lecteur" } else { "Mini-lecteur" }),
        ("iphone", "Sona sur l'iPhone…"),
        ("updates", "Rechercher les mises à jour"),
    ] {
        items.push(Box::new(MenuItem::with_id(app, id, label, true, None::<&str>)?));
    }
    items.push(Box::new(PredefinedMenuItem::separator(app)?));
    items.push(Box::new(MenuItem::with_id(app, "quit", "Quitter Sona", true, None::<&str>)?));
    Menu::with_items(app, &items.iter().map(|i| i.as_ref()).collect::<Vec<_>>())
}

pub fn update_tray(app: &AppHandle, force: bool) {
    tray_from(app, force, &playback(app));
}

fn tray_from(app: &AppHandle, force: bool, live: &Value) {
    let Some(tray) = app.tray_by_id("sona") else { return };
    let state = app.state::<App>();
    let light = light_theme(app);
    let mini = app.get_webview_window("mini").is_some();
    let game = state.game_active.load(Ordering::SeqCst);
    let key = json!([
        live["track"]["title"], live["track"]["artist"], live["paused"], live["remoteDevice"],
        mini, game, light,
    ])
    .to_string();
    {
        let mut last = lock(&state.tray_key);
        if !force && *last == key {
            return;
        }
        *last = key;
    }
    let mut tooltip = match (live["track"]["title"].as_str(), live["track"]["artist"].as_str()) {
        (Some(t), Some(a)) => format!("Sona — {t} · {a}"),
        _ => "Sona".into(),
    };
    if game {
        tooltip.push_str(" · mode jeu");
    }
    let _ = tray.set_tooltip(Some(tooltip.chars().take(127).collect::<String>()));
    if let Ok(menu) = tray_menu(app, live, light, mini) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id("sona")
        .tooltip("Sona")
        .menu(&tray_menu(app, &playback(app), light_theme(app), app.get_webview_window("mini").is_some())?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "mini" => toggle_mini_later(app),
            "iphone" => {
                show(app);
                let _ = app.emit_to("main", "desktop:open", "#/iphone");
            }
            "updates" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    crate::updater::check(app.clone(), true).await;
                    let s = crate::updater::snapshot(&app);
                    if let Some(error) = s["error"].as_str() {
                        notify(&app, "Mises à jour", error);
                    } else if s["available"] == false {
                        notify(&app, "Sona est à jour", &format!("Version {}.", app.package_info().version));
                    }
                });
            }
            "quit" => app.exit(0),
            action => control(app, action),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let app = tray.app_handle();
                match app.get_webview_window("main") {
                    Some(w) if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) => {
                        let _ = w.hide();
                        win::thumb_buttons_lost();
                    }
                    _ => show(app),
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

// ── Barre des tâches ───────────────────────────────────────────────────

/// Les 4 boutons de l'aperçu, dans l'ordre.
pub const THUMB_ACTIONS: [&str; 4] = ["previous", "toggle", "next", "like"];

/// Boutons de l'aperçu et progression du titre sur l'icône (orange en pause).
pub fn update_taskbar(app: &AppHandle, force: bool) {
    taskbar_from(app, force, &playback(app));
}

fn taskbar_from(app: &AppHandle, force: bool, live: &Value) {
    let Some(window) = app.get_webview_window("main") else { return };
    let state = app.state::<App>();
    let has_track = live["track"].is_object();
    let playing = live["paused"] == false;
    let liked = live["liked"] == true;

    let duration = live["duration"].as_f64().filter(|d| *d > 0.0).or(live["track"]["duration_seconds"].as_f64()).unwrap_or(0.0);
    let progress = if has_track && duration > 0.0 && state.settings.get("taskbarProgress") != false {
        let percent = (live["position"].as_f64().unwrap_or(0.0) / duration * 100.0).clamp(1.0, 100.0) as u64;
        let status = if live["paused"] == true { ProgressBarStatus::Paused } else { ProgressBarStatus::Normal };
        ProgressBarState { status: Some(status), progress: Some(percent) }
    } else {
        ProgressBarState { status: Some(ProgressBarStatus::None), progress: None }
    };
    let _ = window.set_progress_bar(progress);

    let light = light_theme(app);
    let key = format!("{has_track}:{playing}:{liked}:{light}");
    {
        let mut last = lock(&state.thumb_key);
        if !force && *last == key {
            return;
        }
        *last = key;
    }
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        let button = |tooltip, glyph| ThumbButton { tooltip, glyph, enabled: has_track };
        let buttons = [
            button("Précédent", "previous"),
            if playing { button("Pause", "pause") } else { button("Lecture", "play") },
            button("Suivant", "next"),
            if liked { button("Retirer de la bibliothèque", "heart") } else { button("J'aime", "heartOutline") },
        ];
        if let Ok(hwnd) = target.hwnd() {
            win::thumb_buttons(hwnd, &buttons, light);
        }
    });
}

// ── Mini-lecteur ───────────────────────────────────────────────────────

const MINI_BRIDGE: &str = r#"(() => {
  if (location.host !== "mini.localhost") return;
  const { invoke } = window.__TAURI__.core;
  window.sonaMini = {
    onState: (callback) => window.__TAURI__.event.listen("mini:state", (e) => callback(e.payload)).then(() => invoke("mini_command", { action: "ready" })),
    command: (action) => invoke("mini_command", { action }),
    seek: (position) => invoke("mini_seek", { position }),
  };
})();"#;

/// Créer une fenêtre depuis le fil de l'interface en plein évènement la bloque : on passe à côté.
pub fn toggle_mini_later(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { toggle_mini(&app) });
}

pub fn toggle_mini(app: &AppHandle) {
    if let Some(mini) = app.get_webview_window("mini") {
        // La suite (menu, page) se fait à l'évènement `Destroyed`.
        let _ = mini.destroy();
        return;
    }
    let state = app.state::<App>();
    let glass = acrylic();
    let url = format!("mini://localhost/index.html?acrylic={}", if glass { 1 } else { 0 });
    let Ok(url) = url.parse() else { return };
    let (width, height) = (380.0, 116.0);
    let mut builder = WebviewWindowBuilder::new(app, "mini", WebviewUrl::CustomProtocol(url))
        .title("Sona — mini-lecteur")
        .inner_size(width, height)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .theme(Some(Theme::Dark))
        // Même profil que la fenêtre principale : le moteur web exige les mêmes arguments.
        .additional_browser_args(&browser_args())
        .initialization_script(MINI_BRIDGE);
    builder = if glass {
        builder.transparent(true).effects(EffectsBuilder::new().effect(Effect::Acrylic).build())
    } else {
        builder.background_color(tauri::window::Color(23, 23, 29, 255))
    };
    let Some(main) = app.get_webview_window("main") else { return };
    let areas = work_areas(&main);
    let saved = state.settings.get("miniBounds");
    let position = saved["x"]
        .as_f64()
        .zip(saved["y"].as_f64())
        .filter(|&(x, y)| visible_on(&areas, (x, y, width, height)))
        .or_else(|| areas.first().map(|&(x, y, w, h)| (x + w - width - 24.0, y + h - height - 24.0)));
    if let Some((x, y)) = position {
        builder = builder.position(x, y);
    }
    let Ok(mini) = builder.build() else { return };
    let handle = app.clone();
    mini.on_window_event(move |event| match event {
        WindowEvent::Moved(position) => {
            if let Some(scale) = handle.get_webview_window("mini").and_then(|m| m.scale_factor().ok()) {
                let p = position.to_logical::<f64>(scale);
                *lock(&handle.state::<App>().mini_position) = Some((p.x.round(), p.y.round()));
            }
        }
        WindowEvent::Destroyed => mini_closed(&handle),
        _ => {}
    });
    update_tray(app, true);
    let _ = app.emit_to("main", "desktop:mini", true);
}

pub fn save_mini_position(app: &AppHandle) {
    let state = app.state::<App>();
    let moved = lock(&state.mini_position).take();
    if let Some((x, y)) = moved {
        state.settings.set("miniBounds", json!({ "x": x, "y": y }));
    }
}

fn mini_closed(app: &AppHandle) {
    save_mini_position(app);
    let handle = app.clone();
    // Un instant : la fenêtre doit avoir disparu avant de refaire le menu.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if handle.get_webview_window("mini").is_none() {
            update_tray(&handle, true);
            let _ = handle.emit_to("main", "desktop:mini", false);
        }
    });
}

// ── Raccourcis clavier globaux ─────────────────────────────────────────

/// Raccourci au format d'Electron (« CommandOrControl+Alt+Right »), raisonnable.
pub fn valid_accelerator(text: &str) -> bool {
    (1..=60).contains(&text.len())
        && text.contains('+')
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-=[];',./`\\ ".contains(&b))
}

fn shortcut_pressed(app: &AppHandle, action: &str) {
    match action {
        "show" => show(app),
        "volumeUp" | "volumeDown" => {
            let now = playback(app)["volume"].as_f64().unwrap_or(1.0);
            let step = if action == "volumeUp" { 0.02 } else { -0.02 };
            send_command(app, json!({ "action": "volume", "volume": (now + step).clamp(0.0, 1.0) }));
        }
        "volumePreset" => send_command(app, json!({ "action": "volumePreset", "preset": "next" })),
        _ => control(app, action),
    }
}

/// « Plus » est un nom d'Electron : ici la touche s'appelle « Equal » (=/+).
fn native_accelerator(text: &str) -> String {
    match text.strip_suffix("+Plus") {
        Some(mods) => format!("{mods}+Equal"),
        None => text.to_string(),
    }
}

/// Enregistre les raccourcis ; renvoie ceux que Windows refuse (pris par une autre app).
pub fn apply_shortcuts(app: &AppHandle) -> Vec<String> {
    let global = app.global_shortcut();
    let _ = global.unregister_all();
    let state = app.state::<App>();
    let map = state.settings.get("shortcuts");
    let mut refused = Vec::new();
    for (action, accelerator) in map.as_object().into_iter().flatten() {
        let Some(accelerator) = accelerator.as_str().filter(|a| valid_accelerator(a)) else { continue };
        if !ACTIONS.iter().any(|(id, _)| id == action) {
            continue;
        }
        let name = action.clone();
        let registered = global.on_shortcut(native_accelerator(accelerator).as_str(), move |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                shortcut_pressed(app, &name);
            }
        });
        if registered.is_err() {
            refused.push(action.clone());
        }
    }
    *lock(&state.refused) = refused.clone();
    refused
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nom_du_pc() {
        assert_eq!(pick_name("", "DESKTOP-4F2K9QH"), "PC Windows");
        assert_eq!(pick_name("", ""), "PC Windows");
        assert_eq!(pick_name("", "PC-MAMAN"), "PC Windows"); // comme l'app Electron
        assert_eq!(pick_name("", "PC-TV"), "PC-TV");
        assert_eq!(pick_name(" Salon ", "DESKTOP-4F2K9QH"), "Salon");
    }

    #[test]
    fn position_qui_avance_et_raccourcis() {
        let state = json!({ "track": {}, "paused": false, "position": 10.0, "duration": 12.0 });
        assert_eq!(advance(summary(&state), 1.5)["position"], 11.5);
        assert_eq!(advance(summary(&state), 60.0)["position"], 12.0);
        assert!(valid_accelerator("CommandOrControl+Alt+Right"));
        assert!(!valid_accelerator("A"));
        assert!(!valid_accelerator("Ctrl+<script>"));
        for a in ["CommandOrControl+Alt+Right", "Alt+Shift+Space", "CommandOrControl+Plus", "Super+;", "Alt+F5"] {
            assert!(native_accelerator(a).parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok(), "{a}");
        }
    }

    #[test]
    fn les_controles_locaux_ne_recopient_pas_la_file_ni_les_paroles() {
        let state = json!({
            "track": {"title": "Titre"}, "paused": true, "position": 42.0, "duration": 120,
            "volume": 0.5, "liked": true, "remoteDevice": "Téléphone", "links": {"track": "url"},
            "lyrics": {"lines": ["texte"]}, "queue": [{"title": "Suite"}], "devices": [{}]
        });
        let local = advance(summary(&state), 10.0);
        for key in ["track", "paused", "position", "duration", "volume", "liked", "remoteDevice", "links"] {
            assert_eq!(local[key], state[key]);
        }
        for key in ["lyrics", "queue", "devices"] {
            assert!(local.get(key).is_none());
            assert!(state.get(key).is_some());
        }
    }

    #[test]
    fn fenetre_encore_visible() {
        let screen = [(0.0, 0.0, 1920.0, 1040.0)];
        assert!(visible_on(&screen, (100.0, 100.0, 1320.0, 860.0)));
        assert!(!visible_on(&screen, (3000.0, 100.0, 1320.0, 860.0)));
        assert!(!visible_on(&screen, (100.0, 1030.0, 380.0, 116.0)));
        assert!(fits(&screen, (100.0, 100.0, 1320.0, 860.0)));
        assert!(!fits(&screen, (300.0, 110.0, 1920.0, 1087.0)));
        assert!(!fits(&screen, (0.0, 0.0, 1920.0, 1040.0)));
    }
}
