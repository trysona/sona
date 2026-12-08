//! Playlist publique Apple Music, lue depuis sa page (`app/providers/apple.py`, `get_playlist`). La page s'arrête à 300 titres : la liste
//! complète (avec les ISRC) vient de l'API du lecteur web, avec le jeton embarqué dans son code ; la page reste le repli si elle change.

use std::{
    collections::{HashSet, VecDeque},
    sync::LazyLock,
};

use regex::Regex;
use serde_json::Value;

use crate::{
    apple::{Apple, AppleError},
    import_playlist::ExternalPlaylist,
    models::TrackInfo,
};

const WEB_ORIGIN: &str = "https://music.apple.com";
const MEDIA_API: &str = "https://amp-api.music.apple.com";
const MAX_SCRIPTS_SCANNED: usize = 20;
const PLAYLIST_MAX_TRACKS: usize = 1000;
const PAGE_LIMIT: usize = 300;
// Sans les en-têtes d'un navigateur, certaines pages publiques renvoient une coquille vide.
const HEADERS: [(&str, &str); 3] = [
    ("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15"),
    ("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    ("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8"),
];

macro_rules! regex {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("regex Apple"));
    };
}
// Jeton « développeur » du lecteur web (un JWT : son en-tête encodé commence toujours par « eyJh »).
regex!(TOKEN, r"eyJh[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}");
regex!(SCRIPT_SRC, r#"(?i)<(?:script|link)[^>]+(?:src|href)=["']([^"']+\.js)["']"#);
regex!(SCRIPT_IMPORT, r#"["'`](?:\./|/)?((?:assets/)?[\w~.-]+\.js)["'`]"#);
regex!(PLAYLIST_ID, r"/(pl\.[A-Za-z0-9._-]+)");
regex!(STOREFRONT, r"music\.apple\.com/([a-z]{2})/");
regex!(SONG_URL, r#"music\.apple\.com/[a-z]{2}/song/(?:[^/"?\s]+/)?(\d+)"#);
regex!(DIGITS, r"(\d{5,})");
regex!(LOCKUP_ID, r"(?:[?&]i=|/)(\d{5,})(?:$|[?&#])");
regex!(SCRIPT_TAG, r"(?is)<script\b([^>]*)>(.*?)</script>");
regex!(META, r"(?i)<meta\b[^>]*>");
regex!(CONTENT, r#"\bcontent=["']([^"']*)["']"#);
regex!(ON_APPLE, r"(?i)\s+(?:sur|on|en)\s+Apple\s+Music\s*$");
regex!(DASH_APPLE, r"(?i)\s+[-–—|]\s+(?:Playlist\s+[-–—|]\s+)?Apple\s+Music\s*$");

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

/// Tous les objets d'un document JSON, dans l'ordre du document (parent avant enfants).
fn walk<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
    match node {
        Value::Object(map) => {
            out.push(node);
            map.values().for_each(|v| walk(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
        _ => {}
    }
}

/// Contenus JSON des balises `<script>` portant cet attribut.
fn script_json(page: &str, attribute: &str) -> Vec<Value> {
    SCRIPT_TAG
        .captures_iter(page)
        .filter(|m| m[1].contains(&format!("\"{attribute}\"")) || m[1].contains(&format!("'{attribute}'")))
        .filter_map(|m| serde_json::from_str(&m[2]).ok())
        .collect()
}

/// Valeur d'une balise `<meta property|name="key" content="…">`.
fn meta_content(page: &str, key: &str) -> Option<String> {
    let head = page.split("</head>").next().unwrap_or(page);
    let wanted = [format!("property=\"{key}\""), format!("name=\"{key}\""), format!("property='{key}'"), format!("name='{key}'")];
    META.find_iter(head).map(|m| m.as_str()).filter(|tag| wanted.iter().any(|w| tag.contains(w.as_str()))).find_map(|tag| {
        let content = CONTENT.captures(tag)?;
        let value = html_escape::decode_html_entities(&content[1]).trim().to_owned();
        (!value.is_empty()).then_some(value)
    })
}

/// `{"dictionary": {"url": "…/{w}x{h}bb.{f}"}}` (ou `{"url": …}`) → adresse en 1000 px.
fn artwork(v: &Value) -> Option<String> {
    let url = text(&v["dictionary"]["url"]).or_else(|| text(&v["url"]))?;
    Some(url.replace("{w}", "1000").replace("{h}", "1000").replace("{c}", "bb").replace("{f}", "jpg"))
}

fn song_id(lockup: &Value) -> Option<String> {
    let descriptor = &lockup["contentDescriptor"];
    for key in ["storeAdamID", "storeAdamId"] {
        match &descriptor["identifiers"][key] {
            Value::String(s) if !s.is_empty() => return Some(s.clone()),
            Value::Number(n) if n.as_u64() != Some(0) => return Some(n.to_string()),
            _ => {}
        }
    }
    [&descriptor["url"], &lockup["url"]].into_iter().filter_map(Value::as_str).find_map(|u| LOCKUP_ID.captures(u).map(|m| m[1].to_owned()))
}

fn track(source_id: String, title: &str, artist: String, album: Option<&str>, duration_ms: &Value, cover_url: Option<String>) -> TrackInfo {
    TrackInfo { release_date: None, popularity: None,
        source: "apple".into(),
        source_id,
        title: title.to_owned(),
        artist,
        album: album.map(str::to_owned),
        year: None,
        duration_seconds: duration_ms.as_i64().filter(|d| *d > 0).map(|d| d / 1000),
        cover_url,
        artist_source_id: None,
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    }
}

/// Ligne « trackLockup » de la page.
fn track_from_lockup(lockup: &Value) -> Option<TrackInfo> {
    let title = lockup["title"].as_str()?;
    let artist = text(&lockup["artistName"]).map(str::to_owned).unwrap_or_else(|| {
        lockup["subtitleLinks"].as_array().into_iter().flatten().filter_map(|l| text(&l["title"])).collect::<Vec<_>>().join(", ")
    });
    if artist.is_empty() {
        return None;
    }
    let album = lockup["tertiaryLinks"].as_array().and_then(|l| l.iter().find(|l| l.is_object())).and_then(|l| l["title"].as_str());
    Some(track(song_id(lockup).unwrap_or_default(), title, artist, album, &lockup["duration"], artwork(&lockup["artwork"])))
}

/// Morceau de l'API du lecteur web.
fn track_from_media_api(item: &Value) -> Option<TrackInfo> {
    if item.get("type").is_some_and(|t| t != "songs") {
        return None;
    }
    let a = &item["attributes"];
    let id = item["id"].as_str().map(str::to_owned).or_else(|| item["id"].as_u64().map(|n| n.to_string())).filter(|i| !i.is_empty())?;
    let artist = text(&a["artistName"]).unwrap_or("Artiste inconnu").to_owned();
    let mut t = track(id, text(&a["name"])?, artist, a["albumName"].as_str(), &a["durationInMillis"], artwork(&a["artwork"]));
    t.year = text(&a["releaseDate"]).filter(|d| d.len() >= 4).and_then(|d| d.get(..4)).map(str::to_owned);
    t.isrc = text(&a["isrc"]).map(str::to_owned);
    Some(t)
}

fn playlist_name(page: &str) -> String {
    let name = meta_content(page, "apple:title").or_else(|| meta_content(page, "og:title")).unwrap_or_else(|| "Playlist Apple Music".into());
    let name = ON_APPLE.replace(&name, "");
    let name = DASH_APPLE.replace(&name, "").trim().to_owned();
    if name.is_empty() { "Playlist Apple Music".into() } else { name }
}

/// Pochette carrée de la playlist (en-tête de la page) : `og:image` n'est que la bannière 1200×630 des aperçus de lien.
fn header_cover(page: &str) -> Option<String> {
    script_json(page, "serialized-server-data").iter().find_map(|document| {
        let mut all = Vec::new();
        walk(document, &mut all);
        all.into_iter().filter(|d| d["itemKind"] == "containerDetailHeaderLockup").filter_map(|d| d["items"].as_array()).flatten().find_map(|i| artwork(&i["artwork"]))
    })
}

/// Pochette d'une playlist publiée, d'après son identifiant (`pl.…`). Une playlist privée n'a pas de page : `None`.
pub async fn playlist_cover(apple: &Apple, id: &str) -> Option<String> {
    let resp = get(apple.http(), &format!("{WEB_ORIGIN}/fr/playlist/_/{id}"), None).await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    header_cover(&resp.text().await.ok()?)
}

/// La playlist telle que la page la décrit, et les identifiants cités quand ses lignes sont illisibles (à compléter par l'API iTunes).
fn parse_page(page: &str) -> (ExternalPlaylist, Vec<String>) {
    let mut tracks: Vec<TrackInfo> = Vec::new();
    for document in script_json(page, "serialized-server-data") {
        let mut all = Vec::new();
        walk(&document, &mut all);
        let mut lockups: Vec<&Value> =
            all.iter().filter(|d| d["itemKind"] == "trackLockup").filter_map(|d| d["items"].as_array()).flatten().filter(|i| i.is_object()).collect();
        if lockups.is_empty() {
            // Forme inconnue : toute ligne qui a un titre, un artiste et une durée.
            lockups = all.iter().copied().filter(|d| d["title"].is_string() && d["artistName"].is_string() && (d.get("duration").is_some() || d.get("contentDescriptor").is_some())).collect();
        }
        tracks = lockups.into_iter().filter_map(track_from_lockup).collect();
        if !tracks.is_empty() {
            break;
        }
    }
    let mut ids: Vec<String> = Vec::new();
    if tracks.is_empty() {
        for document in script_json(page, "application/ld+json") {
            let mut all = Vec::new();
            walk(&document, &mut all);
            for d in all.into_iter().filter(|d| d["@type"] == "MusicRecording") {
                if let Some(m) = d["url"].as_str().and_then(|u| DIGITS.captures_iter(u).last()) {
                    ids.push(m[1].to_owned());
                }
            }
        }
        if ids.is_empty() {
            ids = SONG_URL.captures_iter(page).map(|m| m[1].to_owned()).collect();
        }
        let mut seen = HashSet::new();
        ids.retain(|i| seen.insert(i.clone()));
    }
    tracks.truncate(PLAYLIST_MAX_TRACKS);
    ids.truncate(PLAYLIST_MAX_TRACKS);
    let playlist = ExternalPlaylist {
        name: playlist_name(page),
        description: meta_content(page, "og:description"),
        cover_url: header_cover(page).or_else(|| meta_content(page, "og:image")),
        tracks,
        note: None,
    };
    (playlist, ids)
}

async fn get(http: &reqwest::Client, url: &str, token: Option<&str>) -> Result<reqwest::Response, AppleError> {
    let mut request = http.get(url);
    for (name, value) in HEADERS {
        request = request.header(name, value);
    }
    if let Some(token) = token {
        request = request.bearer_auth(token).header("Origin", WEB_ORIGIN).header("Referer", format!("{WEB_ORIGIN}/"));
    }
    request.send().await.map_err(|e| AppleError(format!("Apple Music injoignable : {}", e.without_url())))
}

/// Jeton cherché dans la page (les anciennes versions le mettaient dans une balise `<meta>`, lisible telle quelle), sinon dans les scripts
/// du lecteur web (« index » d'abord, puis leurs imports).
async fn web_token(http: &reqwest::Client, page: &str) -> Option<String> {
    if let Some(token) = TOKEN.find(page) {
        return Some(token.as_str().to_owned());
    }
    let absolute = |src: &str| -> Option<String> {
        if src.starts_with("http") {
            return src.starts_with(&format!("{WEB_ORIGIN}/")).then(|| src.to_owned());
        }
        let path = if src.starts_with('/') { src.to_owned() } else { format!("/{src}") };
        path.contains("/assets/").then(|| format!("{WEB_ORIGIN}{path}"))
    };
    let mut first: Vec<String> = SCRIPT_SRC.captures_iter(page).filter_map(|m| absolute(&m[1])).collect();
    first.sort_by_key(|u| !u.rsplit('/').next().unwrap_or("").contains("index"));
    let mut queue: VecDeque<String> = first.into();
    let mut seen = HashSet::new();
    while seen.len() < MAX_SCRIPTS_SCANNED {
        let Some(url) = queue.pop_front() else { break };
        if !seen.insert(url.clone()) {
            continue;
        }
        let Ok(resp) = get(http, &url, None).await else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(script) = resp.text().await else { continue };
        if let Some(token) = TOKEN.find(&script) {
            return Some(token.as_str().to_owned());
        }
        for m in SCRIPT_IMPORT.captures_iter(&script) {
            let reference = if m[1].starts_with("assets/") { m[1].to_owned() } else { format!("assets/{}", &m[1]) };
            if let Some(next) = absolute(&reference).filter(|u| !seen.contains(u)) {
                queue.push_back(next);
            }
        }
    }
    None
}

// shortcut: le jeton est relu à chaque import (Python le garde 12 h) ; à mettre en cache si les imports deviennent fréquents.
async fn web_api_tracks(http: &reqwest::Client, url: &str, page: &str) -> Result<Vec<TrackInfo>, AppleError> {
    let fail = |m: &str| AppleError(m.to_owned());
    let (Some(id), Some(storefront)) = (PLAYLIST_ID.captures(url), STOREFRONT.captures(url)) else { return Err(fail("identifiant de playlist absent du lien")) };
    let token = web_token(http, page).await.ok_or_else(|| fail("jeton du lecteur web introuvable"))?;
    let mut next = Some(format!("{MEDIA_API}/v1/catalog/{}/playlists/{}/tracks?limit=100", &storefront[1], &id[1]));
    let mut tracks = Vec::new();
    while let Some(current) = next.take().filter(|_| tracks.len() < PLAYLIST_MAX_TRACKS) {
        let resp = get(http, &current, Some(&token)).await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(AppleError(format!("HTTP {}", status.as_u16())));
        }
        let data: Value = resp.json().await.map_err(|e| AppleError(e.without_url().to_string()))?;
        let items = data["data"].as_array().cloned().unwrap_or_default();
        tracks.extend(items.iter().filter_map(track_from_media_api));
        // La suite est un chemin de la même API : le jeton ne part jamais ailleurs.
        if let Some(following) = text(&data["next"]).filter(|f| !items.is_empty() && f.starts_with('/')) {
            let limit = if following.contains("limit=") { String::new() } else { format!("{}limit=100", if following.contains('?') { '&' } else { '?' }) };
            next = Some(format!("{MEDIA_API}{following}{limit}"));
        }
    }
    tracks.truncate(PLAYLIST_MAX_TRACKS);
    Ok(tracks)
}

/// Playlist publique Apple Music, depuis l'adresse de sa page.
pub async fn playlist(apple: &Apple, url: &str) -> Result<ExternalPlaylist, AppleError> {
    let http = apple.http();
    let resp = get(http, url, None).await?;
    match resp.status().as_u16() {
        404 => return Err(AppleError("Playlist Apple Music introuvable (privée ou supprimée ?)".into())),
        s if s >= 400 => return Err(AppleError(format!("Apple Music : HTTP {s}"))),
        _ => {}
    }
    let page = resp.text().await.map_err(|e| AppleError(format!("Apple Music injoignable : {}", e.without_url())))?;
    let (mut playlist, ids) = parse_page(&page);
    let full = web_api_tracks(http, url, &page).await.unwrap_or_else(|e| {
        tracing::warn!("Playlist Apple Music via l'API du lecteur web impossible ({e}) : page seule");
        if playlist.tracks.len() >= PAGE_LIMIT {
            playlist.note = Some(format!("Apple Music n'a donné que les {} premiers titres ({e}).", playlist.tracks.len()));
        }
        Vec::new()
    });
    if full.len() >= playlist.tracks.len() {
        playlist.tracks = full;
    }
    if playlist.tracks.is_empty() && !ids.is_empty() {
        let country = STOREFRONT.captures(url).map_or_else(|| "fr".to_owned(), |m| m[1].to_owned());
        playlist.tracks = apple.lookup_tracks(&ids, &country).await?;
    }
    if playlist.tracks.is_empty() {
        return Err(AppleError("Aucun morceau lisible sur cette page Apple Music (playlist privée ? Partage-la en public depuis Musique).".into()));
    }
    Ok(playlist)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_de_playlist() {
        let page = r#"<head><meta property="og:title" content="Mix d&#39;été - Playlist - Apple Music"><meta property="og:image" content="https://x/i.jpg"></head>
            <script type="application/json" id="serialized-server-data">[{"sections":[{"itemKind":"trackLockup","items":[
              {"title":"Layla","subtitleLinks":[{"title":"PNL"}],"tertiaryLinks":[{"title":"Deux frères"}],"duration":201500,
               "contentDescriptor":{"identifiers":{"storeAdamID":"123456"}},"artwork":{"dictionary":{"url":"https://a/{w}x{h}{c}.{f}"}}},
              {"title":"Sans artiste"}]}]}]</script>"#;
        let (playlist, ids) = parse_page(page);
        assert_eq!((playlist.name.as_str(), playlist.cover_url.as_deref(), ids.len()), ("Mix d'été", Some("https://x/i.jpg"), 0));
        let t = &playlist.tracks[0];
        assert_eq!((playlist.tracks.len(), t.source_id.as_str(), t.artist.as_str(), t.album.as_deref(), t.duration_seconds), (1, "123456", "PNL", Some("Deux frères"), Some(201)));
        assert_eq!(t.cover_url.as_deref(), Some("https://a/1000x1000bb.jpg"));
        // La pochette carrée de l'en-tête passe avant la bannière.
        let header = r#"<script id="serialized-server-data">[{"itemKind":"containerDetailHeaderLockup","items":[{"artwork":{"dictionary":{"url":"https://a/{w}x{h}bb.{f}"}}}]}]</script>"#;
        assert_eq!(parse_page(&format!("{page}{header}")).0.cover_url.as_deref(), Some("https://a/1000x1000bb.jpg"));
        // Page sans lignes lisibles : les identifiants cités.
        assert_eq!(parse_page(r#"<script type="application/ld+json">{"@type":"MusicRecording","url":"https://music.apple.com/fr/song/x/987654"}</script>"#).1, ["987654"]);
    }
}
