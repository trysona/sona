//! Page publique d'un lien de partage (`app/api/routers/share.py`, `services/share.py`) : `GET /s/{token}` (pochette, titres, aperçu riche pour
//! les messageries) et `GET /s/{token}/preview/{index}` (extrait officiel de 30 s, redirection vers le fichier de Deezer). Jamais l'audio complet :
//! Sona est privé. Les contenus d'une source non portée (Spotify avec API) sont relayés à Python.

use std::{
    collections::{HashMap, VecDeque},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use super::{
    catalog::{any_album, any_track, needs_python},
    path_id,
    share_assets::{PLAY_ICON, SCRIPT, STYLE},
};
use crate::{
    app::AppState,
    artwork::resize_url,
    auth::ApiError,
    models::TrackInfo,
    preview::complete_preview,
    privacy::Hidden,
    proxy,
    repo::{self, ShareLink},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/s/{token}", get(page)).route("/s/{token}/preview/{index}", get(preview))
}

/// Pages publiques : 120 requêtes par 5 min et par adresse, extraits compris.
const RATE_LIMIT: usize = 120;
const RATE_WINDOW: Duration = Duration::from_secs(300);
const MAX_PUBLIC_TRACKS: usize = 50;
const TRACKS_TTL: Duration = Duration::from_secs(300);

static HITS: LazyLock<Mutex<HashMap<String, VecDeque<Instant>>>> = LazyLock::new(Default::default);
static TRACKS: LazyLock<Mutex<HashMap<String, (Instant, Vec<TrackInfo>)>>> = LazyLock::new(Default::default);

/// Adresse du visiteur : derrière le reverse proxy local, celle qu'il transmet.
fn client_ip(h: &HeaderMap) -> String {
    h.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("127.0.0.1").to_owned()
}

fn rate_limited(h: &HeaderMap) -> bool {
    let now = Instant::now();
    let mut all = HITS.lock().unwrap();
    let hits = all.entry(client_ip(h)).or_default();
    while hits.front().is_some_and(|t| now.duration_since(*t) > RATE_WINDOW) {
        hits.pop_front();
    }
    if hits.len() >= RATE_LIMIT {
        return true;
    }
    hits.push_back(now);
    if all.len() > 5000 {
        // Adresses de passage : on oublie les plus anciennes.
        let old: Vec<String> = all.keys().take(1000).cloned().collect();
        for k in old {
            all.remove(&k);
        }
    }
    false
}

const SECURITY_HEADERS: [(&str, &str); 4] = [
    ("x-robots-tag", "noindex, nofollow"),
    ("referrer-policy", "no-referrer"),
    ("x-content-type-options", "nosniff"),
    (
        "content-security-policy",
        "default-src 'none'; img-src https: data:; media-src https:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    ),
];

fn html_response(status: StatusCode, body: String, extra: &[(&'static str, &'static str)]) -> Response {
    let mut resp = Response::new(axum::body::Body::from(body));
    *resp.status_mut() = status;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    for (k, v) in SECURITY_HEADERS.iter().chain(extra.iter()) {
        h.insert(HeaderName::from_static(k), HeaderValue::from_static(v));
    }
    resp
}

/// Lien actif (ni révoqué ni expiré), sinon `None`.
async fn resolve(s: &AppState, token: &str) -> Result<Option<ShareLink>, ApiError> {
    if !(16..=64).contains(&token.chars().count()) {
        return Ok(None);
    }
    let mut link = repo::share_get(&s.db, token).await.map_err(ApiError::internal)?.filter(ShareLink::active);
    // La pochette d'une playlist peut être celle d'un titre devenu privé.
    if let Some(l) = link.as_mut().filter(|l| l.cover_url.is_some()) {
        let hidden = Hidden::load(&s.db).await.map_err(ApiError::internal)?;
        l.cover_url = l.cover_url.take().filter(|c| !hidden.mentions(c));
    }
    Ok(link)
}

/// Titres du contenu partagé (les 50 premiers), gardés quelques minutes : chaque extrait écouté sur la page les redemande.
async fn tracks(s: &AppState, link: &ShareLink) -> Vec<TrackInfo> {
    // La page est publique : jamais les titres d'un artiste privé.
    let Ok(hidden) = Hidden::load(&s.db).await else { return Vec::new() };
    let mut found = all_tracks(s, link).await;
    found.retain(|t| !hidden.has(Some(&t.source), Some(&t.source_id), &t.artist));
    found
}

async fn all_tracks(s: &AppState, link: &ShareLink) -> Vec<TrackInfo> {
    if let Some((at, found)) = TRACKS.lock().unwrap().get(&link.token) {
        if at.elapsed() < TRACKS_TTL {
            return found.clone();
        }
    }
    let found: Result<Vec<TrackInfo>, String> = async {
        match link.kind.as_str() {
            "track" => Ok(vec![any_track(s, &link.source, &link.ref_).await.map_err(|e| e.1.to_string())?]),
            "album" => Ok(any_album(s, &link.source, &link.ref_).await.map_err(|e| e.1.to_string())?.tracks),
            "playlist" => {
                let id: i64 = link.ref_.parse().map_err(|_| "identifiant illisible".to_owned())?;
                Ok(repo::playlist_tracks(&s.db, id).await.map_err(|e| e.to_string())?.into_iter().map(|e| e.track.into()).collect())
            }
            _ => Ok(Vec::new()),
        }
    }
    .await;
    let mut found = found.unwrap_or_else(|e| {
        tracing::info!("Contenu du lien {} indisponible : {e}", link.token.chars().take(6).collect::<String>());
        Vec::new()
    });
    found.truncate(MAX_PUBLIC_TRACKS);
    TRACKS.lock().unwrap().insert(link.token.clone(), (Instant::now(), found.clone()));
    found
}

/// Mêmes remplacements que `html.escape` de Python (guillemets compris).
fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}

fn duration(seconds: Option<i64>) -> String {
    match seconds.filter(|s| *s != 0) {
        Some(s) => format!("{}:{:02}", s.div_euclid(60), s.rem_euclid(60)),
        None => String::new(),
    }
}

/// URL publique canonique d'un morceau.
fn track_url(t: &TrackInfo) -> Option<String> {
    match t.source.as_str() {
        "deezer" => Some(format!("https://www.deezer.com/track/{}", t.source_id)),
        "spotify" => Some(format!("https://open.spotify.com/track/{}", t.source_id)),
        "youtube" => Some(format!("https://www.youtube.com/watch?v={}", t.source_id)),
        "soundcloud" => Some(format!("https://api.soundcloud.com/tracks/{}", t.source_id)),
        "apple" => t.album_source_id.as_deref().filter(|a| !a.is_empty()).map(|a| format!("https://music.apple.com/us/album/song/{a}?i={}", t.source_id)),
        _ => None,
    }
}

/// « Écouter sur … » : la plateforme d'origine, pour qui n'est pas membre.
fn external(link: &ShareLink, found: &[TrackInfo]) -> Option<(String, &'static str)> {
    let name = |s: &str| match s {
        "deezer" => Some("Deezer"),
        "spotify" => Some("Spotify"),
        "youtube" => Some("YouTube"),
        "apple" => Some("Apple Music"),
        "soundcloud" => Some("SoundCloud"),
        _ => None,
    };
    if link.kind == "track" {
        if let Some(first) = found.first() {
            if let (Some(url), Some(n)) = (track_url(first), name(&first.source)) {
                return Some((url.replace("api.soundcloud.com/tracks/", "soundcloud.com/tracks/"), n));
            }
        }
    }
    match (link.kind.as_str(), link.source.as_str()) {
        ("album", "deezer") => Some((format!("https://www.deezer.com/album/{}", link.ref_), "Deezer")),
        ("album", "spotify") => Some((format!("https://open.spotify.com/album/{}", link.ref_), "Spotify")),
        _ => None,
    }
}

fn cover(url: Option<&str>, size: u32) -> String {
    url.filter(|u| !u.is_empty()).map(|u| resize_url(u, size)).unwrap_or_default()
}

fn message_page(title: &str, message: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"fr\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"robots\" content=\"noindex, nofollow\"><title>{} — Sona</title><style>{STYLE}</style></head>\n<body><main style=\"min-height:80vh;justify-content:center\"><div class=\"logo\"><i><svg viewBox=\"88.42 88.25 223.50 223.50\" aria-hidden=\"true\"><path d=\"M271.23,120.00 L133.00,120.00 A15.00,15.00 0 0 0 118.00,135.00 L118.00,146.83 A15.00,15.00 0 0 0 121.19,156.07 L173.56,222.99 A13.00,13.00 0 0 1 163.32,244.00 L133.00,244.00 A15.00,15.00 0 0 0 118.00,259.00 L118.00,265.00 A15.00,15.00 0 0 0 133.00,280.00 L260.23,280.00 A15.00,15.00 0 0 0 274.25,259.66 L269.52,247.24 A212.16,212.16 0 0 0 237.99,191.57 L226.56,177.04 A13.00,13.00 0 0 1 236.77,156.00 L259.97,156.00 A15.00,15.00 0 0 0 272.45,149.32 L280.48,137.28 A11.11,11.11 0 0 0 271.23,120.00 Z\" fill=\"#d2d1d8\"/></svg></i>Sona</div><h1>{}</h1>\n<p class=\"sub\">{}</p></main></body></html>",
        esc(title),
        esc(title),
        esc(message)
    )
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn share_page(link: &ShareLink, found: &[TrackInfo], url: &str, web_app: Option<&str>) -> String {
    let kind_label = match link.kind.as_str() {
        "track" => "Titre",
        "album" => "Album",
        "playlist" => "Playlist",
        _ => "",
    };
    let cover_url = cover(link.cover_url.as_deref(), 600);
    let og_image = cover(link.cover_url.as_deref(), 1000);
    let subtitle = link.subtitle.as_deref().filter(|s| !s.is_empty());
    let description = match subtitle {
        Some(sub) => format!("{kind_label} · {sub}"),
        None => kind_label.to_owned(),
    };
    let og_type = match link.kind.as_str() {
        "track" => "music.song",
        "album" => "music.album",
        "playlist" => "music.playlist",
        _ => "website",
    };
    let mut meta: Vec<(&str, String)> = vec![
        ("og:type", og_type.into()),
        ("og:title", link.title.clone()),
        ("og:description", format!("{description} — extrait sur Sona")),
        ("og:url", url.into()),
        ("og:site_name", "Sona".into()),
        ("twitter:card", "summary_large_image".into()),
        ("twitter:title", link.title.clone()),
        ("twitter:description", description.clone()),
    ];
    if !og_image.is_empty() {
        meta.extend([("og:image", og_image.clone()), ("og:image:width", "1000".into()), ("og:image:height", "1000".into()), ("og:image:alt", format!("Pochette de {}", link.title)), ("twitter:image", og_image.clone())]);
    }
    let meta_tags = meta.iter().map(|(k, v)| format!("<meta {}=\"{}\" content=\"{}\">", if k.starts_with("twitter:") { "name" } else { "property" }, esc(k), esc(v))).collect::<Vec<_>>().join("\n");
    let ld_type = match link.kind.as_str() {
        "track" => "MusicRecording",
        "album" => "MusicAlbum",
        _ => "MusicPlaylist",
    };
    let mut ld = format!("{{\"@context\": \"https://schema.org\", \"@type\": {}, \"name\": {}, \"url\": {}", json_str(ld_type), json_str(&link.title), json_str(url));
    if !og_image.is_empty() {
        ld.push_str(&format!(", \"image\": {}", json_str(&og_image)));
    }
    ld.push('}');
    // « < » échappé : le JSON ne peut pas fermer la balise <script>.
    let ld_json = ld.replace('<', "\\u003c");
    let cover_html = if cover_url.is_empty() { "<div class=\"cover\"></div>".to_owned() } else { format!("<img class=\"cover\" src=\"{}\" alt=\"Pochette de {}\">", esc(&cover_url), esc(&link.title)) };

    let mut buttons: Vec<String> = Vec::new();
    if let Some(web) = web_app {
        buttons.push(format!("<a class=\"btn primary\" href=\"{}/#/s/{}\">Ouvrir dans Sona</a>", esc(web), esc(&link.token)));
    }
    buttons.push(format!("<a class=\"btn\" href=\"encre://share?token={}\">Ouvrir dans l'app iPhone</a>", esc(&link.token)));
    if let Some((href, name)) = external(link, found) {
        buttons.push(format!("<a class=\"btn\" href=\"{}\" rel=\"noopener noreferrer\">Écouter sur {}</a>", esc(&href), esc(name)));
    }

    let mut rows = String::new();
    if link.kind != "track" && !found.is_empty() {
        let items: String = found
            .iter()
            .enumerate()
            .map(|(i, t)| {
                format!(
                    "<li data-i=\"{i}\"><span class=\"n\">{}</span><div><b>{}</b><span>{}</span></div><span class=\"d\">{}</span><button aria-label=\"Écouter l'extrait de {}\">{PLAY_ICON}</button></li>",
                    i + 1,
                    esc(&t.title),
                    esc(&t.artist),
                    duration(t.duration_seconds),
                    esc(&t.title)
                )
            })
            .collect();
        rows = format!("<ol>{items}</ol>");
        if link.kind == "playlist" && subtitle.is_some() && found.len() >= MAX_PUBLIC_TRACKS {
            rows.push_str(&format!("<p class=\"more\">Les {MAX_PUBLIC_TRACKS} premiers titres.</p>"));
        }
    }

    let main_button = format!(
        "<button class=\"play\" data-main data-i=\"0\" data-idle=\"Écouter un extrait\" {}><svg viewBox=\"0 0 40 40\" aria-hidden=\"true\"><circle cx=\"20\" cy=\"20\" r=\"18\" fill=\"#000\"/><circle class=\"ring\" cx=\"20\" cy=\"20\" r=\"18\" fill=\"none\" stroke=\"#fff\" stroke-width=\"2\" stroke-dasharray=\"113\" stroke-dashoffset=\"113\" transform=\"rotate(-90 20 20)\"/><g transform=\"translate(8 8)\" color=\"#fff\" data-icon><path d=\"M8 5.5v13l10.5-6.5z\" fill=\"currentColor\"/></g></svg><span data-label>Écouter un extrait</span></button>",
        if found.is_empty() { "disabled" } else { "" }
    );

    format!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\n<meta name=\"robots\" content=\"noindex, nofollow\">\n<meta name=\"theme-color\" content=\"#050507\">\n<title>{} · {} — Sona</title>\n<meta name=\"description\" content=\"{}\">\n{meta_tags}\n<script type=\"application/ld+json\">{ld_json}</script>\n<style>{STYLE}</style>\n</head>\n<body>\n<div class=\"bg\" style=\"background-image:url('{}')\"></div>\n<main>\n  <div class=\"logo\"><i><svg viewBox=\"88.42 88.25 223.50 223.50\" aria-hidden=\"true\"><path d=\"M271.23,120.00 L133.00,120.00 A15.00,15.00 0 0 0 118.00,135.00 L118.00,146.83 A15.00,15.00 0 0 0 121.19,156.07 L173.56,222.99 A13.00,13.00 0 0 1 163.32,244.00 L133.00,244.00 A15.00,15.00 0 0 0 118.00,259.00 L118.00,265.00 A15.00,15.00 0 0 0 133.00,280.00 L260.23,280.00 A15.00,15.00 0 0 0 274.25,259.66 L269.52,247.24 A212.16,212.16 0 0 0 237.99,191.57 L226.56,177.04 A13.00,13.00 0 0 1 236.77,156.00 L259.97,156.00 A15.00,15.00 0 0 0 272.45,149.32 L280.48,137.28 A11.11,11.11 0 0 0 271.23,120.00 Z\" fill=\"#d2d1d8\"/></svg></i>Sona</div>\n  {cover_html}\n  <div class=\"kind\">{}</div>\n  <h1>{}</h1>\n  <div class=\"sub\">{}</div>\n  {main_button}\n  <div class=\"note\">Extraits officiels de 30 s</div>\n  <div class=\"cta\">{}</div>\n  {rows}\n  <footer>Partagé depuis <b>Sona</b>, un service de musique privé, sur invitation. Cette page ne diffuse que des extraits de 30 secondes.</footer>\n</main>\n<script>{SCRIPT}</script>\n</body>\n</html>",
        esc(&link.title),
        esc(subtitle.unwrap_or(kind_label)),
        esc(&description),
        esc(&cover(link.cover_url.as_deref(), 300)),
        esc(kind_label),
        esc(&link.title),
        esc(subtitle.unwrap_or("")),
        buttons.concat()
    )
}

