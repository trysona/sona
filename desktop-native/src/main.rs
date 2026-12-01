//! Sona pour Windows, 100 % Rust : interface Slint, réseau reqwest, lecture par Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod auth;
mod images;
mod ipc;
mod player;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedPixelBuffer, SharedString, VecModel, Weak};

use api::{ApiError, Home, Track};

slint::include_modules!();

/// L'identité de l'appli pour Windows (panneau multimédia, instance unique). Les essais ont la leur.
const APP_ID: &str = if cfg!(debug_assertions) { "app.sona.native.dev" } else { "app.sona.desktop" };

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

/// Ce que l'interface sait faire jouer : la file en cours.
#[derive(Default)]
struct Queue {
    tracks: Vec<Track>,
    index: usize,
}

struct Shared {
    dir: PathBuf,
    session: tokio::sync::Mutex<Option<auth::Session>>,
    home: Mutex<Home>,
    queue: Mutex<Queue>,
}

impl Shared {
    /// Un jeton valable (renouvelé si besoin). `None` : pas connecté.
    async fn token(&self) -> Option<String> {
        let mut session = self.session.lock().await;
        if let Some(current) = session.as_ref().filter(|s| s.stale()) {
            match auth::refresh(&current.refresh_token).await {
                Ok(Some(new)) => {
                    auth::save_refresh_token(&self.dir, &new.refresh_token);
                    *session = Some(new);
                }
                Ok(None) => {
                    auth::forget(&self.dir);
                    *session = None;
                }
                Err(_) => {}
            }
        }
        session.as_ref().map(|s| s.access_token.clone())
    }
}

// ── Accueil ─────────────────────────────────────────────────────────────

/// Une carte avant d'entrer dans l'interface (les types Slint ne voyagent pas entre fils).
struct Plain {
    id: String,
    title: String,
    subtitle: String,
    cover: Option<String>,
}

fn card(id: String, title: &str, subtitle: String, cover: Option<String>) -> Plain {
    Plain { id, title: title.into(), subtitle, cover }
}

/// Les rangées de l'accueil.
fn shelves_of(home: &Home) -> Vec<(String, Vec<Plain>)> {
    let mut seen = std::collections::HashSet::new();
    let recent: Vec<_> = home
        .recent
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.source.is_empty() && seen.insert((t.source.clone(), t.source_id.clone())))
        .take(20)
        .map(|(i, t)| card(format!("recent:{i}"), &t.title, t.artist.clone(), t.cover_url.clone()))
        .collect();
    let mixes: Vec<_> = home
        .mixes
        .iter()
        .filter(|m| !m.tracks.is_empty())
        .map(|m| card(format!("mix:{}", m.id), &m.title, m.subtitle.clone().unwrap_or_default(), m.covers.first().cloned()))
        .collect();
    let playlists: Vec<_> = home
        .playlists
        .iter()
        .filter(|p| p.import_status.as_deref() != Some("importing"))
        .take(20)
        .map(|p| {
            let cover = p.cover_url.clone().or_else(|| p.covers.as_ref().and_then(|c| c.first().cloned()));
            let count = p.track_count.unwrap_or(0);
            card(format!("pl:{}", p.id), &p.name, format!("{count} titre{}", if count > 1 { "s" } else { "" }), cover)
        })
        .collect();
    let releases: Vec<_> = home
        .releases
        .iter()
        .map(|r| card(format!("rel:{}/{}", r.source, r.source_id), &r.title, format!("{} · {}", r.artist, r.kind.clone().unwrap_or_default()), r.cover_url.clone()))
        .collect();
    [("Pour toi", mixes), ("Écoutés récemment", recent), ("Tes playlists", playlists), ("Nouvelles sorties", releases)]
        .into_iter()
        .filter(|(_, cards)| !cards.is_empty())
        .map(|(title, cards)| (title.to_string(), cards))
        .collect()
}

fn pixels_to_image(p: images::Pixels) -> slint::Image {
    slint::Image::from_rgba8(SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height))
}

