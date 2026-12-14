//! Sona pour Windows : Sona web (dossier `web/`) dans une fenêtre Windows, avec
//! ce qu'un navigateur ne sait pas faire. Remplace l'app Electron (`desktop/`) :
//! même pont `window.sonaDesktop`, mêmes réglages, même protocole Stream Deck.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cd;
mod disc;
mod discord;
mod glyphs;
mod iphone;
mod legacy;
mod media;
mod remote;
mod settings;
mod shell;
mod spotify;
mod updater;
mod wallpaper;
mod win;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_deep_link::DeepLinkExt;

use settings::Settings;

const RELEASE_ID: &str = "app.sona.desktop";

pub struct App {
    pub settings: Arc<Settings>,
    /// Dernier état de lecture envoyé par la page, et son heure.
    pub now: Mutex<Option<(Arc<Value>, Instant)>>,
    pub pending: Mutex<HashMap<u64, std::sync::mpsc::Sender<Result<Value, String>>>>,
    pub seq: AtomicU64,
    pub remote: Mutex<Option<remote::Remote>>,
    remote_error: Mutex<Option<String>>,
    pub discord: discord::Discord,
    pub wallpaper: Arc<wallpaper::Wallpaper>,
    pub updater: updater::Updater,
    pub iphone: iphone::Iphone,
    pub refused: Mutex<Vec<String>>,
    pub game_active: AtomicBool,
    mic: Mutex<Vec<String>>,
    paused_by_lock: AtomicBool,
    pub tray_key: Mutex<String>,
    pub thumb_key: Mutex<String>,
    pub bounds_dirty: AtomicBool,
    pub was_maximized: AtomicBool,
    pub min_size: Mutex<(f64, f64)>,
    pub media: Mutex<Option<media::Media>>,
    pub mini_position: Mutex<Option<(f64, f64)>>,
    pending_link: Mutex<Option<String>>,
    pending_action: Mutex<Option<String>>,
    page_ready: AtomicBool,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// La version publiée, ou un essai à côté de l'app installée (identifiant « .dev »).
pub fn released(app: &AppHandle) -> bool {
    app.config().identifier == RELEASE_ID
}

/// `%APPDATA%\Sona` (le dossier de l'app Electron, où le Stream Deck lit les
/// réglages). Les essais ont le leur et ne touchent pas à l'app installée.
pub fn data_dir(app: &AppHandle) -> PathBuf {
    let base = app.path().data_dir().unwrap_or_else(|_| std::env::temp_dir());
    base.join(if released(app) { "Sona" } else { "Sona-dev" })
}

pub fn open_web(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = open::that_detached(url);
    }
}

// ── Liens et actions du démarrage ───────────────────────────────────────

/// Seul le retour de connexion `sona://auth/callback?…` est transmis à la page.
fn is_auth_link(url: &str) -> bool {
    url.len() <= 2048
        && url.strip_prefix("sona://auth/callback").is_some_and(|rest| rest.is_empty() || rest.starts_with('?'))
        && !url.chars().any(char::is_whitespace)
}

fn deliver_link(app: &AppHandle, url: &str) {
    if !is_auth_link(url) {
        return;
    }
    let state = app.state::<App>();
    if state.page_ready.load(Ordering::SeqCst) {
        shell::show(app);
        let _ = app.emit_to("main", "desktop:deeplink", url);
    } else {
        *lock(&state.pending_link) = Some(url.into());
    }
}

/// Raccourci de la liste de la barre des tâches.
fn jump_action(args: &[String]) -> Option<String> {
    let action = args.iter().find_map(|a| a.strip_prefix("--sona-action="))?;
    shell::JUMP_ACTIONS.iter().any(|(id, _)| *id == action).then(|| action.to_string())
}

fn run_action(app: &AppHandle, action: &str) {
    match action {
        "mini" => shell::toggle_mini_later(app),
        _ => shell::control(app, action),
    }
}

