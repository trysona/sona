//! Sona pour Windows, 100 % Rust : interface Slint, réseau reqwest, lecture par Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod auth;
mod beat;
mod cd;
mod cdinfo;
mod cdview;
// Les appels Windows et les icônes de la version Tauri, réutilisés tels quels.
#[path = "../../desktop-rs/src/glyphs.rs"]
mod glyphs;
#[allow(dead_code)]
#[path = "../../desktop-rs/src/win.rs"]
mod win;
mod commands;
mod connect;
mod discord;
mod fond;
mod immersive;
mod halftone;
mod history;
mod home;
mod images;
mod ipc;
mod lists;
mod live;
mod lyrics;
mod menu;
mod offline;
mod party;
mod pet;
mod player;
mod prefs;
mod queue;
mod system;
// Partagés avec la version Tauri : le lien Stream Deck et le fichier de réglages (mêmes clés que l'app Electron).
#[path = "../../desktop-rs/src/remote.rs"]
mod remote;
#[path = "../../desktop-rs/src/settings.rs"]
mod settings;
mod tray;
mod update;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedPixelBuffer, SharedString, VecModel, Weak};

use api::{ApiError, Home, Track};

slint::include_modules!();

/// L'identité de l'appli pour Windows (panneau multimédia, instance unique). Les essais ont la leur.
// Aperçu installé à côté de l'app habituelle : identité et dossier à lui, jusqu'au remplacement.
const APP_ID: &str = if cfg!(debug_assertions) { "app.sona.native.dev" } else { "app.sona.native" };

/// Millisecondes écoulées depuis la création du processus (pour savoir où part le temps au lancement).
fn process_age_ms() -> u64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut ignored) = (FILETIME::default(), FILETIME::default());
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut created, &mut ignored, &mut ignored, &mut ignored);
    }
    let created = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
    // FILETIME : intervalles de 100 ns depuis 1601 ; l'époque Unix est 11 644 473 600 s plus tard.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0) as u64 + 116_444_736_000_000_000;
    now.saturating_sub(created) / 10_000
}

/// `SONA_TIMING=<fichier>` : note chaque étape du lancement dans ce fichier.
fn mark(step: &str) {
    if let Some(file) = std::env::var_os("SONA_TIMING") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
            let _ = writeln!(f, "{:>5} ms  {step}", process_age_ms());
        }
    }
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(if cfg!(debug_assertions) { "Sona-native-dev" } else { "Sona-native" })
}

struct Shared {
    dir: PathBuf,
    session: tokio::sync::Mutex<Option<auth::Session>>,
    home: Mutex<Home>,
    queue: Mutex<queue::Queue>,
    /// Le CD inséré, et de quoi demander à le regarder de nouveau.
    cd: Mutex<cdinfo::Cd>,
    cd_wake: Arc<tokio::sync::Notify>,
    runtime: tokio::runtime::Handle,
    /// Change à chaque demande de paroles.
    words: AtomicU64,
    /// Les titres aimés (clés `source:id`).
    liked: Mutex<HashSet<String>>,
    /// L'écoute en cours (pour l'historique).
    listening: Mutex<Option<history::Listening>>,
    lyrics: Mutex<lyrics::Lyrics>,
    /// Change à chaque titre : des paroles arrivées en retard sont ignorées.
    song: AtomicU64,
    settings: settings::Settings,
    playback: Mutex<live::Playback>,
    /// La lecture vient d'être lancée ici : Sona Connect doit désigner ce PC.
    claim: AtomicBool,
    /// Début de la fenêtre de file envoyée à Sona Connect.
    window_start: AtomicUsize,
    /// Quelque chose a changé ici : à dire tout de suite aux autres appareils.
    changed: Arc<tokio::sync::Notify>,
    /// Position demandée pour le titre qui va commencer, puis pour celui qui vient de commencer.
    wanted_seek: Mutex<Option<f64>>,
    armed_seek: Mutex<Option<f64>>,
    /// Les titres de la liste affichée.
    view: Mutex<Vec<Track>>,
    /// La dernière liste demandée : radio en cours d'écoute, playlist à renommer.
    listed: Mutex<Option<lists::Request>>,
    /// La session d'écoute en cours ; son numéro change quand on la quitte.
    party: Mutex<Option<party::Live>>,
    party_run: AtomicU64,
    /// Titres en cours de téléchargement.
    downloading: Mutex<std::collections::HashSet<String>>,
    /// Change à chaque page demandée : une réponse arrivée en retard est ignorée.
    ticket: AtomicU64,
    /// Quand l'accueil sera à rafraîchir, et si le dernier essai avait réussi.
    next_refresh: Mutex<std::time::Instant>,
    online: AtomicBool,
    /// Change à chaque déconnexion : un accueil demandé avant ne revient pas à l'écran.
    account: AtomicU64,
}

impl Shared {
    /// Un jeton valable (renouvelé si besoin). `None` : pas connecté.
    async fn token(&self) -> Option<String> {
        let mut session = self.session.lock().await;
        if let Some(current) = session.as_ref().filter(|s| s.stale()) {
            match auth::refresh(&current.refresh_token).await {
                Ok(Some(new)) => {
                    keep_session(&self.dir, &new);
                    *session = Some(new);
                }
                Ok(None) => {
                    auth::forget(&self.dir);
                    *session = None;
                }
                Err(_) => {}
            }
        }
        session.as_ref().map(|s| s.access_token.clone()).filter(|t| !t.is_empty())
    }
}

/// Ce qu'une session neuve laisse sur le disque.
fn keep_session(dir: &std::path::Path, session: &auth::Session) {
    auth::save_refresh_token(dir, &session.refresh_token);
    if let Some(id) = api::subject(&session.access_token) {
        offline::set_account(dir, &id);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Un envoi au serveur dont rien ne dépend à l'écran.
fn send(shared: &Arc<Shared>, handle: &tokio::runtime::Handle, method: reqwest::Method, path: String, body: Option<serde_json::Value>) {
    let shared = shared.clone();
    handle.spawn(async move {
        if let Some(token) = shared.token().await {
            if let Err(e) = api::send(method, &path, &token, body).await {
                eprintln!("{path} : {e}");
            }
        }
    });
}

/// Un message passager, visible sur toutes les pages.
fn notify(window: &Weak<MainWindow>, text: impl Into<String>) {
    let text = text.into();
    let _ = window.upgrade_in_event_loop(move |ui| ui.set_notice(text.into()));
}

/// Un envoi demandé par la personne : elle apprend s'il a réussi (`done`) ou pourquoi il a échoué.
fn act(window: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle, path: String, body: serde_json::Value, done: &'static str) {
    let (window, shared) = (window.clone(), shared.clone());
    handle.spawn(async move {
        let result = match shared.token().await {
            Some(token) => api::send(reqwest::Method::POST, &path, &token, Some(body)).await,
            None => Err(ApiError::Unauthorized),
        };
        notify(&window, result.map_or_else(|e| e.to_string(), |()| done.to_string()));
    });
}

// ── Accueil ─────────────────────────────────────────────────────────────

/// Une carte avant d'entrer dans l'interface (les types Slint ne voyagent pas entre fils).
struct Plain {
    id: String,
    title: String,
    subtitle: String,
}

fn card(id: String, title: &str, subtitle: String) -> Plain {
    Plain { id, title: title.into(), subtitle }
}

fn pixels_to_image(p: images::Pixels) -> slint::Image {
    slint::Image::from_rgba8(SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height))
}

/// Montre l'accueil tout de suite (sans pochettes), puis charge celles-ci une à une.
fn show_home(ui: &Weak<MainWindow>, shared: &Arc<Shared>, data: &Home, handle: &tokio::runtime::Handle) {
    let mixes: Vec<(String, String, String, Option<String>)> = home::mixes(data)
        .iter()
        .map(|m| (format!("mix:{}", m.id), m.title.clone(), m.subtitle.clone().unwrap_or_default(), m.covers.first().cloned()))
        .collect();
    let recents: Vec<Track> = home::recents(data).into_iter().take(home::RECENTS_MAX).collect();
    let pins = home::pins(data);
    let mix_urls: Vec<Option<String>> = mixes.iter().map(|m| m.3.clone()).collect();
    let recent_urls: Vec<Option<String>> = recents.iter().map(|t| t.cover_url.clone()).collect();
    let pin_urls: Vec<Option<String>> = pins.iter().map(|p| p.2.clone()).collect();
    let _ = ui.upgrade_in_event_loop(move |ui| {
        let mixes: Vec<Mix> = mixes
            .into_iter()
            .enumerate()
            .map(|(i, (id, title, subtitle, _))| Mix { id: id.into(), label: format!("MIX {}", i + 1).into(), title: title.into(), subtitle: subtitle.into(), ..Default::default() })
            .collect();
        let recents: Vec<Recent> = recents
            .iter()
            .map(|t| Recent { title: t.title.as_str().into(), artist: t.artist.as_str().into(), duration: row(t).duration, cover: Default::default() })
            .collect();
        let pins: Vec<Pin> = pins.into_iter().map(|(id, title, _)| Pin { id: id.into(), title: title.into(), cover: Default::default() }).collect();
        ui.set_mixes(ModelRc::new(VecModel::from(mixes)));
        ui.set_recents(ModelRc::new(VecModel::from(recents)));
        ui.set_pins(ModelRc::new(VecModel::from(pins)));
        ui.set_logged_in(true);
    });
    for (i, url) in mix_urls.into_iter().enumerate() {
        let Some(url) = url else { continue };
        let (ui, dir) = (ui.clone(), shared.dir.clone());
        handle.spawn(async move {
            let Some((plain, hover)) = halftone::load(dir, api::cover_size(&url, 500)).await else { return };
            let _ = ui.upgrade_in_event_loop(move |ui| {
                set_at(&ui.get_mixes(), i, |mix: &mut Mix| {
                    mix.cover = pixels_to_image(plain);
                    mix.cover_hover = pixels_to_image(hover);
                });
            });
        });
    }
    for (i, url) in recent_urls.into_iter().enumerate() {
        let Some(url) = url else { continue };
        let (ui, dir) = (ui.clone(), shared.dir.clone());
        handle.spawn(async move {
            let Some(pixels) = images::load_rounded(dir, api::cover_size(&url, images::SIZE), 0.087).await else { return };
            let _ = ui.upgrade_in_event_loop(move |ui| set_at(&ui.get_recents(), i, |r: &mut Recent| r.cover = pixels_to_image(pixels)));
        });
    }
    for (i, url) in pin_urls.into_iter().enumerate() {
        let Some(url) = url else { continue };
        let (ui, dir) = (ui.clone(), shared.dir.clone());
        handle.spawn(async move {
            let Some(pixels) = images::load_rounded(dir, api::cover_size(&url, images::SIZE), 0.18).await else { return };
            let _ = ui.upgrade_in_event_loop(move |ui| set_at(&ui.get_pins(), i, |p: &mut Pin| p.cover = pixels_to_image(pixels)));
        });
    }
}

/// Modifie une ligne d'un modèle de l'interface, si elle existe encore.
fn set_at<T: Clone + 'static>(model: &ModelRc<T>, index: usize, change: impl FnOnce(&mut T)) {
    if let Some(vec) = model.as_any().downcast_ref::<VecModel<T>>() {
        if let Some(mut item) = vec.row_data(index) {
            change(&mut item);
            vec.set_row_data(index, item);
        }
    }
}

fn greet(ui: &MainWindow, name: &str) {
    let hour = home::local_hour();
    ui.set_greeting_line(home::greeting_line(hour, name).into());
    ui.set_greeting_title(home::greeting(hour).1.into());
    ui.set_initial(name.chars().next().map_or_else(|| "S".to_string(), |c| c.to_uppercase().to_string()).into());
}

fn name_file(dir: &std::path::Path) -> PathBuf {
    dir.join("nom.txt")
}

fn cached_name(dir: &std::path::Path) -> String {
    std::fs::read_to_string(name_file(dir)).map(|s| s.trim().chars().take(30).collect()).unwrap_or_default()
}

/// Les rangées Slint (à construire sur le fil de l'interface).
fn shelf_model(shelves: Vec<(String, Vec<Plain>)>) -> ModelRc<Shelf> {
    let model: Vec<Shelf> = shelves
        .into_iter()
        .map(|(title, cards)| {
            let cards: Vec<Card> = cards
                .into_iter()
                .map(|c| Card { id: c.id.into(), cover: Default::default(), title: c.title.into(), subtitle: c.subtitle.into() })
                .collect();
            Shelf { title: title.into(), cards: ModelRc::new(VecModel::from(cards)) }
        })
        .collect();
    ModelRc::new(VecModel::from(model))
}