fn public_url(s: &AppState, headers: &HeaderMap, token: &str) -> String {
    let base = s.settings.share_base_url.clone().unwrap_or_else(|| super::share::request_base(headers).trim_end_matches('/').to_owned());
    format!("{base}/s/{token}")
}

async fn page(State(s): State<AppState>, Path(token): Path<String>, req: Request) -> Result<Response, ApiError> {
    let headers = req.headers().clone();
    if rate_limited(&headers) {
        return Ok(html_response(StatusCode::TOO_MANY_REQUESTS, message_page("Trop de visites", "Réessaie dans quelques minutes."), &[]));
    }
    let Some(link) = resolve(&s, &token).await? else {
        let known = if (16..=64).contains(&token.chars().count()) { repo::share_get(&s.db, &token).await.map_err(ApiError::internal)? } else { None };
        let title = if known.as_ref().is_some_and(|k| k.revoked == 0) { "Ce lien a expiré" } else { "Ce lien n'existe plus" };
        let status = if known.is_some() { StatusCode::GONE } else { StatusCode::NOT_FOUND };
        return Ok(html_response(status, message_page(title, "La personne qui l'a partagé l'a peut-être retiré. Demande-lui un nouveau lien."), &[]));
    };
    if link.kind != "playlist" && needs_python(&s, &link.source) {
        return Ok(proxy::fallback(State(s), req).await);
    }
    repo::share_viewed(&s.db, &token).await.map_err(ApiError::internal)?;
    let found = tracks(&s, &link).await;
    let body = share_page(&link, &found, &public_url(&s, &headers, &token), s.settings.web_app_url.as_deref());
    Ok(html_response(StatusCode::OK, body, &[("cache-control", "public, max-age=60")]))
}