/// La page est chargée : ce qui attendait lui est remis, un instant plus tard.
pub fn page_loaded(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        let state = app.state::<App>();
        state.page_ready.store(true, Ordering::SeqCst);
        // La page a tourné : la reprise de l'ancienne appli est faite (ou il n'y avait rien à reprendre).
        if !state.settings.bool("storageImported") {
            state.settings.set("storageImported", true);
        }
        let link = lock(&state.pending_link).take();
        if let Some(link) = link {
            deliver_link(&app, &link);
        }
        let action = lock(&state.pending_action).take();
        if let Some(action) = action {
            tokio::time::sleep(Duration::from_millis(1900)).await;
            run_action(&app, &action);
        }
    });
}

// ── Windows : verrouillage, veille, boutons de la barre des tâches ─────

pub fn system_event(app: &AppHandle, event: win::Event) {
    let state = app.state::<App>();
    match event {
        win::Event::Away => {
            let live = shell::playback(app);
            if state.settings.bool("pauseOnLock") && live["track"].is_object() && live["paused"] == false && live["remoteDevice"].is_null() {
                state.paused_by_lock.store(true, Ordering::SeqCst);
                shell::control(app, "pause");
            }
        }
        win::Event::Back | win::Event::Resumed => {
            // La musique ne repart que si c'est nous qui l'avions coupée.
            // … et seulement si rien n'a joué ailleurs entre-temps (téléphone, casque).
            if state.paused_by_lock.swap(false, Ordering::SeqCst) && state.settings.bool("resumeOnUnlock") && shell::playback(app)["remoteDevice"].is_null() {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    shell::control(&handle, "play");
                });
            }
            if matches!(event, win::Event::Resumed) {
                // Réseau pas encore revenu juste au réveil : on laisse quelques secondes.
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    updater::maybe_check(&handle);
                });
            }
        }
        win::Event::Thumb(i) => {
            if let Some(action) = shell::THUMB_ACTIONS.get(i) {
                shell::control(app, action);
            }
        }
    }
}

/// Surveillance régulière : mode jeu, micro, fenêtre à retenir, statut Discord.
fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        let changes = win::outputs::Watch::new().ok();
        let mut outputs = win::audio_outputs();
        for tick in 0u64.. {
            std::thread::sleep(Duration::from_secs(1));
            let state = app.state::<App>();
            // Vérification périodique en cas d'événement perdu, ancien rythme si COM est indisponible.
            if changes.as_ref().is_none_or(|watch| watch.changed()) || tick % 30 == 29 {
                let now = win::audio_outputs();
                if now != outputs {
                    outputs = now;
                    let _ = app.emit_to("main", "desktop:outputs", ());
                }
            }
            if tick % 5 == 0 {
                let busy = state.settings.bool("gameMode") && win::fullscreen_busy();
                if state.game_active.swap(busy, Ordering::SeqCst) != busy {
                    let _ = app.emit_to("main", "desktop:gamemode", busy);
                    shell::update_tray(&app, true);
                }
            }
            if tick % 3 == 0 {
                let apps = if state.settings.bool("micWatch") { win::mic_apps() } else { Vec::new() };
                let changed = {
                    let mut mic = lock(&state.mic);
                    let changed = *mic != apps;
                    if changed { mic.clone_from(&apps); }
                    changed
                };
                if changed {
                    let _ = app.emit_to("main", "desktop:mic", json!({ "inUse": !apps.is_empty(), "apps": apps }));
                }
                shell::save_bounds(&app);
                shell::save_mini_position(&app);
                shell::refresh_playback(&app);
            }
        }
    });
}

// ── Lien Stream Deck ───────────────────────────────────────────────────

const REMOTE_ACTIONS: [&str; 22] = [
    "toggle", "play", "pause", "next", "previous", "seek", "volume", "like", "shuffle", "repeat",
    // Touches Stream Deck : playlists, ajout du titre en cours, préréglage de volume, partage.
    "playlists", "addToPlaylist", "volumePreset", "shareTrack", "playPlaylist",
    "playIndex", "removeIndex", "search", "playTrack", "playNext", "addToQueue", "lyrics",
];

