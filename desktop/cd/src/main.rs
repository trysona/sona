//! Le lecteur de CD audio de Sona pour Windows (app Electron), en programme à part.
//!
//! Même code que l'app Rust : la table des pistes, les secteurs bruts et MusicBrainz viennent de
//! `desktop-rs/src/cd.rs` et `disc.rs`, inclus tels quels. L'app Electron lance ce programme, lit sa première
//! ligne `{"ready":true,"port":…,"token":…}`, puis lui parle en HTTP sur 127.0.0.1 ; chaque adresse commence par
//! la clé secrète, que seule l'app connaît. Une ligne `{"changed":true}` annonce un disque inséré ou retiré.
//! Quand l'app se ferme, son entrée standard se ferme et ce programme s'arrête avec elle.

#![allow(dead_code)] // cd.rs et disc.rs servent aussi à l'app Tauri : tout n'est pas utilisé ici

#[path = "../../../desktop-rs/src/cd.rs"]
mod cd;
#[path = "../../../desktop-rs/src/disc.rs"]
mod disc;

use std::io::{BufRead, Cursor};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server};

/// Au plus 384 Ko par réponse : le son démarre sans attendre le reste (le lecteur redemande la suite).
const SLICE: u64 = 384 * 1024;

/// « bytes=début-fin » (fin facultative) sur un fichier de `total` octets : les octets à servir.
/// `Err` : demande impossible (début après la fin du fichier, fin avant le début).
fn range(header: Option<&str>, total: u64) -> Result<(u64, u64), ()> {
    let (from, to) = header
        .and_then(|v| v.strip_prefix("bytes="))
        .and_then(|v| v.split_once('-'))
        .map_or((0, None), |(a, b)| (a.parse::<u64>().unwrap_or(0), b.parse::<u64>().ok()));
    if from >= total || to.is_some_and(|t| t < from) {
        return Err(());
    }
    Ok((from, to.unwrap_or(u64::MAX).min(from.saturating_add(SLICE - 1)).min(total - 1)))
}

/// Ce qui suit la clé secrète dans l'adresse (`scan`, `audio/E/1234/99`, `eject/E`), sans la barre oblique de tête.
fn route<'a>(path: &'a str, token: &str) -> Option<&'a str> {
    path.strip_prefix('/')?.strip_prefix(token)?.strip_prefix('/')
}

type Reply = Response<Cursor<Vec<u8>>>;

fn reply(status: u16, mime: &str, body: Vec<u8>) -> Reply {
    let header = Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).expect("en-tête valide");
    Response::from_data(body).with_status_code(status).with_header(header)
}

fn with(response: Reply, name: &str, value: String) -> Reply {
    response.with_header(Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("en-tête valide"))
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("moteur asynchrone").block_on(future)
}

/// Le disque inséré : ses pistes (chemins de lecture compris) et, si `lookup`, ce que MusicBrainz en sait.
fn scan(data: &PathBuf, lookup: bool) -> Value {
    let Some(found) = cd::scan() else { return json!({ "present": false }) };
    let album = if lookup { block_on(disc::lookup(data, &found)).ok().flatten() } else { disc::kept(data, &found) };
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
                "url": format!("audio/{}/{}/{}", found.drive, s.start, s.sectors),
            })
        })
        .collect();
    json!({
        "present": true, "drive": found.drive.to_string(), "id": id, "tracks": tracks, "known": album.is_some(),
        "album": album.as_ref().map(|a| a.title.clone()), "artist": album.as_ref().map(|a| a.artist.clone()),
        "covers": album.map(|a| a.covers).unwrap_or_default(),
    })
}

fn audio(request: &Request, path: &str) -> Reply {
    let Some(span) = cd::span(path.trim_start_matches("audio")) else { return reply(404, "text/plain", Vec::new()) };
    let total = cd::wav_size(span.sectors);
    let asked = request.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string());
    match range(asked.as_deref(), total) {
        Err(()) => with(reply(416, "text/plain", Vec::new()), "Content-Range", format!("bytes */{total}")),
        Ok((from, to)) => match cd::wav_range(span, from, to) {
            Some(data) => with(with(reply(206, "audio/wav", data), "Content-Range", format!("bytes {from}-{to}/{total}")), "Accept-Ranges", "bytes".into()),
            None => reply(503, "text/plain", Vec::new()),
        },
    }
}

fn handle(request: Request, token: &str, data: &PathBuf) {
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let answer = match (route(path, token), request.method()) {
        (Some("scan"), Method::Get) => reply(200, "application/json", scan(data, query.contains("lookup=1")).to_string().into_bytes()),
        (Some(p), Method::Get) if p.starts_with("audio/") => audio(&request, p),
        (Some(p), Method::Post) if p.starts_with("eject/") => match p["eject/".len()..].chars().next().map(cd::eject) {
            Some(Ok(())) => reply(204, "text/plain", Vec::new()),
            Some(Err(e)) => reply(500, "text/plain", e.to_string().into_bytes()),
            None => reply(400, "text/plain", b"Lecteur inconnu.".to_vec()),
        },
        _ => reply(404, "text/plain", Vec::new()),
    };
    let _ = request.respond(answer);
}

fn main() {
    let data = std::env::args().skip_while(|a| a != "--data").nth(1).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("sona-cd"));
    let mut seed = [0u8; 16];
    getrandom::fill(&mut seed).expect("pas d'aléa système");
    let token: String = seed.iter().map(|b| format!("{b:02x}")).collect();
    let server = Server::http("127.0.0.1:0").expect("port local indisponible");
    let port = server.server_addr().to_ip().expect("adresse locale").port();
    println!("{}", json!({ "ready": true, "port": port, "token": token }));
    cd::watch(|| println!("{}", json!({ "changed": true })));
    std::thread::spawn(|| {
        std::io::stdin().lock().lines().for_each(drop);
        std::process::exit(0);
    });
    let (token, data) = (Arc::new(token), Arc::new(data));
    for request in server.incoming_requests() {
        let (token, data) = (token.clone(), data.clone());
        std::thread::spawn(move || handle(request, &token, &data));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plages_d_octets() {
        let total = 10_000_000;
        // Sans plage : le début, par tranches.
        assert_eq!(range(None, total), Ok((0, SLICE - 1)));
        assert_eq!(range(Some("bytes=1000-"), total), Ok((1000, 1000 + SLICE - 1)));
        assert_eq!(range(Some("bytes=10-99"), total), Ok((10, 99)));
        // La fin du fichier borne la tranche.
        assert_eq!(range(Some("bytes=9999990-"), total), Ok((9_999_990, 9_999_999)));
        // Demandes impossibles : 416, jamais de calcul de longueur négative.
        assert_eq!(range(Some("bytes=10000000-"), total), Err(()));
        assert_eq!(range(Some("bytes=500-100"), total), Err(()));
    }

    #[test]
    fn seule_la_cle_secrete_ouvre_une_adresse() {
        assert_eq!(route("/abc/scan", "abc"), Some("scan"));
        assert_eq!(route("/abc/audio/E/1/2", "abc"), Some("audio/E/1/2"));
        assert_eq!(route("/abd/scan", "abc"), None);
        assert_eq!(route("/scan", "abc"), None);
        // Une clé qui n'est que le début d'un autre mot n'ouvre rien.
        assert_eq!(route("/abcdef/scan", "abc"), None);
    }
}