/// Charge les pochettes une à une. `page` : le numéro de la page demandée (abandon si on en a changé).
fn load_covers(
    ui: &Weak<MainWindow>,
    shared: &Arc<Shared>,
    urls: Vec<Vec<Option<String>>>,
    handle: &tokio::runtime::Handle,
    target: fn(&MainWindow) -> ModelRc<Shelf>,
    page: Option<u64>,
) {
    for (i, row) in urls.into_iter().enumerate() {
        for (j, url) in row.into_iter().enumerate() {
            let Some(url) = url else { continue };
            let (ui, shared) = (ui.clone(), shared.clone());
            handle.spawn(async move {
                let Some(pixels) = images::load(shared.dir.clone(), api::cover_size(&url, images::SIZE)).await else { return };
                let _ = ui.upgrade_in_event_loop(move |ui| {
                    if page.is_some_and(|p| shared.ticket.load(Ordering::SeqCst) != p) {
                        return;
                    }
                    let Some(shelf) = target(&ui).row_data(i) else { return };
                    let Some(vec) = shelf.cards.as_any().downcast_ref::<VecModel<Card>>() else { return };
                    if let Some(mut card) = vec.row_data(j) {
                        card.cover = pixels_to_image(pixels);
                        vec.set_row_data(j, card);
                    }
                });
            });
        }
    }
}

fn cache_file(dir: &std::path::Path) -> PathBuf {
    dir.join("accueil.json")
}

fn read_cached_home(dir: &std::path::Path) -> Option<Home> {
    serde_json::from_slice(&std::fs::read(cache_file(dir)).ok()?).ok()
}

fn write_cached_home(dir: &std::path::Path, home: &Home) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(text) = serde_json::to_vec(home) {
        let _ = std::fs::write(cache_file(dir), text);
    }
}

// ── Listes de titres ────────────────────────────────────────────────────

fn clear_list(ui: &MainWindow, status: &str) {
    ui.set_rows(ModelRc::new(VecModel::from(Vec::<Row>::new())));
    ui.set_list_title(SharedString::new());
    ui.set_list_subtitle(SharedString::new());
    ui.set_list_cover(Default::default());
    ui.set_list_tint(slint::Color::from_argb_u8(0, 0, 0, 0));
    ui.set_list_status(status.into());
    ui.set_list_shelves(shelf_model(Vec::new()));
    ui.set_list_editable(false);
    ui.set_list_tabs(ModelRc::new(VecModel::from(Vec::<SharedString>::new())));
}

fn refresh_pins(window: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle) {
    let (window, shared, handle) = (window.clone(), shared.clone(), handle.clone());
    let _ = window.clone().upgrade_in_event_loop(move |_| {
        let home = lock(&shared.home).clone();
        write_cached_home(&shared.dir, &home);
        show_home(&window, &shared, &home, &handle);
    });
}

/// Renomme (`Some`) ou supprime (`None`) la playlist affichée.
fn edit_playlist(window: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle, name: Option<String>) {
    let Some(lists::Request::Playlist(id)) = lock(&shared.listed).clone() else { return };
    let (window, shared, runtime) = (window.clone(), shared.clone(), handle.clone());
    handle.spawn(async move {
        let Some(token) = shared.token().await else { return };
        let path = format!("/me/playlists/{}", api::encode(&id));
        let (method, body) = match &name {
            Some(name) => (reqwest::Method::PATCH, Some(serde_json::json!({ "name": name }))),
            None => (reqwest::Method::DELETE, None),
        };
        if let Err(e) = api::send(method, &path, &token, body).await {
            let message = e.to_string();
            let _ = window.upgrade_in_event_loop(move |ui| ui.set_list_status(message.into()));
            return;
        }
        {
            let mut home = lock(&shared.home);
            match &name {
                Some(name) => home.playlists.iter_mut().filter(|p| p.id == id).for_each(|p| p.name = name.clone()),
                None => home.playlists.retain(|p| p.id != id),
            }
        }
        refresh_pins(&window, &shared, &runtime);
        let _ = window.upgrade_in_event_loop(move |ui| match name {
            Some(name) => ui.set_list_title(name.into()),
            None => ui.invoke_navigate("library".into()),
        });
    });
}

// ── Écoute ensemble ─────────────────────────────────────────────────────

fn party_status(window: &Weak<MainWindow>, text: String) {
    let _ = window.upgrade_in_event_loop(move |ui| ui.set_party_status(text.into()));
}

/// La session telle qu'affichée (fil de l'interface).
fn show_party(ui: &MainWindow, shared: &Arc<Shared>) {
    let live = lock(&shared.party);
    let snap = live.as_ref().map(|l| &l.snap);
    ui.set_party_code(snap.map(|s| s.code.clone()).unwrap_or_default().into());
    ui.set_party_host(snap.is_some_and(|s| s.is_host));
    let people = snap.map(|s| s.members.iter().map(|m| if m.is_host { format!("{} (hôte)", m.name) } else { m.name.clone() }).collect::<Vec<_>>().join(", "));
    ui.set_party_members(people.unwrap_or_default().into());
    let playing = snap.and_then(|s| s.track.as_ref()).map(|t| format!("{} — {}", t.title, t.artist));
    ui.set_party_track(playing.unwrap_or_else(|| "Rien ne joue pour l'instant".into()).into());
    let queue: Vec<Row> = snap.map(|s| s.queue.iter().map(|p| Row { subtitle: format!("{} · proposé par {}", p.track.artist, p.by).into(), ..row(&p.track) }).collect()).unwrap_or_default();
    ui.set_party_queue(ModelRc::new(VecModel::from(queue)));
}

/// Les sessions en cours chez les amis.
fn party_list(window: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle) {
    let (window, shared) = (window.clone(), shared.clone());
    handle.spawn(async move {
        let Some(token) = shared.token().await else { return };
        match api::get::<serde_json::Value>("/party/active", &token).await {
            Ok(found) => {
                let sessions: Vec<(String, String, String)> = found
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        let code = p["code"].as_str()?.to_string();
                        let host = format!("Chez {}", p["host_name"].as_str().unwrap_or("?"));
                        let detail = p["track"]["title"].as_str().map_or_else(|| "Rien ne joue".into(), str::to_string);
                        Some((code, host, detail))
                    })
                    .collect();
                let _ = window.upgrade_in_event_loop(move |ui| {
                    let cards: Vec<Session> = sessions.into_iter().map(|(code, host, detail)| Session { code: code.into(), host: host.into(), detail: detail.into() }).collect();
                    ui.set_party_sessions(ModelRc::new(VecModel::from(cards)));
                });
            }
            Err(e) => party_status(&window, e.to_string()),
        }
    });
}

/// Entre dans une session (`path` : création ou arrivée) puis la relit tant qu'on y reste.
fn party_enter(window: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle, path: String) {
    let run = shared.party_run.fetch_add(1, Ordering::SeqCst) + 1;
    party_status(window, "Connexion à la session…".into());
    let (window, shared) = (window.clone(), shared.clone());
    handle.spawn(async move {
        let Some(token) = shared.token().await else { return party_status(&window, "Pas connecté : réessaie dans un instant.".into()) };
        let joined = api::create(&path, &token, serde_json::json!({})).await.and_then(|v| serde_json::from_value::<party::Snapshot>(v).map_err(|e| ApiError::Other(format!("Réponse illisible : {e}"))));
        let snap = match joined {
            Ok(snap) => snap,
            Err(e) => return party_status(&window, e.to_string()),
        };
        if shared.party_run.load(Ordering::SeqCst) != run {
            return;
        }
        let code = api::encode(&snap.code);
        *lock(&shared.party) = Some(party::Live::new(snap));
        party_status(&window, String::new());
        // Le serveur ne répond que quand quelque chose change, au plus tard après 20 s.
        while shared.party_run.load(Ordering::SeqCst) == run {
            let shown = shared.clone();
            let _ = window.upgrade_in_event_loop(move |ui| show_party(&ui, &shown));
            let Some(version) = lock(&shared.party).as_ref().map(|l| l.snap.version) else { break };
            let Some(token) = shared.token().await else { break };
            let fresh = api::get::<party::Snapshot>(&format!("/party/{code}?since={version}&wait=20"), &token).await;
            if shared.party_run.load(Ordering::SeqCst) != run {
                return;
            }
            match fresh {
                Ok(snap) => {
                    if let Some(live) = lock(&shared.party).as_mut() {
                        live.update(snap);
                    }
                }
                Err(ApiError::Refused(403 | 404, _)) => {
                    *lock(&shared.party) = None;
                    party_status(&window, "La session d'écoute est terminée.".into());
                    let shown = shared.clone();
                    let _ = window.upgrade_in_event_loop(move |ui| show_party(&ui, &shown));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(2500)).await,
            }
        }
    });
}

fn party_leave(ui: &MainWindow, shared: &Arc<Shared>, handle: &tokio::runtime::Handle) {
    shared.party_run.fetch_add(1, Ordering::SeqCst);
    let left = lock(&shared.party).take();
    if let Some(live) = left {
        send(shared, handle, reqwest::Method::POST, format!("/party/{}/leave", api::encode(&live.snap.code)), None);
    }
    show_party(ui, shared);
    party_list(&ui.as_weak(), shared, handle);
}

/// Un envoi dont la réponse est le nouvel état de la session.
fn party_post(shared: &Arc<Shared>, handle: &tokio::runtime::Handle, path: String, body: serde_json::Value) {
    let shared = shared.clone();
    handle.spawn(async move {
        let Some(token) = shared.token().await else { return };
        match api::create(&path, &token, body).await {
            Ok(v) => {
                if let (Ok(snap), Some(live)) = (serde_json::from_value::<party::Snapshot>(v), lock(&shared.party).as_mut()) {
                    if snap.code == live.snap.code {
                        live.update(snap);
                    }
                }
            }
            Err(e) => {
                eprintln!("{path} : {e}");
                if let Some(live) = lock(&shared.party).as_mut() {
                    live.sent = None;
                }
            }
        }
    });
}

impl Ui {
    /// Une fois par seconde : l'hôte publie et exécute, l'invité suit.
    fn party_tick(&self, player: &player::Player) {
        let state = player.state();
        let mut guard = lock(&self.shared.party);
        let Some(live) = guard.as_mut() else { return };
        let current = lock(&self.shared.queue).current().cloned();
        let key = current.as_ref().map(api::Track::key).unwrap_or_default();
        let code = api::encode(&live.snap.code);
        if !live.snap.is_host {
            let action = party::follow(&live.snap, live.fetched.elapsed().as_secs_f64(), &key, state.position, state.duration, state.playing);
            drop(guard);
            match action {
                party::Follow::Load(track, position) => {
                    *lock(&self.shared.wanted_seek) = (position > 1.0).then_some(position);
                    self.play_list(vec![*track], 0);
                }
                party::Follow::Pause => player.pause(),
                party::Follow::Resume => player.resume(),
                party::Follow::Seek(position) => player.seek(position),
                party::Follow::Nothing => {}
            }
            return;
        }
        let mut orders = Vec::new();
        for order in &live.snap.commands {
            if order.id > live.last_order {
                live.last_order = order.id;
                orders.push(order.action.clone());
            }
        }
        let skip = live.snap.skip.needed > 0 && live.snap.skip.votes >= live.snap.skip.needed && live.skipped != key && live.snap.track.as_ref().is_some_and(|t| t.key() == key);
        if skip {
            live.skipped = key.clone();
            orders.push("next".into());
        }
        // La proposition la mieux placée : tout de suite si rien n'est prévu, sinon dans les 25 dernières secondes.
        let (nothing_next, ending) = {
            let queue = lock(&self.shared.queue);
            (queue.index() + 1 >= queue.tracks().len(), state.duration > 0.0 && state.duration - state.position < 25.0)
        };
        let taken = live.snap.queue.first().filter(|_| current.is_some() && live.taken != key && (nothing_next || ending)).cloned();
        if let Some(proposal) = &taken {
            live.taken = key.clone();
            live.snap.queue.remove(0);
            party_post(&self.shared, &self.handle, format!("/party/{code}/queue/consume"), serde_json::json!({ "ids": [proposal.id] }));
        }
        let paused = !state.playing;
        // Pendant le chargement d'un titre, on ne publie rien : la position ne veut encore rien dire.
        let ready = current.is_none() || state.duration > 0.0;
        let now = std::time::Instant::now();
        if ready && party::must_publish(live.sent.as_ref(), &key, paused, state.position, now) {
            live.sent = Some(party::Sent { key: key.clone(), paused, position: state.position, at: now });
            party_post(&self.shared, &self.handle, format!("/party/{code}/state"), serde_json::json!({ "track": current.as_ref().filter(|t| t.source != cd::SOURCE), "position": state.position.max(0.0), "paused": paused }));
        }
        drop(guard);
        if let Some(proposal) = taken {
            lock(&self.shared.queue).insert_next(proposal.track);
            self.show_queue();
        }
        let Some(ui) = self.window.upgrade() else { return };
        for order in orders {
            match order.as_str() {
                "pause" => player.pause(),
                "play" => player.resume(),
                "next" => ui.invoke_play_next(),
                "previous" => ui.invoke_play_previous(),
                _ => {}
            }
        }
    }
}

fn show_offline(ui: &MainWindow, shared: &Arc<Shared>) {
    let tracks = offline::tracks(&shared.dir);
    ui.set_list_title("Hors ligne".into());
    ui.set_list_subtitle(format!("{} sur ce PC", tracks.len()).into());
    ui.set_list_status(if tracks.is_empty() { "Rien pour l'instant : menu « … » d'un titre, « Écouter hors ligne »." } else { "" }.into());
    ui.set_rows(ModelRc::new(VecModel::from(tracks.iter().map(row).collect::<Vec<_>>())));
    *lock(&shared.view) = tracks;
}