fn word(v: &Value, min: usize) -> Option<&str> {
    v.as_str().filter(|s| (min..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

/// Ce qui est transmis à la page : seulement des champs connus et bornés.
fn clean_command(body: &Value) -> Option<Value> {
    let action = body["action"].as_str().filter(|a| REMOTE_ACTIONS.contains(a) || *a == "home")?;
    let mut clean = json!({ "action": action });
    for key in ["position", "volume", "index"] {
        if body[key].is_number() {
            clean[key] = body[key].clone();
        }
    }
    if let Some(query) = body["query"].as_str() {
        clean["query"] = query.chars().take(200).collect::<String>().into();
    }
    if let Some(playlist) = word(&body["playlist"], 1) {
        clean["playlist"] = playlist.into();
    }
    // Un autre appareil Sona Connect (l'iPhone…) plutôt que ce PC.
    if let Some(target) = word(&body["target"], 6) {
        clean["target"] = target.into();
    }
    if body["track"].is_object() {
        clean["track"] = body["track"].clone();
    }
    Some(clean)
}

struct RemoteHost(AppHandle);

impl remote::Host for RemoteHost {
    fn state(&self) -> Value {
        shell::live_state(&self.0)
    }

    fn command(&self, body: Value) -> Result<Value, String> {
        let clean = clean_command(&body).ok_or("Action inconnue.")?;
        let share = clean["action"] == "shareTrack";
        let result = shell::page_command(&self.0, clean, Duration::from_secs(15))?;
        // Partager : le texte est copié dans le presse-papiers (prêt à coller dans Discord).
        if let (true, Some(text)) = (share, result["text"].as_str()) {
            let _ = arboard::Clipboard::new().and_then(|mut c| c.set_text(text));
        }
        Ok(result)
    }

    fn clients_changed(&self) {
        let app = &self.0;
        // `try_lock` : l'arrêt du serveur tient le verrou pendant que ses clients partent.
        let clients = app.state::<App>().remote.try_lock().ok().and_then(|r| r.as_ref().map(remote::Remote::clients));
        if let Some(clients) = clients {
            let _ = app.emit_to("main", "desktop:remote-clients", clients);
        }
    }
}

fn start_remote(app: &AppHandle) {
    let state = app.state::<App>();
    lock(&state.remote).take();
    let port = state.settings.get("remotePort").as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(7650);
    match remote::Remote::start(port, state.settings.str("remoteKey"), Arc::new(RemoteHost(app.clone()))) {
        Ok(server) => {
            // Le port obtenu est noté pour le plugin Stream Deck.
            state.settings.set("remoteActivePort", server.port);
            *lock(&state.remote) = Some(server);
            *lock(&state.remote_error) = None;
        }
        Err(e) => {
            state.settings.set("remoteActivePort", Value::Null);
            *lock(&state.remote_error) = Some(e);
        }
    }
}

// ── Pont avec la page ──────────────────────────────────────────────────

#[tauri::command]
fn desktop_window(app: AppHandle, window: WebviewWindow, action: &str, text: Option<String>) {
    match action {
        "invite" => shell::notify(&app, "Invitation à écouter", text.as_deref().unwrap_or("Un ami t'invite sur Sona.")),
        "minimize" => drop(window.minimize()),
        // En plein écran (F11), le bouton en sort au lieu d'agrandir par-dessus.
        "maximize" if window.is_fullscreen().unwrap_or(false) => shell::toggle_fullscreen(&app),
        "maximize" if window.is_maximized().unwrap_or(false) => drop(window.unmaximize()),
        "maximize" => drop(window.maximize()),
        "close" => drop(window.close()),
        "fullscreen" => shell::toggle_fullscreen(&app),
        "devtools" => window.open_devtools(),
        _ => {}
    }
}

#[tauri::command]
async fn desktop_outputs() -> Vec<String> {
    win::audio_outputs()
}

#[tauri::command]
fn desktop_external(url: &str) {
    open_web(url);
}

#[tauri::command]
fn desktop_state(app: AppHandle, state: Value) {
    shell::report(&app, state);
}

#[tauri::command]
fn desktop_reply(app: AppHandle, id: u64, result: Option<Value>, error: Option<String>) {
    if let Some(reply) = lock(&app.state::<App>().pending).remove(&id) {
        let _ = reply.send(match error.filter(|e| !e.is_empty()) {
            Some(e) => Err(e),
            None => Ok(result.unwrap_or(Value::Null)),
        });
    }
}

#[tauri::command]
async fn desktop_settings(app: AppHandle) -> Value {
    let state = app.state::<App>();
    let s = &state.settings;
    let mic = lock(&state.mic).clone();
    let actions: serde_json::Map<String, Value> = shell::ACTIONS.iter().map(|(id, label)| (id.to_string(), (*label).into())).collect();
    let mut out = json!({
        "mini": app.get_webview_window("mini").is_some(),
        "version": app.package_info().version.to_string(),
        "deviceNameShown": shell::device_name(&app),
        "discord": state.discord.status(),
        "shortcutActions": actions,
        "shortcutsRefused": *lock(&state.refused),
        "gameActive": state.game_active.load(Ordering::SeqCst),
        "micInUse": !mic.is_empty(),
        "micApps": mic,
        "taskbarProgress": s.get("taskbarProgress") != false,
    });
    for key in [
        "closeToTray", "launchAtLogin", "remoteEnabled", "remotePort", "serverUrl", "deviceName", "discordEnabled",
        "discordClientId", "shortcuts", "pauseOnLock", "resumeOnUnlock", "pauseOnHeadphones", "gameMode", "micWatch",
        "coverWallpaper",
    ] {
        out[key] = s.get(key);
    }
    out
}

/// « Lancer avec Windows » : clé `Run` de l'utilisateur, démarrage discret.
fn launch_at_login(app: &AppHandle, on: bool) -> Result<(), String> {
    let name = app.config().identifier.clone();
    let key = windows_registry::CURRENT_USER
        .create(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| e.message())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_string(&name, format!("\"{}\" --hidden", exe.display())).map_err(|e| e.message())
    } else {
        let _ = key.remove_value(&name);
        Ok(())
    }
}

fn server_url_ok(url: &str) -> bool {
    url.is_empty()
        || ["http://", "https://"].iter().any(|p| {
            url.strip_prefix(p).is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/') && !url.contains(char::is_whitespace))
        })
}

// `async` : créer une fenêtre (mini-lecteur) depuis une commande synchrone bloque sous Windows.
#[tauri::command]
async fn desktop_set(app: AppHandle, key: String, value: Value) -> Result<Value, String> {
    let state = app.state::<App>();
    let on = value.as_bool().unwrap_or(false);
    let text = |max: usize| -> String { value.as_str().unwrap_or_default().trim().chars().take(max).collect() };
    match key.as_str() {
        "closeToTray" | "pauseOnLock" | "resumeOnUnlock" | "pauseOnHeadphones" | "gameMode" | "micWatch" => state.settings.set(&key, on),
        "launchAtLogin" => {
            launch_at_login(&app, on)?;
            state.settings.set(&key, on);
        }
        "deviceName" => state.settings.set(&key, text(60)),
        "serverUrl" => {
            let url = text(500).trim_end_matches('/').to_string();
            if !server_url_ok(&url) {
                return Err("Adresse invalide (https://…)".into());
            }
            state.settings.set(&key, url);
            // L'adresse est donnée à la page à sa création : Sona redémarre.
            app.restart();
        }
        "remoteEnabled" => {
            state.settings.set(&key, on);
            if on {
                start_remote(&app);
            } else {
                let server = lock(&state.remote).take();
                drop(server);
                let _ = app.emit_to("main", "desktop:remote-clients", json!([]));
            }
        }
        "mini" => {
            if on != app.get_webview_window("mini").is_some() {
                shell::toggle_mini(&app);
            }
        }
        "coverWallpaper" => {
            state.settings.set(&key, on);
            state.wallpaper.set_enabled(on);
        }
        "taskbarProgress" => {
            state.settings.set(&key, on);
            shell::update_taskbar(&app, false);
        }
        "discordEnabled" | "discordClientId" => {
            if key == "discordEnabled" {
                state.settings.set(&key, on);
            } else {
                state.settings.set(&key, text(30));
            }
            state.discord.configure(state.settings.bool("discordEnabled"), &state.settings.str("discordClientId"));
            state.discord.update(&shell::playback(&app));
        }
        "shortcuts" => {
            let map: serde_json::Map<String, Value> = value
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(action, a)| {
                    shell::ACTIONS.iter().any(|(id, _)| id == action) && a.as_str().is_some_and(shell::valid_accelerator)
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            state.settings.set(&key, map);
            return Ok(shell::apply_shortcuts(&app).into());
        }
        _ => return Err("Réglage inconnu".into()),
    }
    Ok(true.into())
}

/// Page « État » : ce que l'app sait d'elle-même.
#[tauri::command]
async fn desktop_status(app: AppHandle) -> Value {
    let state = app.state::<App>();
    let (running, port, clients) = match &*lock(&state.remote) {
        Some(r) => (true, r.port, r.clients()),
        None => (false, 0, Vec::new()),
    };
    let settings = &state.settings;
    let mut discord = state.discord.status();
    discord["configured"] = true.into();
    discord["custom"] = (!settings.str("discordClientId").is_empty()).into();
    discord["wanted"] = settings.bool("discordEnabled").into();
    let iph = iphone::snapshot(&app);
    let count = |v: &Value| v.as_array().map_or(0, Vec::len);
    let mic = lock(&state.mic).clone();
    json!({
        "version": app.package_info().version.to_string(),
        "remote": { "enabled": settings.bool("remoteEnabled"), "running": running, "port": port, "error": *lock(&state.remote_error), "clients": clients },
        "streamDeck": clients.iter().find(|c| c["name"] == "Stream Deck"),
        "discord": discord,
        "shortcuts": { "count": settings.get("shortcuts").as_object().map_or(0, |m| m.len()), "refused": *lock(&state.refused) },
        "gameMode": { "enabled": settings.bool("gameMode"), "active": state.game_active.load(Ordering::SeqCst), "supported": true },
        "mic": { "enabled": settings.bool("micWatch"), "inUse": !mic.is_empty(), "apps": mic, "supported": true },
        "iphone": { "available": iph["available"] != false, "devices": count(&iph["devices"]), "apps": count(&iph["apps"]) },
        "updates": updater::snapshot(&app),
    })
}

#[tauri::command]
async fn desktop_iphone(app: AppHandle, name: String, args: Option<Value>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || iphone::action(&app, &name, &args.unwrap_or(Value::Null)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn desktop_iphone_state(app: AppHandle) -> Value {
    iphone::snapshot(&app)
}

#[tauri::command]
async fn desktop_iphone_pick() -> Option<String> {
    let file = rfd::AsyncFileDialog::new().set_title("Choisir l'app pour l'iPhone").add_filter("App iPhone", &["ipa"]).pick_file().await?;
    Some(file.path().to_string_lossy().into_owned())
}

#[tauri::command]
fn desktop_iphone_logs(app: AppHandle) -> bool {
    iphone::show_logs(&app)
}

#[tauri::command]
async fn desktop_updates(app: AppHandle, action: String, value: Option<bool>) -> Result<Value, String> {
    match action.as_str() {
        "check" => updater::check(app.clone(), true).await,
        "install" => updater::install(app.clone()).await?,
        "updatesCheck" | "updatesInstall" => app.state::<App>().settings.set(&action, value.unwrap_or(false)),
        _ => {}
    }
    Ok(updater::snapshot(&app))
}

fn audio_extension(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/webm" => "webm",
        "audio/wav" | "audio/x-wav" => "wav",
        _ => "m4a",
    }
}

fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let joined = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let base: String = joined.chars().take(120).collect();
    let base = base.trim_end_matches(['.', ' ']);
    if base.is_empty() { "Sona".into() } else { base.into() }
}

/// « Enregistrer sur le PC » : le titre devient un fichier dans Musique\Sona.
#[tauri::command]
async fn desktop_save_track(app: AppHandle, request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(bytes) = request.body() else { return Err("Fichier illisible.".into()) };
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(remote::percent_decode).unwrap_or_default();
    let (base, ext) = (file_name(&header("x-name")), audio_extension(&header("x-mime")));
    let dir = app.path().audio_dir().map_err(|e| e.to_string())?.join("Sona");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut file = dir.join(format!("{base}.{ext}"));
    for i in 2.. {
        if !file.exists() {
            break;
        }
        file = dir.join(format!("{base} ({i}).{ext}"));
    }
    std::fs::write(&file, bytes).map_err(|e| format!("Écriture impossible : {e}"))?;
    iphone::reveal(&file);
    Ok(file.to_string_lossy().into_owned())
}

fn server_origin(app: &AppHandle) -> Option<tauri::Url> {
    let custom = app.state::<App>().settings.str("serverUrl");
    let page = include_str!("../../web/index.html");
    let url = if custom.is_empty() {
        page.split_once("name=\"sona-server\"")?.1.split_once("content=\"")?.1.split_once('"')?.0.to_string()
    } else {
        custom
    };
    url.parse().ok()
}

/// Connexion Last.fm : la page d'autorisation dans une petite fenêtre ; son
/// retour vers le serveur Sona signale que c'est autorisé.
#[tauri::command]
async fn desktop_auth(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://www.last.fm/") && !url.starts_with("https://last.fm/") {
        return Ok(());
    }
    let Some(server) = server_origin(&app) else { return Ok(()) };
    if let Some(old) = app.get_webview_window("lastfm") {
        let _ = old.destroy();
    }
    let finished = Arc::new(AtomicBool::new(false));
    let (done, handle) = (finished.clone(), app.clone());
    let window = WebviewWindowBuilder::new(&app, "lastfm", WebviewUrl::External(url.parse().map_err(|_| "Adresse invalide")?))
        .title("Connexion à Last.fm")
        .inner_size(520.0, 760.0)
        // Son propre profil : la session Last.fm reste, et aucun pont avec l'app.
        .data_directory(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("lastfm"))
        .on_navigation(move |target| {
            // Origine exacte : « serveur.exemple.pirate.com » commence aussi par l'adresse du serveur.
            if target.origin() == server.origin() && !done.swap(true, Ordering::SeqCst) {
                let _ = handle.emit_to("main", "desktop:auth-done", json!({ "authorized": true }));
                let handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    if let Some(w) = handle.get_webview_window("lastfm") {
                        let _ = w.destroy();
                    }
                });
            }
            true
        })
        .build()
        .map_err(|e| e.to_string())?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) && !finished.load(Ordering::SeqCst) {
            let _ = handle.emit_to("main", "desktop:auth-done", json!({ "authorized": false }));
        }
    });
    Ok(())
}

