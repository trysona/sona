//! « En lecture » avec le rendu exact du site : une WebView2 posée sur la fenêtre, qui affiche les mêmes
//! dispositions et les mêmes fonds WebGL que Sona sur le web (`immersive/`, extrait de `web/app.js`).
//! Elle n'existe que lecteur ouvert (cachée à la fermeture, détruite après un moment) ; si WebView2 manque,
//! l'app garde la vue Slint.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::http::{header, Request, Response};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

/// La pochette du titre en cours (servie à la page : même origine, donc lisible pour en tirer les couleurs).
static COVER: Mutex<(u64, String, Vec<u8>)> = Mutex::new((0, String::new(), Vec::new()));

/// Garde la pochette du titre `key`.
pub fn set_cover(key: String, bytes: Vec<u8>) {
    let mut cover = COVER.lock().unwrap_or_else(|e| e.into_inner());
    *cover = (cover.0 + 1, key, bytes);
}

/// (numéro, titre) de la pochette gardée.
pub fn cover_id() -> (u64, String) {
    let cover = COVER.lock().unwrap_or_else(|e| e.into_inner());
    (cover.0, cover.1.clone())
}

/// Ce que la page dit à l'app.
#[derive(Deserialize, Debug, Default)]
#[serde(default)]
pub struct Message {
    pub cmd: String,
    pub index: usize,
    pub fraction: f32,
    pub value: f32,
}

macro_rules! asset {
    ($path:literal, $mime:literal, text $file:literal) => {
        ($path, $mime, include_str!($file).as_bytes())
    };
    ($path:literal, $mime:literal, bin $file:literal) => {
        ($path, $mime, include_bytes!($file).as_slice())
    };
}

const ASSETS: &[(&str, &str, &[u8])] = &[
    asset!("/index.html", "text/html; charset=utf-8", text "../immersive/index.html"),
    asset!("/host.js", "text/javascript; charset=utf-8", text "../immersive/host.js"),
    asset!("/vendor.js", "text/javascript; charset=utf-8", text "../immersive/vendor.js"),
    asset!("/np.js", "text/javascript; charset=utf-8", text "../immersive/np.js"),
    asset!("/immersive.css", "text/css; charset=utf-8", text "../immersive/immersive.css"),
    asset!("/app.css", "text/css; charset=utf-8", text "../../web/app.css"),
    asset!("/desktop.css", "text/css; charset=utf-8", text "../../web/desktop.css"),
    asset!("/fonts/FamiljenGrotesk-500.woff2", "font/woff2", bin "../../web/fonts/FamiljenGrotesk-500.woff2"),
    asset!("/fonts/FamiljenGrotesk-700.woff2", "font/woff2", bin "../../web/fonts/FamiljenGrotesk-700.woff2"),
    asset!("/fonts/IBMPlexMono-400-latin.woff2", "font/woff2", bin "../../web/fonts/IBMPlexMono-400-latin.woff2"),
    asset!("/fonts/IBMPlexMono-500-latin.woff2", "font/woff2", bin "../../web/fonts/IBMPlexMono-500-latin.woff2"),
    asset!("/fonts/SpaceMono-400-latin.woff2", "font/woff2", bin "../../web/fonts/SpaceMono-400-latin.woff2"),
    asset!("/fonts/SpaceMono-700-latin.woff2", "font/woff2", bin "../../web/fonts/SpaceMono-700-latin.woff2"),
];

fn serve(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = request.uri().path();
    let (mime, body): (&str, Cow<'static, [u8]>) = if path == "/cover" {
        ("image/jpeg", Cow::Owned(COVER.lock().unwrap_or_else(|e| e.into_inner()).2.clone()))
    } else {
        let path = if path == "/" { "/index.html" } else { path };
        match ASSETS.iter().find(|(p, ..)| *p == path) {
            Some((_, mime, body)) => (mime, Cow::Borrowed(*body)),
            None => return Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap_or_default(),
        }
    };
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .unwrap_or_default()
}

pub const ORIGIN: &str = "http://sona.localhost";

/// Après ce délai caché, la WebView est détruite (elle pèse une centaine de Mo).
const KEEP: Duration = Duration::from_secs(120);

pub struct Immersive {
    view: RefCell<Option<WebView>>,
    context: RefCell<WebContext>,
    ready: Rc<Cell<bool>>,
    pending: RefCell<Vec<String>>,
    hidden_since: Cell<Option<Instant>>,
    failed: Cell<bool>,
    on_message: Rc<dyn Fn(Message)>,
}