/// Change de page tout de suite, puis remplit la liste quand le serveur a répondu.
fn open_list(window: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle, request: lists::Request) {
    let ticket = shared.ticket.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(ui) = window.upgrade() {
        clear_list(&ui, "Chargement…");
        let search = matches!(request, lists::Request::Search(_));
        ui.set_page(if search { "search" } else { "list" }.into());
        ui.set_library_active(matches!(request, lists::Request::Library));
        ui.set_section(request.section().into());
        ui.set_list_editable(matches!(request, lists::Request::Playlist(_)));
        *lock(&shared.listed) = Some(request.clone());
        if let lists::Request::Stats(period) = request {
            ui.set_list_tabs(ModelRc::new(VecModel::from(lists::PERIODS.iter().map(|(_, name)| SharedString::from(*name)).collect::<Vec<_>>())));
            ui.set_list_tab(period as i32);
        }
    }
    // Pages lues sur ce PC, sans serveur.
    if matches!(request, lists::Request::Offline | lists::Request::Cd) {
        if let Some(ui) = window.upgrade() {
            if matches!(request, lists::Request::Cd) {
                cdview::show(&ui, shared);
            } else {
                show_offline(&ui, shared);
            }
        }
        return;
    }
    let (window, shared, runtime) = (window.clone(), shared.clone(), handle.clone());
    handle.spawn(async move {
        let result = match shared.token().await {
            Some(token) => lists::fetch(&request, &token).await,
            None => Err(ApiError::Unauthorized),
        };
        if shared.ticket.load(Ordering::SeqCst) != ticket {
            return;
        }
        match result {
            Ok(listing) => {
                *shared.view.lock().unwrap_or_else(|e| e.into_inner()) = listing.tracks.clone();
                let cover = match &listing.cover {
                    Some(url) => images::load(shared.dir.clone(), api::cover_size(url, images::SIZE)).await,
                    None => None,
                };
                let mut urls = Vec::new();
                let shelves: Vec<(String, Vec<Plain>)> = listing
                    .shelves
                    .into_iter()
                    .map(|(title, cards)| {
                        urls.push(cards.iter().map(|c| c.cover.clone()).collect::<Vec<_>>());
                        (title, cards.into_iter().map(|c| card(c.id, &c.title, c.subtitle)).collect())
                    })
                    .collect();
                let (title, subtitle, tracks) = (listing.title, listing.subtitle, listing.tracks);
                let asked = shared.clone();
                let _ = window.upgrade_in_event_loop(move |ui| {
                    // La pochette a pu prendre du temps : une autre page a peut-être été ouverte depuis.
                    if asked.ticket.load(Ordering::SeqCst) != ticket {
                        return;
                    }
                    let rows: Vec<Row> = tracks.iter().map(row).collect();
                    ui.set_list_status(if rows.is_empty() && shelves.is_empty() { "Rien à afficher." } else { "" }.into());
                    ui.set_list_title(title.into());
                    ui.set_list_subtitle(subtitle.into());
                    if let Some(pixels) = cover {
                        ui.set_list_tint(images::tint(&pixels));
                        ui.set_list_cover(pixels_to_image(pixels));
                    }
                    ui.set_rows(ModelRc::new(VecModel::from(rows)));
                    ui.set_list_shelves(shelf_model(shelves));
                });
                load_covers(&window, &shared, urls, &runtime, |ui| ui.get_list_shelves(), Some(ticket));
            }
            Err(e) => {
                let message = e.to_string();
                let _ = window.upgrade_in_event_loop(move |ui| {
                    if shared.ticket.load(Ordering::SeqCst) == ticket {
                        ui.set_list_status(message.into());
                    }
                });
            }
        }
    });
}

/// `sona://` ouvre cet exécutable : nécessaire pour revenir de la connexion dans le navigateur.
/// Seulement sur demande (`--register-protocol`) tant que l'app habituelle est installée.
fn register_protocol() -> windows_registry::Result<()> {
    let exe = std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_default();
    let key = windows_registry::CURRENT_USER.create(r"Software\Classes\sona")?;
    key.set_string("", "URL:Sona")?;
    key.set_string("URL Protocol", "")?;
    key.create(r"shell\open\command")?.set_string("", format!("\"{exe}\" \"%1\""))
}

// ── Lecture ─────────────────────────────────────────────────────────────