#[tauri::command]
async fn mini_command(app: AppHandle, action: String) {
    match action.as_str() {
        "ready" => drop(app.emit_to("mini", "mini:state", shell::playback(&app))),
        "expand" => shell::show(&app),
        "close" => {
            if app.get_webview_window("mini").is_some() {
                shell::toggle_mini(&app);
            }
        }
        "toggle" | "next" | "previous" | "like" => shell::control(&app, &action),
        _ => {}
    }
}

#[tauri::command]
fn mini_seek(app: AppHandle, position: f64) {
    if position.is_finite() {
        shell::send_command(&app, json!({ "action": "seek", "position": position }));
    }
}

/// Fichiers du mini-lecteur, sous `mini://` (la page de Sona, elle, vient de `web/`).
fn mini_files(path: &str) -> Option<(&'static str, &'static str)> {
    Some(match path {
        "/index.html" => ("text/html; charset=utf-8", include_str!("../mini/index.html")),
        "/mini.js" => ("text/javascript; charset=utf-8", include_str!("../mini/mini.js")),
        "/mini.css" => ("text/css; charset=utf-8", include_str!("../mini/mini.css")),
        _ => return None,
    })
}

// ── CD audio ────────────────────────────────────────────────────────────────

/// Les pistes d'un CD servies à la page comme des fichiers WAV (`cdaudio`), avec les plages d'octets.
fn cd_audio(request: tauri::http::Request<Vec<u8>>, responder: tauri::UriSchemeResponder) {
    std::thread::spawn(move || responder.respond(cd_response(&request)));
}