impl Immersive {
    pub fn new(data_dir: &Path, on_message: impl Fn(Message) + 'static) -> Self {
        Self {
            view: RefCell::new(None),
            context: RefCell::new(WebContext::new(Some(data_dir.join("webview")))),
            ready: Rc::new(Cell::new(false)),
            pending: RefCell::new(Vec::new()),
            hidden_since: Cell::new(None),
            failed: Cell::new(false),
            on_message: Rc::new(on_message),
        }
    }

    pub fn is_open(&self) -> bool {
        self.view.borrow().is_some() && self.hidden_since.get().is_none()
    }

    fn bounds(window: &slint::Window) -> Rect {
        let size = window.size();
        Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(size.width, size.height).into() }
    }

    /// Montre le lecteur (le crée au premier appel). `false` : impossible, garder la vue Slint.
    pub fn open(&self, window: &slint::Window) -> bool {
        // Essai (debug) : `SONA_NO_WEBVIEW` joue l'absence de WebView2.
        if cfg!(debug_assertions) && std::env::var_os("SONA_NO_WEBVIEW").is_some() {
            self.failed.set(true);
        }
        if self.failed.get() {
            return false;
        }
        if self.view.borrow().is_none() {
            self.ready.set(false);
            let (ready, on_message) = (self.ready.clone(), self.on_message.clone());
            let built = {
                let mut context = self.context.borrow_mut();
                WebViewBuilder::new_with_web_context(&mut context)
                    .with_bounds(Self::bounds(window))
                    .with_background_color((0, 0, 0, 255))
                    .with_custom_protocol("sona".into(), |_, request| serve(request))
                    .with_url(format!("{ORIGIN}/index.html"))
                    .with_ipc_handler(move |request| {
                        let Ok(message) = serde_json::from_str::<Message>(request.body()) else { return };
                        if message.cmd == "ready" {
                            ready.set(true);
                        }
                        on_message(message);
                    })
                    .build_as_child(&window.window_handle())
            };
            match built {
                Ok(view) => *self.view.borrow_mut() = Some(view),
                Err(e) => {
                    eprintln!("WebView2 indisponible : {e}");
                    self.failed.set(true);
                    return false;
                }
            }
        }
        if let Some(view) = &*self.view.borrow() {
            let _ = view.set_bounds(Self::bounds(window));
            let _ = view.set_visible(true);
            let _ = view.focus();
        }
        self.hidden_since.set(None);
        true
    }

    pub fn close(&self) {
        if let Some(view) = &*self.view.borrow() {
            let _ = view.set_visible(false);
            self.hidden_since.set(Some(Instant::now()));
        }
    }

    /// À appeler régulièrement : détruit la WebView restée cachée trop longtemps.
    pub fn sweep(&self) {
        if self.hidden_since.get().is_some_and(|t| t.elapsed() > KEEP) {
            *self.view.borrow_mut() = None;
            self.ready.set(false);
            self.pending.borrow_mut().clear();
            self.hidden_since.set(None);
        }
    }

    pub fn resize(&self, window: &slint::Window) {
        if let Some(view) = &*self.view.borrow() {
            let _ = view.set_bounds(Self::bounds(window));
        }
    }

    fn run(&self, script: String, keep: bool) {
        if !self.ready.get() {
            if keep {
                // La page se charge encore : on garde le dernier état de chaque sorte.
                let mut pending = self.pending.borrow_mut();
                pending.retain(|s| s.get(..8) != script.get(..8));
                pending.push(script);
            }
            return;
        }
        for queued in self.pending.borrow_mut().drain(..) {
            self.eval(&queued);
        }
        self.eval(&script);
    }

    fn eval(&self, script: &str) {
        if let Some(view) = &*self.view.borrow() {
            let _ = view.evaluate_script(script);
        }
    }

    /// Titre, file, paroles, boutons : l'état qui change rarement.
    pub fn set(&self, json: &str) {
        self.run(format!("host.set({json})"), true);
    }

    pub fn cover(&self, generation: u64) {
        self.run(format!("host.cover(\"{ORIGIN}/cover?n={generation}\")"), true);
    }

    /// Position, pause et kick : une dizaine de fois par seconde.
    pub fn tick(&self, position: f64, playing: bool, pulse: f32) {
        if self.is_open() {
            self.run(format!("host.tick({position:.2},{playing},{pulse:.2})"), false);
        }
    }
}
