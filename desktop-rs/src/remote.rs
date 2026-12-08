//! Lien avec le plugin Stream Deck, sur ce PC seulement (127.0.0.1), même
//! protocole que `remote-server.js` : état, évènements en direct (SSE), commandes.
//! Tout demande la clé d'association, ou l'en-tête `X-Sona-Local` envoyé par une
//! app de la machine (une page web ne peut pas l'envoyer sans autorisation
//! préalable, que ce serveur ne donne jamais).

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server};

const MAX_BODY: u64 = 16 * 1024;

pub trait Host: Send + Sync + 'static {
    fn state(&self) -> Value;
    /// Bloque jusqu'à la réponse de la page.
    fn command(&self, body: Value) -> Result<Value, String>;
    fn clients_changed(&self) {}
}

struct Client {
    id: u64,
    name: String,
    since: u64,
    events: Sender<String>,
}

struct Shared {
    host: Arc<dyn Host>,
    key: String,
    clients: Mutex<Vec<Client>>,
    next_id: AtomicU64,
    stopped: AtomicBool,
}

pub struct Remote {
    server: Arc<Server>,
    shared: Arc<Shared>,
    pub port: u16,
}

impl Remote {
    /// Port réglé, puis les 20 suivants, puis un port libre : Windows (Hyper-V,
    /// WSL, Docker) réserve souvent des plages entières.
    pub fn start(port: u16, key: String, host: Arc<dyn Host>) -> Result<Remote, String> {
        let candidates = (0..20).filter_map(|i| port.checked_add(i)).filter(|p| *p != 0).chain([0]);
        let mut last = String::from("port indisponible");
        for candidate in candidates {
            match Server::http(("127.0.0.1", candidate)) {
                Ok(server) => {
                    let server = Arc::new(server);
                    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(candidate);
                    let shared = Arc::new(Shared {
                        host,
                        key,
                        clients: Mutex::new(Vec::new()),
                        next_id: AtomicU64::new(0),
                        stopped: AtomicBool::new(false),
                    });
                    let (accept, state) = (server.clone(), shared.clone());
                    std::thread::spawn(move || {
                        for request in accept.incoming_requests() {
                            let state = state.clone();
                            std::thread::spawn(move || handle(&state, request));
                        }
                    });
                    return Ok(Remote { server, shared, port });
                }
                Err(e) => last = e.to_string(),
            }
        }
        Err(format!("Impossible d'ouvrir le lien Stream Deck : {last}"))
    }

    /// Envoie l'état à toutes les apps connectées.
    pub fn broadcast(&self, state: &Value) {
        let clients = self.shared.clients.lock().unwrap_or_else(|e| e.into_inner());
        if clients.is_empty() {
            return;
        }
        let data = format!("event: state\ndata: {state}\n\n");
        for client in clients.iter() {
            let _ = client.events.send(data.clone());
        }
    }