fn mmss(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

struct Ui {
    window: Weak<MainWindow>,
    shared: Arc<Shared>,
    handle: tokio::runtime::Handle,
}

impl Ui {
    /// Remplace la file par ces titres et commence à `index`.
    fn play_list(&self, tracks: Vec<Track>, index: usize) {
        if index >= tracks.len() {
            return;
        }
        lock(&self.shared.queue).set(tracks, index);
        self.shared.claim.store(true, Ordering::SeqCst);
        let start = lock(&self.shared.queue).index();
        self.play_at(start);
    }

    /// Une commande de Sona Connect ou du Stream Deck.
    fn obey(&self, command: commands::Command, player: &player::Player) {
        use commands::Command as C;
        let Some(ui) = self.window.upgrade() else { return };
        let has_track = lock(&self.shared.queue).current().is_some();
        match command {
            C::Play if has_track => player.resume(),
            C::Pause => player.pause(),
            C::Toggle if has_track => player.toggle(),
            C::Next => ui.invoke_play_next(),
            C::Previous => ui.invoke_play_previous(),
            C::Seek(position) => player.seek(position),
            C::Volume(volume) => {
                ui.set_volume(volume);
                ui.invoke_set_volume(volume);
            }
            C::Shuffle => ui.invoke_toggle_shuffle(),
            C::Repeat => ui.invoke_toggle_repeat(),
            C::Like => ui.invoke_toggle_like(),
            C::Load { tracks, index, position } => {
                lock(&self.shared.queue).set(tracks, index);
                self.shared.claim.store(true, Ordering::SeqCst);
                *lock(&self.shared.wanted_seek) = (position > 1.0).then_some(position);
                let start = lock(&self.shared.queue).index();
                self.play_at(start);
            }
            C::WindowIndex(i) => self.play_at(self.shared.window_start.load(Ordering::SeqCst) + i),
            C::Jump(i) => self.play_at(i),
            C::Remove(i) => {
                lock(&self.shared.queue).remove(i);
                self.show_queue();
            }
            C::PlayNow(track) => {
                let at = {
                    let mut queue = lock(&self.shared.queue);
                    let at = if queue.current().is_some() { queue.index() + 1 } else { 0 };
                    queue.insert_next(track);
                    at
                };
                self.play_at(at);
            }
            C::PlayNext(track) => {
                lock(&self.shared.queue).insert_next(track);
                self.show_queue();
            }
            C::Append(track) => {
                lock(&self.shared.queue).append(track);
                self.show_queue();
            }
            C::Play | C::Toggle => {}
        }
        self.shared.changed.notify_one();
    }

    /// La file, le titre en cours et son cœur, tels qu'affichés.
    fn show_queue(&self) {
        let Some(ui) = self.window.upgrade() else { return };
        let queue = lock(&self.shared.queue);
        let rows: Vec<Row> = queue.tracks().iter().map(row).collect();
        ui.set_queue_rows(ModelRc::new(VecModel::from(rows)));
        ui.set_queue_index(queue.index() as i32);
        ui.set_now_key(queue.current().map(api::Track::key).unwrap_or_default().into());
        ui.set_shuffle(queue.shuffle);
        ui.set_repeat(queue.repeat);
        ui.set_liked(queue.current().is_some_and(|t| self.shared.is_liked(t)));
        ui.set_can_like(queue.current().is_none_or(|t| self.shared.known(t).is_some()));
    }

    /// Les paroles du titre, demandées dès qu'il commence : le volet s'ouvre sans attendre.
    /// `None` : une piste de CD que le catalogue ne connaît pas (ou pas encore).
    fn load_lyrics(&self, track: Option<Track>) {
        let words = self.shared.words.fetch_add(1, Ordering::SeqCst) + 1;
        let song = self.shared.song.load(Ordering::SeqCst);
        *lock(&self.shared.lyrics) = Default::default();
        if let Some(ui) = self.window.upgrade() {
            ui.set_lyric_lines(ModelRc::new(VecModel::from(Vec::<SharedString>::new())));
            ui.set_lyric_current(-1);
            ui.set_lyrics_status(if track.is_some() { "Recherche des paroles…" } else { "Pas de paroles pour ce titre du CD." }.into());
        }
        let Some(track) = track else { return };
        let (shared, window) = (self.shared.clone(), self.window.clone());
        self.handle.spawn(async move {
            let result = match shared.token().await {
                Some(token) => lyrics::fetch(&track, &token).await,
                None => Err(ApiError::Unauthorized),
            };
            if shared.song.load(Ordering::SeqCst) != song || shared.words.load(Ordering::SeqCst) != words {
                return;
            }
            let (found, status) = match result {
                Ok(found) => {
                    let status = found.status().to_string();
                    (found, status)
                }
                Err(e) => (lyrics::Lyrics::default(), format!("Paroles indisponibles : {e}")),
            };
            let lines: Vec<String> = found.lines.iter().map(|l| l.text.clone()).collect();
            *lock(&shared.lyrics) = found;
            let _ = window.upgrade_in_event_loop(move |ui| {
                let lines: Vec<SharedString> = lines.into_iter().map(Into::into).collect();
                ui.set_lyric_lines(ModelRc::new(VecModel::from(lines)));
                ui.set_lyrics_status(status.into());
            });
        });
    }

    /// Joue la liste affichée ; si c'est une radio, elle se rechargera toute seule.
    fn play_view(&self, index: usize) {
        let tracks = lock(&self.shared.view).clone();
        let radio = match &*lock(&self.shared.listed) {
            Some(lists::Request::Radio(id)) => Some(id.clone()),
            _ => None,
        };
        if index >= tracks.len() {
            return;
        }
        self.play_list(tracks, index);
        lock(&self.shared.queue).radio = radio;
        self.refill_radio();
    }

    fn refill_radio(&self) {
        let Some(radio) = lock(&self.shared.queue).refill() else { return };
        let (shared, window, handle) = (self.shared.clone(), self.window.clone(), self.handle.clone());
        self.handle.spawn(async move {
            let Some(token) = shared.token().await else { return };
            let Ok(listing) = lists::fetch(&lists::Request::Radio(radio.clone()), &token).await else { return };
            {
                let mut queue = lock(&shared.queue);
                if queue.radio.as_ref() != Some(&radio) {
                    return;
                }
                queue.extend_new(listing.tracks);
            }
            shared.changed.notify_one();
            let _ = window.upgrade_in_event_loop(move |ui| Ui { window: ui.as_weak(), shared, handle }.show_queue());
        });
    }

    /// Joue le titre de rang `index` dans la file.
    fn play_at(&self, index: usize) {
        let track = {
            let mut queue = lock(&self.shared.queue);
            if !queue.jump(index) {
                return;
            }
            let Some(track) = queue.current().cloned() else { return };
            track
        };
        let disc = track.source == cd::SOURCE;
        let disc_url = lock(&self.shared.cd).url(&track).filter(|_| disc);
        if disc && disc_url.is_none() {
            return notify(&self.window, "Ce CD n'est plus dans le lecteur.");
        }
        // Une piste de CD ne compte que sous le nom du titre retrouvé dans le catalogue.
        let known = self.shared.known(&track);
        let listening = known.clone().map(history::Listening::new);
        match &listening {
            Some(l) => send(&self.shared, &self.handle, reqwest::Method::POST, "/plays/now".into(), Some(l.now_playing())),
            None => send(&self.shared, &self.handle, reqwest::Method::DELETE, "/plays/now".into(), None),
        }
        *lock(&self.shared.listening) = listening;
        // Numéro de ce lancement : si un autre titre est demandé entre-temps, celui-ci se tait.
        let play = self.shared.song.fetch_add(1, Ordering::SeqCst) + 1;
        self.show_queue();
        self.refill_radio();
        self.load_lyrics(known);
        if let Some(url) = disc_url {
            let Some(ui) = self.window.upgrade() else { return };
            ui.set_now_title(track.title.as_str().into());
            ui.set_now_artist(track.artist.as_str().into());
            self.cd_art(&track);
            self.identify(&track);
            let album = track.album.unwrap_or_default();
            return ui.invoke_start_playback(url.into(), track.title.into(), track.artist.into(), album.into(), track.cover_url.unwrap_or_default().into());
        }
        let (shared, window) = (self.shared.clone(), self.window.clone());
        // Le jeton peut devoir être renouvelé : on le prend hors du fil de l'interface, puis on revient lancer le titre.
        self.handle.spawn(async move {
            let url = match offline::file(&shared.dir, &track) {
                Some(path) => format!("file:///{}", path.display().to_string().replace('\\', "/")),
                None => {
                    let Some(token) = shared.token().await else { return notify(&window, "Lecture impossible : pas connecté au serveur.") };
                    api::stream_url(&track, &token)
                }
            };
            let cover_url = track.cover_url.clone();
            let cover = match &cover_url {
                Some(u) => images::load(shared.dir.clone(), api::cover_size(u, images::SIZE)).await,
                None => None,
            };
            let big_url = cover_url.clone();
            let cover_key = track.key();
            let asked = shared.clone();
            let _ = window.upgrade_in_event_loop(move |ui| {
                if asked.song.load(Ordering::SeqCst) != play {
                    return;
                }
                ui.set_now_title(track.title.clone().into());
                ui.set_now_artist(track.artist.clone().into());
                ui.set_now_tint(cover.as_ref().map(images::tint).unwrap_or_else(|| slint::Color::from_argb_u8(0, 0, 0, 0)));
                ui.set_now_cover(cover.map(pixels_to_image).unwrap_or_default());
                ui.set_now_art(Default::default());
                ui.invoke_start_playback(SharedString::from(url), track.title.into(), track.artist.into(), track.album.unwrap_or_default().into(), cover_url.unwrap_or_default().into());
            });
            // La grande pochette tramée de la vue « En lecture ».
            let Some(big_url) = big_url else { return };
            let Some((art, _)) = images::big(shared.dir.clone(), api::cover_size(&big_url, 700)).await else { return };
            fond::announce(fond::palette(&art));
            if let Some(bytes) = images::bytes(&shared.dir, &api::cover_size(&big_url, 700)).await {
                immersive::set_cover(cover_key, bytes);
            }
            let _ = window.upgrade_in_event_loop(move |ui| {
                if shared.song.load(Ordering::SeqCst) == play {
                    ui.set_now_art(pixels_to_image(art));
                }
            });
        });
    }

    fn follow(&self, step: queue::Step, player: &player::Player) {
        match step {
            queue::Step::Replay => {
                player.seek(0.0);
                player.resume();
            }
            queue::Step::Play(index) => self.play_at(index),
            queue::Step::Stop => {}
        }
    }

    fn toggle_like(&self) {
        let Some(track) = lock(&self.shared.queue).current().cloned() else { return };
        self.like(&track);
    }

    fn like(&self, track: &Track) {
        let Some(track) = self.shared.known(track) else { return notify(&self.window, "« J'aime » indisponible : cette piste du CD n'a pas été retrouvée dans Sona.") };
        let add = {
            let mut liked = lock(&self.shared.liked);
            if liked.remove(&track.key()) {
                false
            } else {
                liked.insert(track.key())
            }
        };
        let (method, path, body) = if add {
            let body = serde_json::json!({ "source": track.source, "source_id": track.source_id });
            (reqwest::Method::POST, "/library/track".to_string(), Some(body))
        } else {
            (reqwest::Method::DELETE, format!("/library/track/{}/{}", api::encode(&track.source), api::encode(&track.source_id)), None)
        };
        let (shared, window, handle, key) = (self.shared.clone(), self.window.clone(), self.handle.clone(), track.key());
        self.handle.spawn(async move {
            let result = match shared.token().await {
                Some(token) => api::send(method, &path, &token, body).await,
                None => Err(ApiError::Unauthorized),
            };
            let Err(e) = result else { return };
            // Refusé : le cœur revient à sa place.
            {
                let mut liked = lock(&shared.liked);
                if add {
                    liked.remove(&key);
                } else {
                    liked.insert(key);
                }
            }
            notify(&window, e.to_string());
            let _ = window.upgrade_in_event_loop(move |ui| Ui { window: ui.as_weak(), shared, handle }.show_queue());
        });
        self.show_queue();
    }

    fn save_prefs(&self) {
        let Some(ui) = self.window.upgrade() else { return };
        let queue = lock(&self.shared.queue);
        let mut saved = prefs::load(&self.shared.dir);
        (saved.volume, saved.shuffle, saved.repeat) = (ui.get_volume(), queue.shuffle, queue.repeat);
        prefs::save(&self.shared.dir, saved);
    }
}

fn row(t: &Track) -> Row {
    Row {
        key: t.key().into(),
        title: t.title.as_str().into(),
        subtitle: t.artist.as_str().into(),
        duration: t.duration_seconds.map(|s| mmss(s as f64)).unwrap_or_default().into(),
    }
}

/// L'état de « En lecture » pour la page web (la file autour du titre, les boutons, les paroles).
fn immersive_state(shared: &Shared, ui: &MainWindow, state: &player::State, lyrics: bool) -> String {
    let (base, index, tracks, shuffle, repeat) = {
        let queue = lock(&shared.queue);
        let index = queue.index();
        let base = index.saturating_sub(5);
        let tracks: Vec<serde_json::Value> = queue
            .tracks()
            .iter()
            .skip(base)
            .take(110)
            .map(|t| {
                serde_json::json!({
                    "source": t.source, "source_id": t.source_id, "title": t.title, "artist": t.artist,
                    "album": t.album, "cover_url": t.cover_url.as_deref().map(|u| api::cover_size(u, 640)),
                })
            })
            .collect();
        (base, index, tracks, queue.shuffle, queue.repeat)
    };
    let mut out = serde_json::json!({
        "base": base, "index": index, "queue": tracks, "liked": ui.get_liked(), "shuffle": shuffle, "repeat": repeat,
        "volume": ui.get_volume(), "playing": state.playing, "position": state.position, "duration": state.duration,
    });
    if lyrics {
        out["lyrics"] = if ui.get_lyrics_status() == "Recherche des paroles…" {
            serde_json::Value::Null
        } else {
            serde_json::to_value(&*lock(&shared.lyrics)).unwrap_or_default()
        };
    }
    out.to_string()
}

fn main() {
    mark("main");
    let identity = APP_ID.replace('.', "-");
    let link = std::env::args().find(|a| a.starts_with("sona://"));
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("moteur réseau");
    let handle = runtime.handle().clone();
    let (messages_tx, mut messages_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let primary = {
        let _guard = runtime.enter();
        ipc::listen(&identity, messages_tx).is_some()
    };
    if !primary {
        // Une autre Sona tourne : on lui donne le lien (ou on lui dit de se montrer), puis on s'en va.
        let _ = ipc::send(&identity, link.as_deref().unwrap_or("show"));
        return;
    }

    mark("moteur réseau et instance unique");
    player::set_app_id(APP_ID);
    let dir = data_dir();
    // Un essai ne renouvelle jamais la session : le jeton de renouvellement ne sert qu'une fois.
    let trial = std::env::var_os("SONA_SHOT").is_some() || std::env::var_os("SONA_TEST_URL").is_some();
    let stored = auth::load_refresh_token(&dir);
    let signed_in = stored.is_some();
    let shared = Arc::new(Shared {
        dir: dir.clone(),
        session: tokio::sync::Mutex::new(stored.filter(|_| !trial).map(auth::Session::pending)),
        home: Default::default(),
        queue: Default::default(),
        cd: Default::default(),
        cd_wake: Default::default(),
        runtime: handle.clone(),
        words: AtomicU64::new(0),
        liked: Default::default(),
        listening: Default::default(),
        lyrics: Default::default(),
        song: AtomicU64::new(0),
        settings: settings::Settings::load(dir.clone()),
        playback: Default::default(),
        claim: AtomicBool::new(false),
        window_start: AtomicUsize::new(0),
        changed: Default::default(),
        wanted_seek: Default::default(),
        armed_seek: Default::default(),
        view: Default::default(),
        listed: Default::default(),
        party: Default::default(),
        party_run: Default::default(),
        downloading: Default::default(),
        ticket: AtomicU64::new(0),
        next_refresh: Mutex::new(std::time::Instant::now()),
        online: AtomicBool::new(true),
        account: Default::default(),
    });
    if std::env::args().any(|a| a == "--register-protocol") {
        if let Err(e) = register_protocol() {
            eprintln!("lien sona:// non enregistré : {e}");
        }
    }
    let window = MainWindow::new().expect("fenêtre");
    mark("fenêtre créée");
    let weak = window.as_weak();

    // Lecteur (sur le fil de l'interface : Windows y livre ses évènements dans la fenêtre).
    let ended = weak.clone();
    let failed = weak.clone();
    let buttons = weak.clone();
    let player = Rc::new(
        player::Player::new(
            move || {
                let _ = ended.upgrade_in_event_loop(|ui| ui.invoke_track_ended());
            },
            move |message| notify(&failed, format!("Lecture impossible : {message}")),
            move |action| {
                let _ = buttons.upgrade_in_event_loop(move |ui| if action == "next" { ui.invoke_play_next() } else { ui.invoke_play_previous() });
            },
        )
        .expect("lecteur"),
    );
    mark("lecteur créé");
    let ui = Rc::new(Ui { window: weak.clone(), shared: shared.clone(), handle: handle.clone() });
    {
        // Les réglages du lecteur retrouvés.
        let saved = prefs::load(&dir);
        window.set_volume(saved.volume);
        player.set_volume(saved.volume as f64);
        let mut queue = lock(&shared.queue);
        queue.shuffle = saved.shuffle;
        queue.repeat = saved.repeat;
        window.set_shuffle(saved.shuffle);
        window.set_repeat(saved.repeat);
        // La fenêtre retrouve sa taille.
        if saved.fits(saved.width, saved.height) {
            window.window().set_size(slint::LogicalSize::new(saved.width, saved.height));
        }
        if saved.maximized {
            window.window().set_maximized(true);
        }
    }
    window.global::<Motion>().set_calm(pet::reduced_motion());
    {
        let dir = dir.clone();
        handle.spawn_blocking(move || images::prune(&dir, images::CACHE_MAX));
    }

    let beats = beat::Beats::default();
    {
        let (player, beats, weak, shared) = (player.clone(), beats.clone(), weak.clone(), shared.clone());
        window.on_start_playback(move |url, title, artist, album, cover| {
            // Un CD est relu à petit pas (voir `cd::read_all`) pour y repérer les kicks, seulement quand la vue les utilise.
            beats.load(url.to_string());
            let wanted = lock(&shared.wanted_seek).take();
            *lock(&shared.armed_seek) = wanted;
            let cover = cover.to_string();
            if let Err(e) = player.play(&url, &title, &artist, &album, Some(cover.as_str()).filter(|c| !c.is_empty())) {
                notify(&weak, format!("Lecture impossible : {e}"));
            }
        });
    }
    // « Suivant » (boutons, touches multimédia) et fin naturelle du titre, où « répéter » s'applique.
    {
        let (ui, shared, player) = (ui.clone(), shared.clone(), player.clone());
        window.on_track_ended(move || {
            let step = lock(&shared.queue).next(true);
            ui.follow(step, &player);
        });
    }
    {
        let (ui, shared, player) = (ui.clone(), shared.clone(), player.clone());
        window.on_play_next(move || {
            let step = lock(&shared.queue).next(false);
            ui.follow(step, &player);
        });
    }
    {
        let (ui, shared, player) = (ui.clone(), shared.clone(), player.clone());
        window.on_play_previous(move || {
            let step = lock(&shared.queue).previous(player.state().position);
            ui.follow(step, &player);
        });
    }
    {
        let weak = weak.clone();
        window.on_next(move || {
            if let Some(ui) = weak.upgrade() {
                ui.invoke_play_next();
            }
        });
    }
    {
        let weak = weak.clone();
        window.on_previous(move || {
            if let Some(ui) = weak.upgrade() {
                ui.invoke_play_previous();
            }
        });
    }
    {
        let ui = ui.clone();
        window.on_jump(move |index| ui.play_at(index.max(0) as usize));
    }
    {
        let (ui, shared) = (ui.clone(), shared.clone());
        window.on_toggle_shuffle(move || {
            {
                let mut queue = lock(&shared.queue);
                let on = !queue.shuffle;
                queue.set_shuffle(on);
            }
            ui.show_queue();
            ui.save_prefs();
        });
    }
    {
        let (ui, shared) = (ui.clone(), shared.clone());
        window.on_toggle_repeat(move || {
            {
                let mut queue = lock(&shared.queue);
                queue.repeat = !queue.repeat;
            }
            ui.show_queue();
            ui.save_prefs();
        });
    }
    {
        let ui = ui.clone();
        window.on_toggle_like(move || ui.toggle_like());
    }
    {
        let (shared, player) = (shared.clone(), player.clone());
        window.on_seek_lyric(move |index| {
            let time = lock(&shared.lyrics).lines.get(index.max(0) as usize).and_then(|l| l.time);
            if let Some(time) = time {
                player.seek(time);
            }
        });
    }
    {
        let player = player.clone();
        window.on_toggle(move || player.toggle());
    }
    {
        let player = player.clone();
        window.on_seek(move |fraction| {
            let state = player.state();
            if state.duration > 0.0 {
                player.seek(state.duration * fraction as f64);
            }
        });
    }
    {
        let (player, ui) = (player.clone(), ui.clone());
        window.on_set_volume(move |v| {
            player.set_volume(v as f64);
            ui.save_prefs();
        });
    }
    {
        let (ui, shared, weak, handle) = (ui.clone(), shared.clone(), weak.clone(), handle.clone());
        window.on_open_card(move |id| {
            let id = id.to_string();
            let home = shared.home.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match id.split_once(':') {
                Some(("mix", mix_id)) => {
                    if let Some(mix) = home.mixes.iter().find(|m| m.id == mix_id) {
                        ui.play_list(mix.tracks.clone(), 0);
                    }
                }
                Some(("recent", i)) => {
                    if let Some(track) = i.parse::<usize>().ok().and_then(|i| home.recent.get(i)) {
                        ui.play_list(vec![track.clone()], 0);
                    }
                }
                Some(("pl", playlist)) => open_list(&weak, &shared, &handle, lists::Request::Playlist(playlist.into())),
                Some(("art", artist)) => {
                    if let Some((source, id)) = artist.split_once('/') {
                        open_list(&weak, &shared, &handle, lists::Request::Artist { source: source.into(), id: id.into() });
                    }
                }
                Some(("rad", radio)) => open_list(&weak, &shared, &handle, lists::Request::Radio(radio.into())),
                Some(("ami", friend)) => {
                    if let Ok(friend) = friend.parse() {
                        open_list(&weak, &shared, &handle, lists::Request::Friend(friend));
                    }
                }
                Some(("q", query)) => open_list(&weak, &shared, &handle, lists::Request::Search(query.into())),
                Some(("rel", release)) => {
                    if let Some((source, album)) = release.split_once('/') {
                        open_list(&weak, &shared, &handle, lists::Request::Album { source: source.into(), id: album.into() });
                    }
                }
                _ => {}
            }
        });
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_navigate(move |page| match page.as_str() {
            "library" => open_list(&weak, &shared, &handle, lists::Request::Library),
            "radio" => open_list(&weak, &shared, &handle, lists::Request::Radios),
            "stats" => open_list(&weak, &shared, &handle, lists::Request::Stats(0)),
            "friends" => open_list(&weak, &shared, &handle, lists::Request::Friends),
            "offline" => open_list(&weak, &shared, &handle, lists::Request::Offline),
            "cd" => open_list(&weak, &shared, &handle, lists::Request::Cd),
            "party" => {
                shared.ticket.fetch_add(1, Ordering::SeqCst);
                if let Some(ui) = weak.upgrade() {
                    ui.set_section("party".into());
                    ui.set_page("party".into());
                    ui.set_party_status("".into());
                    show_party(&ui, &shared);
                }
                party_list(&weak, &shared, &handle);
            }
            section @ "lock" => {
                shared.ticket.fetch_add(1, Ordering::SeqCst);
                if let Some(ui) = weak.upgrade() {
                    ui.set_section(section.into());
                    ui.set_section_title("Modération".into());
                    ui.set_page("soon".into());
                }
            }
            page => {
                // Une réponse encore en route ne doit plus changer la page.
                shared.ticket.fetch_add(1, Ordering::SeqCst);
                shared.view.lock().unwrap_or_else(|e| e.into_inner()).clear();
                if let Some(ui) = weak.upgrade() {
                    clear_list(&ui, "");
                    ui.set_page(page.into());
                }
            }
        });
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_pick_tab(move |period| open_list(&weak, &shared, &handle, lists::Request::Stats(period.max(0) as usize)));
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_search(move |query| {
            let query = query.trim().to_string();
            if !query.is_empty() {
                open_list(&weak, &shared, &handle, lists::Request::Search(query));
            }
        });
    }
    {
        let ui = ui.clone();
        window.on_open_row(move |index| ui.play_view(index.max(0) as usize));
    }
    {
        let ui = ui.clone();
        window.on_play_all(move || ui.play_view(0));
    }
    {
        let (ui, shared) = (ui.clone(), shared.clone());
        window.on_play_hero(move || {
            let first = home::mixes(&lock(&shared.home)).first().map(|m| m.tracks.clone());
            if let Some(tracks) = first {
                ui.play_list(tracks, 0);
            }
        });
    }
    {
        let (ui, shared) = (ui.clone(), shared.clone());
        window.on_open_recent(move |index| {
            let tracks = home::recents(&lock(&shared.home));
            ui.play_list(tracks, index.max(0) as usize);
        });
    }
    window.on_open_site(|| {
        let _ = open::that_detached("https://www.trysona.fr/");
    });
    // Le menu « … » de la barre latérale partage la même feuille que celui d'un titre.
    let app_menu = Rc::new(std::cell::Cell::new(false));
    {
        let (weak, app_menu) = (weak.clone(), app_menu.clone());
        window.on_more_menu(move || {
            if let Some(ui) = weak.upgrade() {
                app_menu.set(true);
                ui.set_menu_title("Sona".into());
                ui.set_menu_items(ModelRc::new(VecModel::from(vec![SharedString::from("Mini-lecteur"), "Titres hors ligne".into(), "Réglages".into(), "Ouvrir le site".into(), "Se déconnecter".into()])));
                ui.set_menu_visible(true);
            }
        });
    }

    // Menu « ⋯ » d'un titre : ce qui a été proposé, pour exécuter la ligne choisie.
    let offered: Rc<RefCell<Option<(Track, usize, Vec<menu::Action>)>>> = Rc::default();
    {
        let (shared, weak, offered) = (shared.clone(), weak.clone(), offered.clone());
        window.on_row_menu(move |queued, index| {
            let index = index.max(0) as usize;
            let track = if queued { lock(&shared.queue).tracks().get(index).cloned() } else { lock(&shared.view).get(index).cloned() };
            let (Some(track), Some(ui)) = (track, weak.upgrade()) else { return };
            let liked = shared.is_liked(&track);
            let saved = if lock(&shared.downloading).contains(&track.key()) {
                menu::Action::Downloading
            } else if offline::file(&shared.dir, &track).is_some() {
                menu::Action::Forget
            } else {
                menu::Action::Download
            };
            let mut entries = menu::entries(&track, liked, queued, saved, &lock(&shared.home).playlists);
            if track.source == cd::SOURCE {
                menu::for_disc(&mut entries, shared.known(&track).is_some());
            } else if lock(&shared.party).as_ref().is_some_and(|l| !l.snap.is_host) {
                entries.insert(0, ("Proposer à la session".into(), menu::Action::Propose));
            }
            let labels: Vec<SharedString> = entries.iter().map(|e| e.0.as_str().into()).collect();
            ui.set_menu_title(format!("{} — {}", track.title, track.artist).into());
            ui.set_menu_items(ModelRc::new(VecModel::from(labels)));
            ui.set_menu_visible(true);
            *offered.borrow_mut() = Some((track, index, entries.into_iter().map(|e| e.1).collect()));
        });
    }
    {
        let (ui, shared, weak, handle, offered) = (ui.clone(), shared.clone(), weak.clone(), handle.clone(), offered.clone());
        window.on_menu_pick(move |choice| {
            if let Some(window) = weak.upgrade() {
                window.set_menu_visible(false);
                if app_menu.replace(false) {
                    match choice {
                        0 => window.invoke_toggle_mini(),
                        1 => {
                            window.set_tab("".into());
                            window.invoke_navigate("offline".into());
                        }
                        2 => {
                            window.set_tab("".into());
                            window.invoke_navigate("settings".into());
                        }
                        3 => window.invoke_open_site(),
                        4 => window.invoke_logout(),
                        _ => {}
                    }
                    return;
                }
            }
            let Some((track, index, actions)) = offered.borrow_mut().take() else { return };
            let Some(action) = usize::try_from(choice).ok().and_then(|c| actions.get(c).cloned()) else { return };
            match action {
                menu::Action::PlayNext => {
                    lock(&shared.queue).insert_next(track);
                    ui.show_queue();
                }
                menu::Action::Append => {
                    lock(&shared.queue).append(track);
                    ui.show_queue();
                }
                menu::Action::Like => ui.like(&track),
                menu::Action::Remove => {
                    lock(&shared.queue).remove(index);
                    ui.show_queue();
                }
                menu::Action::Artist => {
                    if let Some(id) = track.artist_source_id.clone() {
                        open_list(&weak, &shared, &handle, lists::Request::Artist { source: track.source.clone(), id });
                    }
                }
                menu::Action::Album => {
                    if let Some(id) = track.album_source_id.clone() {
                        open_list(&weak, &shared, &handle, lists::Request::Album { source: track.source.clone(), id });
                    }
                }
                menu::Action::Downloading => {}
                menu::Action::Forget => {
                    if let Err(e) = offline::forget(&shared.dir, &track) {
                        notify(&weak, format!("Impossible de retirer ce titre : {e}"));
                    }
                    if matches!(*lock(&shared.listed), Some(lists::Request::Offline)) {
                        open_list(&weak, &shared, &handle, lists::Request::Offline);
                    }
                }
                menu::Action::Download => {
                    if !lock(&shared.downloading).insert(track.key()) {
                        return;
                    }
                    let (shared, weak) = (shared.clone(), weak.clone());
                    handle.spawn(async move {
                        let result = match shared.token().await {
                            Some(token) => offline::download(&shared.dir, &track, &token).await,
                            None => Err("pas connecté".into()),
                        };
                        lock(&shared.downloading).remove(&track.key());
                        let _ = weak.upgrade_in_event_loop(move |ui| {
                            let offline_page = matches!(*lock(&shared.listed), Some(lists::Request::Offline)) && ui.get_page() == "list";
                            if offline_page {
                                show_offline(&ui, &shared);
                            }
                            if let Err(e) = result {
                                ui.set_menu_title(format!("« {} » n'a pas pu être gardé : {e}", track.title).into());
                                ui.set_menu_items(ModelRc::new(VecModel::from(vec![SharedString::from("Fermer")])));
                                ui.set_menu_visible(true);
                            }
                        });
                    });
                }
                menu::Action::Propose => {
                    let code = lock(&shared.party).as_ref().map(|l| api::encode(&l.snap.code));
                    if let Some(code) = code {
                        act(&weak, &shared, &handle, format!("/party/{code}/queue"), serde_json::json!({ "track": track }), "Proposé à la session.");
                    }
                }
                menu::Action::NewPlaylist => {
                    let body = serde_json::json!({ "name": track.title, "tracks": [track] });
                    let (shared, weak, runtime) = (shared.clone(), weak.clone(), handle.clone());
                    handle.spawn(async move {
                        let Some(token) = shared.token().await else { return notify(&weak, "Pas connecté au serveur.") };
                        match api::create("/me/playlists", &token, body).await {
                            Ok(made) => {
                                let Ok(playlist) = serde_json::from_value::<api::Playlist>(made) else { return };
                                let id = playlist.id.clone();
                                lock(&shared.home).playlists.insert(0, playlist);
                                refresh_pins(&weak, &shared, &runtime);
                                // On l'ouvre : le nom (celui du titre) s'y change tout de suite.
                                let _ = weak.upgrade_in_event_loop(move |ui| ui.invoke_open_card(format!("pl:{id}").into()));
                            }
                            Err(e) => notify(&weak, format!("Playlist non créée : {e}")),
                        }
                    });
                }
                menu::Action::AddTo(playlist) => {
                    let path = format!("/me/playlists/{}/tracks", api::encode(&playlist));
                    act(&weak, &shared, &handle, path, menu::add_body(&track), "Ajouté à la playlist.");
                }
            }
            shared.changed.notify_one();
        });
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_rename_playlist(move |name| {
            let name = name.trim().to_string();
            if !name.is_empty() {
                edit_playlist(&weak, &shared, &handle, Some(name));
            }
        });
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_delete_playlist(move || edit_playlist(&weak, &shared, &handle, None));
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_party_create(move || party_enter(&weak, &shared, &handle, "/party".into()));
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_party_join(move |code| {
            let code: String = code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase();
            if !code.is_empty() {
                party_enter(&weak, &shared, &handle, format!("/party/{code}/join"));
            }
        });
    }
    {
        let (shared, weak, handle) = (shared.clone(), weak.clone(), handle.clone());
        window.on_party_leave(move || {
            if let Some(ui) = weak.upgrade() {
                party_leave(&ui, &shared, &handle);
            }
        });
    }
    {
        let (shared, weak) = (shared.clone(), weak.clone());
        window.on_party_copy(move || {
            if let Some(code) = lock(&shared.party).as_ref().map(|l| l.snap.code.clone()) {
                let copied = arboard::Clipboard::new().and_then(|mut c| c.set_text(code));
                notify(&weak, copied.map_or_else(|e| format!("Presse-papiers indisponible : {e}"), |()| "Code copié.".to_string()));
            }
        });
    }
    {
        let (weak, dir) = (weak.clone(), dir.clone());
        window.on_login(move || {
            let message = match auth::start_login(&dir) {
                Ok(()) => "Continue dans ton navigateur : Sona reprendra ici.".to_string(),
                Err(e) => e,
            };
            let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(message.into()));
        });
    }

    {
        let (ui, player) = (ui.clone(), player.clone());
        window.on_remote_command(move |text| {
            if let Some(command) = serde_json::from_str(&text).ok().and_then(|v| commands::parse(&v)) {
                ui.obey(command, &player);
            }
        });
    }
    // Pendant un essai (fichier ou titres factices), rien ne sort du PC : ni Discord, ni Stream Deck, ni Connect.
    let discord = {
        let _guard = runtime.enter();
        Rc::new(discord::Discord::new())
    };
    if !trial {
        discord.configure(shared.settings.bool("discordEnabled"), &shared.settings.str("discordClientId"));
        connect::start(weak.clone(), shared.clone(), shared.changed.clone(), &handle);
    }
    let deck = Rc::new(RefCell::new(if trial || !shared.settings.bool("remoteEnabled") { None } else { start_remote(&weak, &shared) }));
    // Réglages affichés, et ce qu'ils changent.
    window.set_close_to_tray(shared.settings.bool("closeToTray"));
    window.set_launch_at_login(shared.settings.bool("launchAtLogin"));
    window.set_discord_on(shared.settings.bool("discordEnabled"));
    window.set_deck_on(shared.settings.bool("remoteEnabled"));
    let hotkeys = Rc::new(RefCell::new(if trial || !shared.settings.bool("globalKeys") { None } else { start_hotkeys(&weak).map_err(|e| eprintln!("{e}")).ok() }));
    window.set_keys_on(shared.settings.bool("globalKeys"));
    window.set_device_name(live::device_name(&shared).into());
    window.set_version(format!("Sona pour Windows {}", update::VERSION).into());
    // Recherche de mise à jour : au démarrage (copie installée seulement) et sur demande dans les réglages.
    let available: Arc<Mutex<Option<update::Latest>>> = Arc::default();
    let installed = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("uninstall.exe").is_file())).unwrap_or(false);
    if installed && !trial {
        check_update(&weak, &available, &handle);
    }
    {
        let (weak, handle, available) = (weak.clone(), handle.clone(), available.clone());
        window.on_update(move || {
            let Some(latest) = lock(&available).clone() else { return check_update(&weak, &available, &handle) };
            if let Some(ui) = weak.upgrade() {
                ui.set_update_label("Téléchargement…".into());
            }
            let (weak, available) = (weak.clone(), available.clone());
            handle.spawn(async move {
                match update::install(&latest).await {
                    Ok(()) => {
                        let _ = slint::invoke_from_event_loop(|| drop(slint::quit_event_loop()));
                    }
                    Err(e) => {
                        lock(&available).take();
                        let _ = weak.upgrade_in_event_loop(move |ui| ui.set_update_label(e.into()));
                    }
                }
            });
        });
    }
    {
        let (weak, shared, discord, deck) = (weak.clone(), shared.clone(), discord.clone(), deck.clone());
        window.on_setting(move |key, on| {
            let Some(ui) = weak.upgrade() else { return };
            match key.as_str() {
                "launchAtLogin" => {
                    if let Err(e) = system::launch_at_login(APP_ID, on) {
                        eprintln!("lancement avec Windows : {e}");
                        ui.set_launch_at_login(!on);
                        return;
                    }
                }
                "globalKeys" if !trial => {
                    // On rend d'abord les anciens, sinon Windows les croit pris.
                    hotkeys.borrow_mut().take();
                    if on {
                        match start_hotkeys(&weak) {
                            Ok(keys) => *hotkeys.borrow_mut() = Some(keys),
                            Err(e) => {
                                eprintln!("{e}");
                                ui.set_keys_on(false);
                                return;
                            }
                        }
                    }
                }
                "discordEnabled" if !trial => discord.configure(on, &shared.settings.str("discordClientId")),
                "remoteEnabled" if !trial => {
                    let server = if on { start_remote(&weak, &shared) } else { None };
                    *deck.borrow_mut() = server;
                }
                _ => {}
            }
            shared.settings.set(key.as_str(), on);
        });
    }
    {
        let (weak, shared) = (weak.clone(), shared.clone());
        window.on_rename_device(move |name| {
            shared.settings.set("deviceName", name.trim().chars().take(60).collect::<String>());
            if let Some(ui) = weak.upgrade() {
                ui.set_device_name(live::device_name(&shared).into());
            }
            shared.changed.notify_one();
        });
    }
    {
        let (weak, shared, player, handle) = (weak.clone(), shared.clone(), player.clone(), handle.clone());
        window.on_logout(move || {
            player.stop();
            // Tout ce qui est en route pour l'ancien compte est périmé.
            shared.account.fetch_add(1, Ordering::SeqCst);
            shared.song.fetch_add(1, Ordering::SeqCst);
            shared.ticket.fetch_add(1, Ordering::SeqCst);
            shared.party_run.fetch_add(1, Ordering::SeqCst);
            let party = lock(&shared.party).take();
            auth::forget(&shared.dir);
            let _ = std::fs::remove_file(cache_file(&shared.dir));
            let _ = std::fs::remove_file(name_file(&shared.dir));
            *lock(&shared.queue) = Default::default();
            lock(&shared.liked).clear();
            lock(&shared.view).clear();
            *lock(&shared.listed) = None;
            *lock(&shared.lyrics) = Default::default();
            *lock(&shared.listening) = None;
            *lock(&shared.home) = Default::default();
            let forgotten = shared.clone();
            handle.spawn(async move {
                let old = forgotten.session.lock().await.take();
                // Un renouvellement en cours a pu réécrire le jeton : on l'efface de nouveau.
                auth::forget(&forgotten.dir);
                if let (Some(old), Some(live)) = (old.filter(|s| !s.access_token.is_empty()), party) {
                    let path = format!("/party/{}/leave", api::encode(&live.snap.code));
                    if let Err(e) = api::send(reqwest::Method::POST, &path, &old.access_token, None).await {
                        eprintln!("{path} : {e}");
                    }
                }
            });
            if let Some(ui) = weak.upgrade() {
                ui.set_logged_in(false);
                ui.set_page("home".into());
                ui.set_panel("".into());
                ui.set_now_title("".into());
                ui.set_now_artist("".into());
                ui.set_now_cover(Default::default());
                ui.set_now_art(Default::default());
                ui.set_big(false);
                clear_list(&ui, "");
                ui.set_party_status("".into());
                ui.set_party_sessions(ModelRc::new(VecModel::from(Vec::<Session>::new())));
                show_party(&ui, &shared);
                Ui { window: ui.as_weak(), shared: shared.clone(), handle: handle.clone() }.show_queue();
                ui.set_status("Tu es déconnecté.".into());
            }
        });
    }

    {
        let (ui, player) = (ui.clone(), player.clone());
        window.on_cd_changed(move || ui.cd_changed(&player));
    }
    {
        let (ui, player) = (ui.clone(), player.clone());
        window.on_cd_eject(move || ui.eject(&player));
    }
    {
        let (weak, shared, handle) = (weak.clone(), shared.clone(), handle.clone());
        window.on_cd_retry_titles(move || cdview::search(&weak, &shared, &handle));
    }
    // Un essai regarde le lecteur si on le demande (`SONA_CD`) : rien du compte n'y est lu.
    if !trial || (cfg!(debug_assertions) && std::env::var_os("SONA_CD").is_some()) {
        cdview::start(weak.clone(), shared.clone(), &handle);
    }

    // Position et état de lecture, paroles, historique : quatre fois par seconde suffisent.
    let timer = slint::Timer::default();
    let tray = Rc::new(RefCell::new(tray::Tray::new()));
    {
        let (weak, player, shared, handle, tray) = (weak.clone(), player.clone(), shared.clone(), handle.clone(), tray.clone());
        let (discord, deck) = (discord.clone(), deck.clone());
        let mut was_playing = false;
        let (mut shown, mut ticks) = (String::new(), 0u32);
        let mut last_position = 0.0;
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
            let Some(ui) = weak.upgrade() else { return };
            let state = player.state();
            ui.set_playing(state.playing);
            ui.set_progress(if state.duration > 0.0 { (state.position / state.duration) as f32 } else { 0.0 });
            let known = state.duration > 0.0;
            ui.set_elapsed_text(if known { mmss(state.position).into() } else { SharedString::new() });
            ui.set_duration_text(if known { mmss(state.duration).into() } else { SharedString::new() });
            // L'accueil se remet à jour quand on le regarde (et se rattrape après une coupure).
            if !trial && ui.get_logged_in() && ui.get_page() == "home" && ui.window().is_visible() {
                let mut next = lock(&shared.next_refresh);
                if std::time::Instant::now() >= *next {
                    *next = std::time::Instant::now() + RETRY;
                    let (weak, shared, runtime) = (weak.clone(), shared.clone(), handle.clone());
                    handle.spawn(async move { refresh_home(&weak, &shared, &runtime).await });
                }
            }
            // La salutation suit l'heure.
            if ticks % 240 == 0 {
                greet(&ui, &cached_name(&shared.dir));
            }
            *lock(&shared.playback) = live::Playback { position: state.position, duration: state.duration, playing: state.playing, volume: ui.get_volume() };
            if state.duration > 0.0 {
                if let Some(position) = lock(&shared.armed_seek).take() {
                    player.seek(position);
                }
            }
            // Autres appareils, Stream Deck, Discord.
            let snapshot = live::snapshot(&shared);
            let signature = serde_json::json!([snapshot["track"]["source_id"], state.playing, ui.get_volume(), snapshot["shuffle"], snapshot["repeat"], snapshot["liked"]]).to_string();
            let jumped = (state.position - last_position).abs() > 2.0;
            last_position = state.position;
            ticks = ticks.wrapping_add(1);
            let news = signature != shown || jumped;
            if news {
                shown = signature;
                shared.changed.notify_one();
            }
            if ui.get_page() == "settings" {
                let s = discord.status();
                let text = if s["connected"] == true { "« Écoute Sona » sur ton profil : connecté." } else { s["error"].as_str().unwrap_or("« Écoute Sona » sur ton profil Discord.") };
                if ui.get_discord_status() != text {
                    ui.set_discord_status(text.into());
                }
            }
            if let Some(deck) = deck.borrow().as_ref() {
                if news || (state.playing && ticks % 4 == 0) {
                    deck.broadcast(&snapshot);
                }
            }
            if !trial {
                discord.update(&snapshot);
            }
            let line = lock(&shared.lyrics).current(state.position);
            if ui.get_lyric_current() != line {
                ui.set_lyric_current(line);
            }
            let changed = state.playing != was_playing;
            was_playing = state.playing;
            let (counted, now) = match lock(&shared.listening).as_mut() {
                Some(l) => {
                    let counted = l.tick(state.position, state.duration, state.playing);
                    (counted, changed.then(|| l.now_playing()))
                }
                None => (None, None),
            };
            if let Some(body) = counted {
                send(&shared, &handle, reqwest::Method::POST, "/plays".into(), Some(body));
            }
            // En pause, on n'est plus « en train d'écouter » ; à la reprise, on l'est de nouveau.
            if let Some(body) = now {
                if state.playing {
                    send(&shared, &handle, reqwest::Method::POST, "/plays/now".into(), Some(body));
                } else {
                    send(&shared, &handle, reqwest::Method::DELETE, "/plays/now".into(), None);
                }
            }
            if let Some(tray) = tray.borrow_mut().as_mut() {
                let title = ui.get_now_title();
                tray.set_tooltip(&if title.is_empty() { "Sona".to_string() } else { format!("Sona — {title} · {}", ui.get_now_artist()) });
            }
        });
    }
    let party_timer = slint::Timer::default();
    {
        let (ui, player) = (ui.clone(), player.clone());
        party_timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || ui.party_tick(&player));
    }
    // Barre des tâches (boutons, progression) et verrouillage du PC : dès que la fenêtre existe pour Windows.
    let taskbar_timer = slint::Timer::default();
    {
        let (weak, shared) = (weak.clone(), shared.clone());
        let mut hooked = false;
        let mut buttons = String::new();
        let paused_by_lock = Arc::new(AtomicBool::new(false));
        taskbar_timer.start(slint::TimerMode::Repeated, Duration::from_millis(1000), move || {
            let Some(ui) = weak.upgrade() else { return };
            if !ui.window().is_visible() {
                // Windows recrée le bouton d'une fenêtre qui revient : boutons à reposer.
                win::thumb_buttons_lost();
                buttons.clear();
                return;
            }
            let Some(hwnd) = system::hwnd(ui.window()) else { return };
            if !hooked {
                hooked = true;
                let (window, shared, paused) = (weak.clone(), shared.clone(), paused_by_lock.clone());
                win::watch_window(hwnd, move |event| {
                    let action = match event {
                        win::Event::Thumb(i) => ["previous", "toggle", "next", "like"].get(i).copied(),
                        win::Event::Away => {
                            let now = *lock(&shared.playback);
                            (shared.settings.bool("pauseOnLock") && now.playing).then(|| {
                                paused.store(true, Ordering::SeqCst);
                                "pause"
                            })
                        }
                        // La musique ne repart que si c'est nous qui l'avions coupée.
                        win::Event::Back | win::Event::Resumed => {
                            (paused.swap(false, Ordering::SeqCst) && shared.settings.bool("resumeOnUnlock")).then_some("play")
                        }
                    };
                    if let Some(action) = action {
                        let text = format!("{{\"action\":\"{action}\"}}");
                        let _ = window.upgrade_in_event_loop(move |ui| ui.invoke_remote_command(text.into()));
                    }
                });
            }
            let now = *lock(&shared.playback);
            let has_track = lock(&shared.queue).current().is_some();
            system::taskbar_progress(hwnd, now.position, if has_track { now.duration } else { 0.0 }, now.playing);
            let liked = ui.get_liked();
            let key = format!("{has_track}{}{liked}", now.playing);
            if key != buttons {
                buttons = key;
                let button = |tooltip, glyph| win::ThumbButton { tooltip, glyph, enabled: has_track };
                let list = [
                    button("Précédent", "previous"),
                    if now.playing { button("Pause", "pause") } else { button("Lecture", "play") },
                    button("Suivant", "next"),
                    if liked { button("Retirer des titres aimés", "heart") } else { button("J'aime", "heartOutline") },
                ];
                win::thumb_buttons(hwnd, &list, false);
            }
        });
    }

    // Menu de la zone de notification.
    let tray_timer = slint::Timer::default();
    {
        let (weak, tray) = (weak.clone(), tray.clone());
        tray_timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = weak.upgrade() else { return };
            let actions = tray.borrow().as_ref().map(tray::Tray::actions).unwrap_or_default();
            for action in actions {
                match action {
                    tray::Action::Open => reveal(&ui),
                    tray::Action::Toggle => ui.invoke_toggle(),
                    tray::Action::Next => ui.invoke_play_next(),
                    tray::Action::Previous => ui.invoke_play_previous(),
                    tray::Action::Quit => drop(slint::quit_event_loop()),
                }
            }
        });
    }
    // Fermer la fenêtre la range près de l'horloge (si l'icône existe) : la musique continue.
    {
        let kept = tray.borrow().is_some();
        let (shared, weak) = (shared.clone(), weak.clone());
        window.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade() {
                remember_window(&ui, &shared.dir);
            }
            leaving(kept, &shared);
            slint::CloseRequestResponse::HideWindow
        });
    }
    // Les boutons et les bords de la fenêtre sans cadre.
    {
        let (weak, shared, kept) = (weak.clone(), shared.clone(), tray.borrow().is_some());
        window.on_window_close(move || {
            if let Some(ui) = weak.upgrade() {
                remember_window(&ui, &shared.dir);
                let _ = ui.window().hide();
                leaving(kept, &shared);
            }
        });
    }
    {
        let weak = weak.clone();
        window.on_window_minimize(move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().set_minimized(true);
            }
        });
    }
    {
        let weak = weak.clone();
        window.on_window_maximize(move || {
            if let Some(ui) = weak.upgrade() {
                let maximized = ui.window().is_maximized();
                ui.window().set_maximized(!maximized);
            }
        });
    }
    {
        // La taille d'avant le mini-lecteur, et si la fenêtre était agrandie.
        let before = Rc::new(std::cell::Cell::new((slint::PhysicalSize::new(0, 0), false)));
        let (weak, dir) = (weak.clone(), dir.clone());
        window.on_toggle_mini(move || {
            let Some(ui) = weak.upgrade() else { return };
            let mini = !ui.get_mini();
            let maximized = if mini {
                remember_window(&ui, &dir);
                let maximized = ui.window().is_maximized();
                ui.window().set_maximized(false);
                before.set((ui.window().size(), maximized));
                false
            } else {
                before.get().1
            };
            ui.set_mini(mini);
            // La taille ne se change qu'une fois les nouvelles limites de la fenêtre prises en compte.
            let (weak, size) = (ui.as_weak(), before.get().0);
            slint::Timer::single_shot(Duration::from_millis(50), move || {
                let Some(ui) = weak.upgrade() else { return };
                if mini {
                    ui.window().set_size(slint::LogicalSize::new(380.0, 88.0));
                } else {
                    ui.window().set_size(size);
                    ui.window().set_maximized(maximized);
                }
            });
        });
    }
    {
        let weak = weak.clone();
        window.on_window_grab(move |code| {
            if let Some(hwnd) = weak.upgrade().and_then(|ui| system::hwnd(ui.window())) {
                system::grab(hwnd, code);
            }
        });
    }
    window.set_mobile(cfg!(target_os = "android") || std::env::var("SONA_MOBILE").is_ok_and(|v| v == "1"));
    greet(&window, &cached_name(&dir));

    // Sonami : simulée et dessinée sur le fil de l'interface.
    let pet_timer = slint::Timer::default();
    {
        let (weak, player) = (weak.clone(), player.clone());
        let mut pet = pet::Pet::new(beats.clone(), handle.clone());
        let (beats, handle) = (beats.clone(), handle.clone());
        let mut fond = fond::Fond::new();
        window.set_fond_name(fond.name().into());
        let cycle = Rc::new(std::cell::Cell::new(false));
        {
            let cycle = cycle.clone();
            window.on_cycle_fond(move || cycle.set(true));
        }
        let web = Rc::new(immersive::Immersive::new(&dir, {
            let weak = weak.clone();
            move |m| {
                let Some(ui) = weak.upgrade() else { return };
                match m.cmd.as_str() {
                    "close" => ui.set_big(false),
                    "toggle" => ui.invoke_toggle(),
                    "prev" => ui.invoke_previous(),
                    "next" => ui.invoke_next(),
                    "shuffle" => ui.invoke_toggle_shuffle(),
                    "repeat" => ui.invoke_toggle_repeat(),
                    "like" => ui.invoke_toggle_like(),
                    "seek" => ui.invoke_seek(m.fraction),
                    "volume" => {
                        ui.set_volume(m.value);
                        ui.invoke_set_volume(m.value);
                    }
                    "playAt" => ui.invoke_jump(m.index as i32),
                    "drag" => ui.invoke_window_grab(2),
                    "win-min" => ui.invoke_window_minimize(),
                    "win-max" => ui.invoke_window_maximize(),
                    "win-close" => ui.invoke_window_close(),
                    _ => {}
                }
            }
        }));
        let shared = shared.clone();
        // Ce que la page a déjà reçu : le titre et les boutons, les paroles, la pochette, la taille de la fenêtre.
        let sent = RefCell::new((String::new(), String::new(), 0u64, slint::PhysicalSize::default()));
        let frame = std::cell::Cell::new(0u32);
        pet_timer.start(slint::TimerMode::Repeated, pet::frame_time(), move || {
            if let Some(ui) = weak.upgrade() {
                let state = player.state();
                pet.tick(&ui, state.playing, state.position);
                let big = ui.get_big() && !cfg!(target_os = "android") && std::env::var_os("SONA_SLINT_PLAYER").is_none();
                web.sweep();
                // « En lecture » : la vue du site (WebView2) ; la vue Slint seulement si WebView2 manque.
                if big && web.open(ui.window()) {
                    ui.set_web_player(true);
                    let mut sent = sent.borrow_mut();
                    let size = ui.window().size();
                    if sent.3 != size {
                        sent.3 = size;
                        web.resize(ui.window());
                    }
                    if state.playing {
                        beats.wake(&handle);
                    }
                    let pulse = if state.playing { beats.pulse(state.position) } else { 0.0 };
                    let lyrics_key = format!("{}|{}|{}", ui.get_lyrics_status(), ui.get_lyric_lines().row_count(), shared.words.load(Ordering::SeqCst));
                    let (queue_key, ..) = {
                        let queue = lock(&shared.queue);
                        (format!("{}|{}|{}|{}|{}|{}", queue.index(), queue.tracks().len(), queue.current().map(api::Track::key).unwrap_or_default(), queue.shuffle, queue.repeat, ui.get_liked()), 0)
                    };
                    let key = format!("{queue_key}|{}", state.playing);
                    if sent.0 != key || sent.1 != lyrics_key {
                        let with_lyrics = sent.1 != lyrics_key;
                        web.set(&immersive_state(&shared, &ui, &state, with_lyrics));
                        sent.0 = key;
                        sent.1 = lyrics_key;
                        sent.2 = 0;
                    }
                    let (generation, cover_key) = immersive::cover_id();
                    if sent.2 != generation && lock(&shared.queue).current().map(api::Track::key).is_some_and(|k| k == cover_key) {
                        sent.2 = generation;
                        web.cover(generation);
                    }
                    frame.set(frame.get().wrapping_add(1));
                    if frame.get() % 2 == 0 {
                        web.tick(state.position, state.playing, pulse);
                    }
                    return;
                }
                if web.is_open() {
                    web.close();
                    *sent.borrow_mut() = Default::default();
                }
                ui.set_web_player(false);
                // « En lecture » (vue Slint de secours) : le fond bat avec les kicks (l'analyse part dès que la vue s'ouvre).
                if ui.get_big() {
                    if state.playing {
                        beats.wake(&handle);
                    }
                    let pulse = if state.playing { beats.pulse(state.position) } else { 0.0 };
                    ui.set_pulse(pulse);
                    if cycle.replace(false) {
                        fond.kind = (fond.kind + 1) % fond::KINDS.len();
                        ui.set_fond_name(fond.name().into());
                    }
                    if let Some((frame, fade)) = fond.frame(pulse) {
                        ui.set_now_ambient(frame);
                        ui.set_now_fade(fade);
                    }
                }
            }
        });
    }

    // Accueil gardé sur le disque : affiché avant tout réseau.
    let cached = read_cached_home(&dir);
    if let (Some(home), true) = (&cached, signed_in) {
        *shared.home.lock().unwrap_or_else(|e| e.into_inner()) = home.clone();
        show_home(&weak, &shared, home, &handle);
    }
    // Essai sans compte : joue ce fichier ou cette adresse (variable d'environnement du processus seulement).
    if let Some(url) = std::env::var_os("SONA_TEST_URL").map(|u| u.to_string_lossy().into_owned()) {
        window.set_logged_in(true);
        window.set_now_title("Titre d'essai".into());
        window.set_now_artist("Artiste d'essai".into());
        window.invoke_start_playback(url.into(), "Titre d'essai".into(), "Artiste d'essai".into(), "".into(), "".into());
    }
    if std::env::var_os("SONA_TIMING").is_some() {
        use slint::{RenderingState, GraphicsAPI};
        let first = std::cell::Cell::new(true);
        let _ = window.window().set_rendering_notifier(move |state, _: &GraphicsAPI| {
            if matches!(state, RenderingState::AfterRendering) && first.replace(false) {
                mark("première image dessinée");
            }
        });
    }
    mark("avant la boucle");

    // Essai (version de développement) : `SONA_SHOT=<image.png>` remplit une file et des paroles factices, enregistre
    // ce que la fenêtre dessine elle-même (jamais l'écran), puis quitte. `SONA_PANEL=queue|lyrics` ouvre le volet.
    let shot_timer = slint::Timer::default();
    if cfg!(debug_assertions) {
        if let Some(file) = std::env::var_os("SONA_SHOT").map(PathBuf::from) {
            let tracks: Vec<Track> = ["Premier titre", "Deuxième titre", "Troisième titre", "Quatrième titre"]
                .iter()
                .enumerate()
                .map(|(i, title)| Track { source: "essai".into(), source_id: i.to_string(), title: (*title).into(), artist: "Artiste d'essai".into(), duration_seconds: Some(180 + i as i64 * 7), ..Default::default() })
                .collect();
            lock(&shared.queue).set(tracks, 1);
            lock(&shared.liked).insert("essai:1".into());
            ui.show_queue();
            let lines: Vec<lyrics::Line> = (0..14).map(|i| lyrics::Line { time: Some(i as f64), text: format!("Ligne de paroles numéro {}", i + 1), ..Default::default() }).collect();
            window.set_lyric_lines(ModelRc::new(VecModel::from(lines.iter().map(|l| SharedString::from(l.text.as_str())).collect::<Vec<_>>())));
            *lock(&shared.lyrics) = lyrics::Lyrics { synced: true, instrumental: false, lines, ..Default::default() };
            match std::env::var("SONA_PANEL").as_deref() {
                Ok("menu") => {
                    window.set_panel("queue".into());
                    window.invoke_row_menu(true, 2);
                }
                Ok("big") if std::env::var_os("SONA_CD").is_some() => {}
                Ok("big") => window.set_big(true),
                Ok(panel) => window.set_panel(panel.into()),
                Err(_) => {}
            }
            if let Ok(page) = std::env::var("SONA_PAGE") {
                window.set_page(page.into());
            }
            if let Some((w, h)) = std::env::var("SONA_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))) {
                window.window().set_size(slint::LogicalSize::new(w, h));
            }
            window.set_logged_in(true);
            window.set_now_title("Lumière froide".into());
            window.set_now_artist("Artiste A".into());
            if let Some(url) = home::recents(&lock(&shared.home)).first().and_then(|t| t.cover_url.clone()) {
                let (weak, dir) = (weak.clone(), dir.clone());
                handle.spawn(async move {
                    if let Some(pixels) = images::load_rounded(dir, url, 0.0).await {
                        let _ = weak.upgrade_in_event_loop(move |ui| {
                            fond::announce(fond::palette(&pixels));
                            let image = pixels_to_image(pixels);
                            ui.set_now_cover(image.clone());
                            ui.set_now_art(image.clone());
                            ui.set_pulse(0.6);
                            if ui.get_list_title().starts_with("Un album") {
                                ui.set_list_tint(slint::Color::from_rgb_u8(120, 40, 40));
                                ui.set_list_cover(image);
                            }
                        });
                    }
                });
            }
            if std::env::var_os("SONA_ALL").is_some_and(|v| !v.is_empty()) {
                window.set_all_mixes(true);
                window.set_all_recents(true);
            }
            if std::env::var("SONA_PAGE").is_ok_and(|p| p == "list") {
                window.set_list_editable(std::env::var_os("SONA_EDIT").is_some());
                window.set_section("stats".into());
                window.set_list_title("Statistiques".into());
                window.set_list_subtitle("Cette semaine · 128 écoutes · 402 minutes · 31 artistes".into());
                window.set_list_tabs(ModelRc::new(VecModel::from(lists::PERIODS.iter().map(|(_, name)| SharedString::from(*name)).collect::<Vec<_>>())));
                let cards = (1..=6).map(|i| card(format!("art:essai/{i}"), &format!("Artiste {i}"), "12 écoutes".into())).collect::<Vec<_>>();
                window.set_list_shelves(shelf_model(vec![("Tes artistes".into(), cards)]));
                window.set_rows(ModelRc::new(VecModel::from(lock(&shared.queue).tracks().iter().map(row).collect::<Vec<_>>())));
            }
            if std::env::var("SONA_PAGE").is_ok_and(|p| p == "album") {
                window.set_page("list".into());
                window.set_list_title("Un album au titre assez long".into());
                window.set_list_subtitle("Artiste d'essai · 4 titres".into());
                window.set_rows(ModelRc::new(VecModel::from(lock(&shared.queue).tracks().iter().map(row).collect::<Vec<_>>())));
            }
            if std::env::var("SONA_PAGE").is_ok_and(|p| p == "search") {
                let cards = |kind: &str| (1..=14).map(|i| card(format!("art:essai/{i}"), &format!("{kind} {i}"), "Essai".into())).collect::<Vec<_>>();
                window.set_list_shelves(shelf_model(vec![("Artistes".into(), cards("Artiste")), ("Albums".into(), cards("Album"))]));
            }
            if std::env::var("SONA_PAGE").is_ok_and(|p| p == "party") {
                let titles = lock(&shared.queue).tracks().to_vec();
                *lock(&shared.party) = Some(party::Live::new(party::Snapshot {
                    code: "K7QF2M".into(),
                    members: vec![party::Member { name: "démo".into(), is_host: true }, party::Member { name: "Invité".into(), is_host: false }],
                    track: titles.first().cloned(),
                    queue: titles.iter().take(2).map(|t| party::Proposal { id: 1, track: t.clone(), by: "Invité".into() }).collect(),
                    ..Default::default()
                }));
                window.set_section("party".into());
                show_party(&window, &shared);
            }
            if std::env::var_os("SONA_MINI").is_some() {
                window.invoke_toggle_mini();
            }
            // L'onglet est demandé une fois Sonami posée sur l'accueil, comme au doigt.
            let tab_timer = slint::Timer::default();
            if let Some(tab) = std::env::var("SONA_TAB").ok().filter(|t| !t.is_empty()) {
                let weak = weak.clone();
                tab_timer.start(slint::TimerMode::SingleShot, Duration::from_secs(2), move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_tab(tab.as_str().into());
                        ui.invoke_navigate(tab.as_str().into());
                    }
                });
            }
            std::mem::forget(tab_timer);
            // `SONA_CD=play` : « Tout lire » sur le disque inséré, son coupé ; la photo attend qu'il joue.
            let disc = std::env::var("SONA_CD").ok();
            if disc.as_deref() == Some("play") {
                let big_weak = weak.clone();
                let weak = weak.clone();
                slint::Timer::single_shot(Duration::from_secs(6), move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_volume(0.0);
                        ui.invoke_set_volume(0.0);
                        ui.invoke_play_all();
                    }
                });
                if std::env::var("SONA_PANEL").as_deref() == Ok("big") {
                    let again = big_weak.clone();
                    slint::Timer::single_shot(Duration::from_secs(20), move || {
                        if let Some(ui) = big_weak.upgrade() {
                            ui.set_big(true);
                        }
                    });
                    // `SONA_REOPEN` : ferme puis rouvre « En lecture » (essai de la réouverture).
                    if std::env::var_os("SONA_REOPEN").is_some() {
                        // `SONA_REOPEN=<s>` : rouvre après ce nombre de secondes (défaut 40 ; plus de 155 : la WebView est recréée).
                        let back = std::env::var("SONA_REOPEN").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(40);
                        for (secs, open) in [(35, false), (back, true)] {
                            let weak = again.clone();
                            let timer = slint::Timer::default();
                            timer.start(slint::TimerMode::SingleShot, Duration::from_secs(secs), move || {
                                if let Some(ui) = weak.upgrade() {
                                    ui.set_big(open);
                                }
                            });
                            std::mem::forget(timer);
                        }
                    }
                }
            }
            let weak = weak.clone();
            shot_timer.start(slint::TimerMode::SingleShot, Duration::from_secs(if disc.is_some() { 16 } else { 7 }), move || {
                if let Some(ui) = weak.upgrade() {
                    if disc.is_none() {
                        ui.set_progress(0.36);
                        ui.set_elapsed_text("1:12".into());
                        ui.set_duration_text("3:21".into());
                    }
                    match ui.window().take_snapshot() {
                        Ok(pixels) => {
                            if let Err(e) = image::save_buffer(&file, pixels.as_bytes(), pixels.width(), pixels.height(), image::ExtendedColorType::Rgba8) {
                                eprintln!("image : {e}");
                            }
                        }
                        Err(e) => eprintln!("image : {e}"),
                    }
                }
                // `SONA_HOLD` : l'essai laisse la fenêtre ouverte (pour la regarder à l'écran).
                if std::env::var_os("SONA_HOLD").is_none() {
                    let _ = slint::quit_event_loop();
                }
            });
        }
    }

    // Réseau : renouveler la session, puis rafraîchir l'accueil. Hors ligne, on réessaiera depuis l'accueil.
    if signed_in && !trial {
        *lock(&shared.next_refresh) = std::time::Instant::now() + RETRY;
        let (weak, shared, handle2) = (weak.clone(), shared.clone(), handle.clone());
        handle.spawn(async move { refresh_home(&weak, &shared, &handle2).await });
    }
    // Messages des autres lancements : retour de connexion, ou « se montrer ».
    {
        let (weak, shared, handle2) = (weak.clone(), shared.clone(), handle.clone());
        handle.spawn(async move {
            if let Some(link) = link {
                let _ = handle_message(&weak, &shared, &handle2, link).await;
            }
            while let Some(message) = messages_rx.recv().await {
                let _ = handle_message(&weak, &shared, &handle2, message).await;
            }
        });
    }

    // La boucle vit jusqu'à « Quitter Sona », fenêtre cachée comprise.
    // Lancé avec Windows : seulement l'icône près de l'horloge.
    if !(std::env::args().any(|a| a == "--hidden") && tray.borrow().is_some()) {
        window.show().expect("fenêtre");
    }
    slint::run_event_loop_until_quit().expect("boucle de l'interface");
    if window.window().is_visible() {
        remember_window(&window, &shared.dir);
    }
    if lock(&shared.listening).is_some() {
        // « En train d'écouter » s'efface avant de partir.
        let shared = shared.clone();
        runtime.block_on(async move {
            let clear = async {
                if let Some(token) = shared.token().await {
                    let _ = api::send(reqwest::Method::DELETE, "/plays/now", &token, None).await;
                }
            };
            let _ = tokio::time::timeout(Duration::from_secs(2), clear).await;
        });
    }
    runtime.shutdown_timeout(Duration::from_millis(500));
}