fn cd_response(request: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let reply = |status: u16| tauri::http::Response::builder().status(status).header("Access-Control-Allow-Origin", "*");
    let Some(span) = cd::span(request.uri().path()) else { return reply(404).body(Vec::new()).expect("réponse valide") };
    let total = cd::wav_size(span.sectors);
    // « bytes=début-fin » (fin facultative) ; au plus 384 Ko à la fois : le son démarre sans attendre le reste.
    let (from, to) = request
        .headers()
        .get("range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes="))
        .and_then(|v| v.split_once('-'))
        .map(|(a, b)| (a.parse::<u64>().unwrap_or(0), b.parse::<u64>().ok()))
        .map_or((0, None), |(a, b)| (a, b));
    if from >= total {
        return reply(416).header("Content-Range", format!("bytes */{total}")).body(Vec::new()).expect("réponse valide");
    }
    let to = to.unwrap_or(u64::MAX).min(from + 384 * 1024 - 1).min(total - 1);
    match cd::wav_range(span, from, to) {
        Some(data) => reply(206)
            .header("Content-Type", "audio/wav")
            .header("Accept-Ranges", "bytes")
            .header("Content-Range", format!("bytes {from}-{to}/{total}"))
            .body(data)
            .expect("réponse valide"),
        None => reply(503).body(Vec::new()).expect("réponse valide"),
    }
}