/// Extrait de 30 s : redirection vers le fichier officiel de Deezer.
async fn preview(State(s): State<AppState>, Path((token, index)): Path<(String, String)>, req: Request) -> Result<Response, ApiError> {
    let index = path_id(&index, "index")?;
    let headers = req.headers().clone();
    if rate_limited(&headers) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Trop de requêtes."));
    }
    let Some(link) = resolve(&s, &token).await? else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Lien inconnu."));
    };
    if link.kind != "playlist" && needs_python(&s, &link.source) {
        return Ok(proxy::fallback(State(s), req).await);
    }
    let found = tracks(&s, &link).await;
    let Some(mut track) = usize::try_from(index).ok().and_then(|i| found.get(i).cloned()) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Pas d'extrait pour ce titre."));
    };
    if track.source == "deezer" && track.preview_url.as_deref().is_none_or(str::is_empty) {
        match s.deezer.track(&track.source_id).await {
            Ok(t) => track = t,
            Err(_) => return Err(ApiError::new(StatusCode::NOT_FOUND, "Pas d'extrait pour ce titre.")),
        }
    }
    if track.preview_url.as_deref().is_none_or(str::is_empty) {
        track = complete_preview(&s.deezer, track).await;
    }
    let url = track.preview_url.filter(|u| u.starts_with("https://"));
    let Some(url) = url else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Pas d'extrait pour ce titre.")) };
    let mut resp = Response::new(axum::body::Body::empty());
    *resp.status_mut() = StatusCode::FOUND;
    let h = resp.headers_mut();
    h.insert(header::LOCATION, HeaderValue::from_str(&url).map_err(ApiError::internal)?);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp.into_response())
}