async fn handle_message(weak: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle, message: String) -> Result<(), ()> {
    if message.starts_with("sona://auth/callback") {
        match auth::finish_login(&shared.dir, &message).await {
            Ok(session) => {
                keep_session(&shared.dir, &session);
                *shared.session.lock().await = Some(session);
                refresh_home(weak, shared, handle).await;
            }
            Err(e) => {
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(e.into()));
            }
        }
    }
    let _ = weak.upgrade_in_event_loop(|ui| reveal(&ui));
    Ok(())
}

// ── Plugin Stream Deck ──────────────────────────────────────────────────

struct Deck {
    window: Weak<MainWindow>,
    shared: Arc<Shared>,
}

impl remote::Host for Deck {
    fn state(&self) -> serde_json::Value {
        live::snapshot(&self.shared)
    }

    fn command(&self, body: serde_json::Value) -> Result<serde_json::Value, String> {
        if commands::parse(&body).is_none() {
            return Err("Action inconnue.".into());
        }
        let text = body.to_string();
        self.window.upgrade_in_event_loop(move |ui| ui.invoke_remote_command(text.into())).map_err(|_| "Sona ne répond pas.".to_string())?;
        Ok(true.into())
    }
}

/// Le lien du plugin (ce PC seulement) ; le port obtenu est noté là où le plugin le lit.
fn start_remote(window: &Weak<MainWindow>, shared: &Arc<Shared>) -> Option<remote::Remote> {
    let port = shared.settings.get("remotePort").as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(7650);
    let host = Arc::new(Deck { window: window.clone(), shared: shared.clone() });
    match remote::Remote::start(port, shared.settings.str("remoteKey"), host) {
        Ok(server) => {
            shared.settings.set("remoteActivePort", server.port);
            Some(server)
        }
        Err(e) => {
            eprintln!("{e}");
            None
        }
    }
}