/// Le disque inséré : ses pistes (adresses pour la lecture comprises) et, si `lookup`, ce que MusicBrainz en sait.
#[tauri::command]
async fn desktop_cd(app: AppHandle, lookup: bool) -> Result<Value, String> {
    let Some(found) = tauri::async_runtime::spawn_blocking(cd::scan).await.map_err(|e| e.to_string())? else {
        return Ok(json!({ "present": false }));
    };
    let album = if lookup { disc::lookup(&data_dir(&app), &found).await.ok().flatten() } else { disc::kept(&data_dir(&app), &found) };
    let id = disc::disc_id(&found).map(|(id, _)| id);
    let tracks: Vec<Value> = found
        .audio()
        .enumerate()
        .map(|(i, s)| {
            let named = album.as_ref().and_then(|a| a.tracks.get(i));
            json!({
                "number": s.number,
                "seconds": s.sectors / cd::PER_SECOND,
                "title": named.map_or_else(|| format!("Piste {}", s.number), |t| t.title.clone()),
                "artist": named.map(|t| t.artist.clone()).or_else(|| album.as_ref().map(|a| a.artist.clone())).unwrap_or_default(),
                "url": cd::url(found.drive, s),
            })
        })
        .collect();
    Ok(json!({
        "present": true, "drive": found.drive.to_string(), "id": id, "tracks": tracks, "known": album.is_some(),
        "album": album.as_ref().map(|a| a.title.clone()), "artist": album.as_ref().map(|a| a.artist.clone()),
        "covers": album.map(|a| a.covers).unwrap_or_default(),
    }))
}