    /// Apps connectées : `[{name, since}]`.
    pub fn clients(&self) -> Vec<Value> {
        let clients = self.shared.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients.iter().map(|c| json!({ "name": c.name, "since": c.since })).collect()
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        // Les émetteurs lâchés terminent les flux d'évènements.
        self.shared.clients.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.server.unblock();
    }
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

/// Comparaison en temps constant : la clé ne se devine pas au chronomètre.
fn same_key(given: &str, key: &str) -> bool {
    !key.is_empty() && given.len() == key.len() && given.bytes().zip(key.bytes()).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// `X-Sona-Local` et adresse 127.0.0.1 / localhost (pas de « DNS rebinding »).
fn is_local_app(local_header: Option<&str>, host: Option<&str>) -> bool {
    let host = host.unwrap_or_default();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    local_header.is_some_and(|v| !v.is_empty())
        && matches!(name.trim_matches(['[', ']']), "127.0.0.1" | "localhost" | "::1")
}

fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?.1.split('&').find_map(|p| p.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn reply(request: Request, status: u16, body: Value) {
    let mut response = Response::from_string(body.to_string()).with_status_code(status);
    for (name, value) in [
        ("Content-Type", "application/json; charset=utf-8"),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
    ] {
        if let Ok(h) = Header::from_bytes(name, value) {
            response.add_header(h);
        }
    }
    let _ = request.respond(response);
}

fn handle(shared: &Shared, mut request: Request) {
    let url = request.url().to_string();
    let route = url.split('?').next().unwrap_or_default();
    if !route.starts_with("/api/") {
        let _ = request.respond(Response::empty(404));
        return;
    }
    let given = header(&request, "x-sona-key").map(str::to_string).or_else(|| query(&url, "k").map(percent_decode));
    if !same_key(given.as_deref().unwrap_or_default(), &shared.key)
        && !is_local_app(header(&request, "x-sona-local"), header(&request, "host"))
    {
        return reply(request, 401, json!({ "error": "Réservé au plugin Stream Deck de ce PC." }));
    }
    match (request.method(), route) {
        (Method::Get, "/api/state") => {
            let state = shared.host.state();
            reply(request, 200, state);
        }
        (Method::Get, "/api/events") => events(shared, request, &url),
        (Method::Post, "/api/command") => {
            let mut text = String::new();
            let read = request.as_reader().take(MAX_BODY + 1).read_to_string(&mut text);
            if read.is_err() || text.len() as u64 > MAX_BODY {
                return reply(request, 400, json!({ "error": "Requête illisible." }));
            }
            let Ok(body) = serde_json::from_str::<Value>(&text) else {
                return reply(request, 400, json!({ "error": "Requête illisible." }));
            };
            if !body["action"].is_string() {
                return reply(request, 400, json!({ "error": "Action manquante." }));
            }
            match shared.host.command(body) {
                Ok(result) => reply(request, 200, json!({ "ok": true, "result": result })),
                Err(error) => reply(request, 503, json!({ "error": error })),
            }
        }
        _ => reply(request, 404, json!({ "error": "Inconnu." })),
    }
}

fn events(shared: &Shared, request: Request, url: &str) {
    let name: String = percent_decode(query(url, "name").unwrap_or_default())
        .chars()
        .filter(|c| c.is_alphanumeric() || " ._'-".contains(*c))
        .take(30)
        .collect();
    let name = if name.is_empty() { "Appareil".into() } else { name };
    let mut out = request.into_writer();
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache, no-transform\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\nretry: 2000\n\n";
    let (tx, rx) = channel::<String>();
    let id = shared.next_id.fetch_add(1, Ordering::SeqCst);
    let first = shared.host.state();
    if !first.is_null() {
        let _ = tx.send(format!("event: state\ndata: {first}\n\n"));
    }
    if out.write_all(head.as_bytes()).and_then(|_| out.flush()).is_err() {
        return;
    }
    let since = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    shared.clients.lock().unwrap_or_else(|e| e.into_inner()).push(Client { id, name, since, events: tx });
    shared.host.clients_changed();
    loop {
        // Le ping sert aussi à voir que le plugin est parti : l'écriture échoue.
        let data = match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(data) => data,
            Err(RecvTimeoutError::Timeout) => ": ping\n\n".into(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if shared.stopped.load(Ordering::SeqCst) || out.write_all(data.as_bytes()).and_then(|_| out.flush()).is_err() {
            break;
        }
    }
    shared.clients.lock().unwrap_or_else(|e| e.into_inner()).retain(|c| c.id != id);
    shared.host.clients_changed();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpStream;

    struct Fake;
    impl Host for Fake {
        fn state(&self) -> Value {
            json!({ "track": { "title": "Titre" }, "paused": false })
        }
        fn command(&self, body: Value) -> Result<Value, String> {
            Ok(body["action"].clone())
        }
    }

    fn send(port: u16, method: &str, path: &str, headers: &str, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn cle_ou_app_locale_seulement() {
        let remote = Remote::start(0, "cle-de-test".into(), Arc::new(Fake)).unwrap();
        let p = remote.port;
        let host = "Host: 127.0.0.1\r\n";
        assert!(send(p, "GET", "/", host, "").starts_with("HTTP/1.1 404"));
        assert!(send(p, "GET", "/api/state", host, "").starts_with("HTTP/1.1 401"));
        assert!(send(p, "GET", "/api/state?k=mauvaise", host, "").starts_with("HTTP/1.1 401"));
        assert!(send(p, "GET", "/api/state?k=cle-de-test", host, "").contains("Titre"));
        assert!(send(p, "GET", "/api/state", &format!("{host}X-Sona-Local: streamdeck\r\n"), "").starts_with("HTTP/1.1 200"));
        // DNS rebinding : l'en-tête seul ne suffit pas.
        assert!(send(p, "GET", "/api/state", "Host: evil.example:1\r\nX-Sona-Local: 1\r\n", "").starts_with("HTTP/1.1 401"));
        let key = format!("{host}X-Sona-Key: cle-de-test\r\n");
        assert!(send(p, "POST", "/api/command", &key, r#"{"action":"next"}"#).contains(r#""result":"next""#));
        assert!(send(p, "POST", "/api/command", &key, "pas du json").starts_with("HTTP/1.1 400"));
        assert!(send(p, "POST", "/api/command", &key, "{}").starts_with("HTTP/1.1 400"));
    }

    #[test]
    fn evenements_en_direct_et_port_suivant() {
        let first = Remote::start(0, "k".into(), Arc::new(Fake)).unwrap();
        let second = Remote::start(first.port, "k".into(), Arc::new(Fake)).unwrap();
        assert_ne!(first.port, second.port);
        let mut s = TcpStream::connect(("127.0.0.1", second.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(s, "GET /api/events?k=k&name=Stream%20Deck HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut lines = BufReader::new(s).lines().map(Result::unwrap);
        assert!(lines.any(|l| l.contains("Titre")));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(second.clients()[0]["name"], "Stream Deck");
        second.broadcast(&json!({ "n": 42 }));
        assert!(lines.any(|l| l == r#"data: {"n":42}"#));
    }
}