fn start_hotkeys(window: &Weak<MainWindow>) -> Result<system::HotKeys, String> {
    let window = window.clone();
    system::HotKeys::start(move |action| {
        let _ = window.upgrade_in_event_loop(move |ui| match action {
            "toggle" => ui.invoke_toggle(),
            "next" => ui.invoke_play_next(),
            _ => ui.invoke_play_previous(),
        });
    })
}

fn check_update(window: &Weak<MainWindow>, available: &Arc<Mutex<Option<update::Latest>>>, handle: &tokio::runtime::Handle) {
    let (window, available) = (window.clone(), available.clone());
    handle.spawn(async move {
        let found = update::check().await;
        let label = match &found {
            Ok(Some(latest)) => format!("Installer Sona {}", latest.version),
            Ok(None) => "Sona est à jour".into(),
            Err(e) => e.clone(),
        };
        *lock(&available) = found.ok().flatten();
        let _ = window.upgrade_in_event_loop(move |ui| ui.set_update_label(label.into()));
    });
}

/// La fenêtre s'en va : Sona reste près de l'horloge, ou quitte si on l'a demandé ainsi.
fn leaving(tray: bool, shared: &Shared) {
    if !tray || !shared.settings.bool("closeToTray") {
        let _ = slint::quit_event_loop();
    }
}