#[tauri::command]
async fn desktop_cd_eject(drive: String) -> Result<(), String> {
    let letter = drive.chars().next().ok_or("Lecteur inconnu.")?;
    cd::eject(letter).map_err(|e| e.to_string())
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let id = app.config().identifier.clone();
    win::set_app_id(&id);
    {
        // Un disque arrive ou part : la page relit le lecteur.
        let handle = handle.clone();
        cd::watch(move || { let _ = handle.emit("desktop:cd", ()); });
    }
    let settings = Arc::new(Settings::load(data_dir(&handle)));
    let args: Vec<String> = std::env::args().collect();
    let link = args.iter().find(|a| is_auth_link(a)).cloned();
    app.manage(App {
        wallpaper: wallpaper::Wallpaper::new(data_dir(&handle).join("fond-ecran"), settings.clone()),
        settings,
        now: Mutex::default(),
        pending: Mutex::default(),
        seq: AtomicU64::new(0),
        remote: Mutex::default(),
        remote_error: Mutex::default(),
        discord: discord::Discord::new(),
        updater: Default::default(),
        iphone: Default::default(),
        refused: Mutex::default(),
        game_active: AtomicBool::new(false),
        mic: Mutex::default(),
        paused_by_lock: AtomicBool::new(false),
        tray_key: Mutex::default(),
        thumb_key: Mutex::default(),
        bounds_dirty: AtomicBool::new(false),
        was_maximized: AtomicBool::new(false),
        min_size: Mutex::default(),
        media: Mutex::default(),
        mini_position: Mutex::default(),
        pending_link: Mutex::new(link),
        pending_action: Mutex::new(jump_action(&args)),
        page_ready: AtomicBool::new(false),
    });
    shell::create_window(&handle, args.iter().any(|a| a == "--hidden"))?;
    shell::create_tray(&handle)?;

    let state = handle.state::<App>();
    if state.settings.bool("remoteEnabled") {
        start_remote(&handle);
    }
    state.discord.configure(state.settings.bool("discordEnabled"), &state.settings.str("discordClientId"));
    shell::apply_shortcuts(&handle);
    state.wallpaper.set_enabled(state.settings.bool("coverWallpaper"));
    if let Ok(exe) = std::env::current_exe() {
        let _ = win::jump_list(&id, &exe, &shell::JUMP_ACTIONS);
    }
    // L'ancienne appli avait noté son propre exécutable dans la clé « Run » : on la remet sur celui-ci.
    if released(&handle) && state.settings.bool("launchAtLogin") {
        let _ = launch_at_login(&handle, true);
    }
    iphone::init(&handle);
    updater::init(&handle);
    watch(handle.clone());

    // Application fermée : le lien est dans les arguments ; ouverte : il arrive ici.
    let links = handle.clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            deliver_link(&links, url.as_str());
        }
    });
    // La version publiée prend `sona://` ; un essai seulement sur demande (sinon l'app installée le garde).
    if released(&handle) || args.iter().any(|a| a == "--register-protocol") {
        app.deep_link().register("sona")?;
    }
    Ok(())
}