/// Montre l'accueil tout de suite (cartes sans pochette), puis charge les pochettes une à une.
fn show_home(ui: &Weak<MainWindow>, shared: &Arc<Shared>, home: &Home, handle: &tokio::runtime::Handle) {
    let shelves = shelves_of(home);
    let urls: Vec<Vec<Option<String>>> = shelves.iter().map(|(_, cards)| cards.iter().map(|c| c.cover.clone()).collect()).collect();
    let _ = ui.upgrade_in_event_loop(move |ui| {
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
        ui.set_shelves(ModelRc::new(VecModel::from(model)));
        ui.set_logged_in(true);
    });
    for (i, row) in urls.into_iter().enumerate() {
        for (j, url) in row.into_iter().enumerate() {
            let Some(url) = url else { continue };
            let (ui, dir) = (ui.clone(), shared.dir.clone());
            handle.spawn(async move {
                let Some(pixels) = images::load(dir, api::cover_size(&url, images::SIZE)).await else { return };
                let _ = ui.upgrade_in_event_loop(move |ui| {
                    let Some(shelf) = ui.get_shelves().row_data(i) else { return };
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

// ── Lecture ─────────────────────────────────────────────────────────────

fn mmss(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

struct Ui {
    window: Weak<MainWindow>,
    shared: Arc<Shared>,
    player: Rc<player::Player>,
    handle: tokio::runtime::Handle,
}

impl Ui {
    /// Joue `queue[index]`.
    fn play_at(&self, index: usize) {
        let track = {
            let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            let Some(track) = queue.tracks.get(index).cloned() else { return };
            queue.index = index;
            track
        };
        let (shared, window) = (self.shared.clone(), self.window.clone());
        // Le jeton peut devoir être renouvelé : on le prend hors du fil de l'interface, puis on revient lancer le titre.
        self.handle.spawn(async move {
            let Some(token) = shared.token().await else { return };
            let url = api::stream_url(&track, &token);
            let cover_url = track.cover_url.clone();
            let cover = match &cover_url {
                Some(u) => images::load(shared.dir.clone(), api::cover_size(u, images::SIZE)).await,
                None => None,
            };
            let _ = window.upgrade_in_event_loop(move |ui| {
                ui.set_now_title(track.title.clone().into());
                ui.set_now_artist(track.artist.clone().into());
                if let Some(pixels) = cover {
                    ui.set_now_cover(pixels_to_image(pixels));
                }
                ui.invoke_start_playback(SharedString::from(url), track.title.into(), track.artist.into(), track.album.unwrap_or_default().into(), cover_url.unwrap_or_default().into());
            });
        });
    }

    fn step(&self, delta: isize) {
        let (len, index) = {
            let q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            (q.tracks.len(), q.index)
        };
        let next = index as isize + delta;
        if next >= 0 && (next as usize) < len {
            self.play_at(next as usize);
        }
    }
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
    let shared = Arc::new(Shared {
        dir: dir.clone(),
        session: Default::default(),
        home: Default::default(),
        queue: Default::default(),
    });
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
                let _ = ended.upgrade_in_event_loop(|ui| ui.invoke_play_next());
            },
            move |message| {
                let _ = failed.upgrade_in_event_loop(move |ui| ui.set_status(format!("Lecture impossible : {message}").into()));
            },
            move |action| {
                let _ = buttons.upgrade_in_event_loop(move |ui| if action == "next" { ui.invoke_play_next() } else { ui.invoke_play_previous() });
            },
        )
        .expect("lecteur"),
    );
    mark("lecteur créé");
    let ui = Rc::new(Ui { window: weak.clone(), shared: shared.clone(), player: player.clone(), handle: handle.clone() });

    {
        let player = player.clone();
        window.on_start_playback(move |url, title, artist, album, cover| {
            let cover = cover.to_string();
            if let Err(e) = player.play(&url, &title, &artist, &album, Some(cover.as_str()).filter(|c| !c.is_empty())) {
                eprintln!("lecture : {e}");
            }
        });
    }
    {
        let ui = ui.clone();
        window.on_play_next(move || ui.step(1));
    }
    {
        let ui = ui.clone();
        window.on_play_previous(move || ui.step(-1));
    }
    {
        let ui = ui.clone();
        window.on_next(move || ui.step(1));
    }
    {
        let ui = ui.clone();
        window.on_previous(move || ui.step(-1));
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
        let player = player.clone();
        window.on_set_volume(move |v| player.set_volume(v as f64));
    }
    {
        let (ui, shared) = (ui.clone(), shared.clone());
        window.on_open_card(move |id| {
            let id = id.to_string();
            let home = shared.home.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let tracks: Option<(Vec<Track>, usize)> = match id.split_once(':') {
                Some(("mix", mix_id)) => home.mixes.iter().find(|m| m.id == mix_id).map(|m| (m.tracks.clone(), 0)),
                Some(("recent", i)) => i.parse::<usize>().ok().and_then(|i| home.recent.get(i)).map(|t| (vec![t.clone()], 0)),
                _ => None,
            };
            if let Some((tracks, index)) = tracks {
                shared.queue.lock().unwrap_or_else(|e| e.into_inner()).tracks = tracks;
                ui.play_at(index);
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

    // Position et état de lecture : quatre fois par seconde suffisent.
    let timer = slint::Timer::default();
    {
        let (weak, player) = (weak.clone(), player.clone());
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
            let Some(ui) = weak.upgrade() else { return };
            let state = player.state();
            ui.set_playing(state.playing);
            ui.set_progress(if state.duration > 0.0 { (state.position / state.duration) as f32 } else { 0.0 });
            ui.set_time_text(if state.duration > 0.0 { format!("{} / {}", mmss(state.position), mmss(state.duration)).into() } else { SharedString::new() });
        });
    }

    // Accueil gardé sur le disque : affiché avant tout réseau.
    let cached = read_cached_home(&dir);
    let has_refresh = auth::load_refresh_token(&dir);
    if let (Some(home), Some(_)) = (&cached, &has_refresh) {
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

    // Réseau : renouveler la session, puis rafraîchir l'accueil.
    {
        let (weak, shared, handle2) = (weak.clone(), shared.clone(), handle.clone());
        handle.spawn(async move {
            if let Some(refresh) = has_refresh {
                match auth::refresh(&refresh).await {
                    Ok(Some(session)) => {
                        auth::save_refresh_token(&shared.dir, &session.refresh_token);
                        *shared.session.lock().await = Some(session);
                        refresh_home(&weak, &shared, &handle2).await;
                    }
                    Ok(None) => {
                        auth::forget(&shared.dir);
                        let _ = weak.upgrade_in_event_loop(|ui| ui.set_logged_in(false));
                    }
                    Err(_) => {} // hors ligne : on garde l'accueil gardé
                }
            }
        });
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

    window.run().expect("boucle de l'interface");
    drop(runtime);
}

async fn handle_message(weak: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle, message: String) -> Result<(), ()> {
    if message.starts_with("sona://auth/callback") {
        match auth::finish_login(&shared.dir, &message).await {
            Ok(session) => {
                auth::save_refresh_token(&shared.dir, &session.refresh_token);
                *shared.session.lock().await = Some(session);
                refresh_home(weak, shared, handle).await;
            }
            Err(e) => {
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(e.into()));
            }
        }
    }
    let _ = weak.upgrade_in_event_loop(|ui| {
        let _ = ui.window().set_minimized(false);
        ui.window().show().ok();
    });
    Ok(())
}

async fn refresh_home(weak: &Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle) {
    let Some(token) = shared.token().await else { return };
    match api::home(&token).await {
        Ok(home) => {
            write_cached_home(&shared.dir, &home);
            *shared.home.lock().unwrap_or_else(|e| e.into_inner()) = home.clone();
            show_home(weak, shared, &home, handle);
        }
        Err(ApiError::Unauthorized) => {
            auth::forget(&shared.dir);
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_logged_in(false));
        }
        Err(e) => {
            let message = e.to_string();
            let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(message.into()));
        }
    }
}