fn remember_window(ui: &MainWindow, dir: &std::path::Path) {
    let window = ui.window();
    if ui.get_mini() || window.is_minimized() {
        return;
    }
    let size = window.size().to_logical(window.scale_factor());
    let mut saved = prefs::load(dir);
    saved.remember(size.width, size.height, window.is_maximized());
    prefs::save(dir, saved);
}

fn reveal(ui: &MainWindow) {
    ui.window().set_minimized(false);
    let _ = ui.window().show();
}

/// L'accueil est tenu pour frais ce temps-là ; après un échec, nouvel essai bien plus tôt.
const FRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(60);

async fn refresh_home(weak: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle) {
    *lock(&shared.next_refresh) = std::time::Instant::now() + RETRY;
    let account = shared.account.load(Ordering::SeqCst);
    let left = || shared.account.load(Ordering::SeqCst) != account;
    let Some(token) = shared.token().await else {
        if shared.session.lock().await.is_none() {
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_logged_in(false));
        } else if shared.online.swap(false, Ordering::SeqCst) {
            notify(weak, "Hors ligne : Sona réessaiera tout seul.");
        }
        return;
    };
    let kept = lock(&shared.home).clone();
    let answer = api::home(&token, &kept).await;
    if left() {
        return;
    }
    match answer {
        Ok(home) => {
            *lock(&shared.next_refresh) = std::time::Instant::now() + FRESH;
            // Après une coupure, on réaffiche même un accueil inchangé : des pochettes ont pu manquer.
            let was_online = shared.online.swap(true, Ordering::SeqCst);
            if let Ok(liked) = api::liked_keys(&token).await {
                if left() {
                    return;
                }
                *lock(&shared.liked) = liked;
                let (shared, handle) = (shared.clone(), handle.clone());
                let _ = weak.upgrade_in_event_loop(move |ui| Ui { window: ui.as_weak(), shared, handle }.show_queue());
            }
            if let Some(name) = api::first_name(&token).await {
                let _ = std::fs::write(name_file(&shared.dir), &name);
                let _ = weak.upgrade_in_event_loop(move |ui| greet(&ui, &name));
            }
            if left() {
                return;
            }
            // Rien de neuf : l'écran ne bouge pas.
            let same = serde_json::to_vec(&home).ok() == serde_json::to_vec(&kept).ok();
            write_cached_home(&shared.dir, &home);
            *lock(&shared.home) = home.clone();
            if !same || !was_online {
                show_home(weak, shared, &home, handle);
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_logged_in(true));
        }
        Err(ApiError::Unauthorized) => {
            *shared.session.lock().await = None;
            auth::forget(&shared.dir);
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_logged_in(false));
        }
        Err(e) => {
            if shared.online.swap(false, Ordering::SeqCst) {
                notify(weak, e.to_string());
            }
        }
    }
}