fn main() {
    tauri::Builder::default()
        // En premier : un second lancement revient à la fenêtre ouverte.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            match jump_action(&args) {
                Some(action) => run_action(app, &action),
                None => shell::show(app),
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("cdaudio", |_, request, responder| cd_audio(request, responder))
        .register_uri_scheme_protocol("mini", |_, request| {
            let (status, kind, body) = match mini_files(request.uri().path()) {
                Some((kind, body)) => (200, kind, body),
                None => (404, "text/plain", ""),
            };
            tauri::http::Response::builder()
                .status(status)
                .header("Content-Type", kind)
                .body(body.as_bytes().to_vec())
                .expect("réponse valide")
        })
        .invoke_handler(tauri::generate_handler![
            desktop_window, desktop_external, desktop_state, desktop_reply, desktop_settings, desktop_set,
            desktop_status, desktop_iphone, desktop_iphone_state, desktop_iphone_pick, desktop_iphone_logs,
            desktop_updates, desktop_save_track, desktop_auth, mini_command, mini_seek, desktop_cd, desktop_cd_eject,
            desktop_outputs, spotify::desktop_spotify_export,
        ])
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("démarrage de Sona impossible")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<App>() {
                    state.bounds_dirty.store(true, Ordering::SeqCst);
                    shell::save_bounds(app);
                    shell::save_mini_position(app);
                    // Le fond d'écran d'avant revient tout de suite.
                    state.wallpaper.restore();
                    iphone::stop(app);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liens_de_connexion() {
        assert!(is_auth_link("sona://auth/callback?code=abc"));
        assert!(is_auth_link("sona://auth/callback"));
        assert!(!is_auth_link("sona://auth/callbackx"));
        assert!(!is_auth_link("sona://autre/chose"));
        assert!(!is_auth_link("sona://auth/callback?code=a b"));
    }

    #[test]
    fn commandes_du_stream_deck_filtrees() {
        let clean = clean_command(&json!({
            "action": "playTrack", "volume": 0.5, "index": "1", "playlist": "../x", "target": "abcdef-1", "eval": "x",
            "track": { "title": "T" },
        }))
        .unwrap();
        assert_eq!(clean, json!({ "action": "playTrack", "volume": 0.5, "target": "abcdef-1", "track": { "title": "T" } }));
        assert!(clean_command(&json!({ "action": "quit" })).is_none());
    }

    #[test]
    fn fichier_enregistre_et_serveur() {
        assert_eq!(file_name("AC/DC - T.N.T. ?"), "AC DC - T.N.T");
        assert_eq!(file_name("   "), "Sona");
        assert_eq!(audio_extension("audio/mpeg; codecs=x"), "mp3");
        assert_eq!(audio_extension(""), "m4a");
        assert!(server_url_ok("https://sona.exemple.fr"));
        assert!(!server_url_ok("ftp://x"));
        assert!(!server_url_ok("https:///x"));
    }
}
