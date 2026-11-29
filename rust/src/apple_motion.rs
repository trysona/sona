//! Apple Music par l'API du lecteur web (jeton public embarqué dans son JavaScript, aucun compte) : pochettes d'albums et portraits
//! d'artistes animés (`app/services/apple_motion.py`), et secours pour les albums annoncés (`app/services/upcoming.py`). Réponses (y
//! compris « rien ») gardées 24 h en mémoire ; en cas de panne rien n'est mémorisé.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::Utc;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use tokio::{io::AsyncWriteExt, sync::Semaphore};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::models::{AlbumInfo, TrackInfo, release_moment};

const WEB_ORIGIN: &str = "https://music.apple.com";
const MEDIA_API: &str = "https://amp-api.music.apple.com";
const CACHE_TTL: Duration = Duration::from_secs(24 * 3600);
const TOKEN_MAX_AGE: f64 = 12.0 * 3600.0;
/// Luminance sous laquelle un logo se perd sur le fond noir (le rouge pur, 0,21, passe).
const DARK_LOGO: f64 = 0.08;
/// L'écran verrouillé affiche la boucle pleine largeur : la 664 px y était floue.
const MP4_MIN_WIDTH: u32 = 1000;
const MP4_KEEP: usize = 60;
const MP4_TIMEOUT: Duration = Duration::from_secs(90);
/// Albums complétés en parallèle pour une page d'artiste ; pochettes cherchées hors albums annoncés.
const ENRICH_CONCURRENCY: usize = 4;
pub const MAX_COVER_LOOKUPS: usize = 8;
const HEADERS: [(&str, &str); 3] = [
    ("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15"),
    ("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    ("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.8"),
];

static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"eyJ[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}").unwrap());
static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(?:src|href)=["'](/assets/index[^"']*\.js)["']"#).unwrap());
/// Suffixes d'édition ignorés pour comparer des titres d'album.
static EDITION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*[\(\[][^)\]]*[\)\]]|\s+-\s+(single|ep)\s*$").unwrap());
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[].*?[)\]]").unwrap());
static STREAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#EXT-X-STREAM-INF:([^\n]*)\n(\S+)").unwrap());
static RESOLUTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"RESOLUTION=(\d+)x\d+").unwrap());
static JPEG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.jpe?g$").unwrap());

static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Option<Value>)>>> = LazyLock::new(Default::default);
static WEB_TOKEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| reqwest::Client::builder().timeout(Duration::from_secs(15)).build().expect("client Apple Music"));
static CONVERSION: Semaphore = Semaphore::const_new(2);

fn key(text: &str) -> String {
    text.to_lowercase().nfkd().filter(|c| c.is_alphanumeric() && !is_combining_mark(*c)).collect()
}

fn album_key(title: &str) -> String {
    key(&EDITION.replace_all(title, ""))
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

async fn get_url(url: &str) -> Result<reqwest::Response, String> {
    let mut request = HTTP.get(url);
    for (name, value) in HEADERS {
        request = request.header(name, value);
    }
    request.send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())
}

/// Le jeton du lecteur web (`iss = AMPWebPlay`, pas expiré) dans un script, avec son échéance.
fn pick_token(script: &str, now: f64) -> Option<(String, f64)> {
    TOKEN.find_iter(script).find_map(|m| {
        let part = m.as_str().split('.').nth(1)?.trim_end_matches('=');
        let payload: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()?;
        let expiry = payload["exp"].as_f64()?;
        (payload["iss"] == "AMPWebPlay" && expiry > now + 300.0).then(|| (m.as_str().to_owned(), expiry))
    })
}

async fn web_token(force: bool) -> Result<String, String> {
    if !force {
        if let Some((token, until)) = WEB_TOKEN.lock().unwrap().as_ref() {
            if *until > Instant::now() {
                return Ok(token.clone());
            }
        }
    }
    let page = get_url(&format!("{WEB_ORIGIN}/fr/new")).await?.text().await.map_err(|e| e.to_string())?;
    let scripts: Vec<String> = INDEX.captures_iter(&page).map(|m| m[1].to_owned()).collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    for src in scripts {
        let Ok(resp) = get_url(&format!("{WEB_ORIGIN}{src}")).await else { continue };
        let Ok(script) = resp.text().await else { continue };
        if let Some((token, expiry)) = pick_token(&script, now) {
            let life = TOKEN_MAX_AGE.min(expiry - now - 300.0);
            *WEB_TOKEN.lock().unwrap() = Some((token.clone(), Instant::now() + Duration::from_secs_f64(life.max(0.0))));
            return Ok(token);
        }
    }
    Err("jeton du lecteur web Apple Music introuvable".into())
}

/// GET sur l'API du lecteur web ; jeton relu une fois s'il est refusé.
async fn api(path: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    for attempt in 0..2 {
        let mut request = HTTP.get(format!("{MEDIA_API}/v1/catalog/fr/{path}")).query(params).bearer_auth(web_token(attempt == 1).await?).header("Origin", WEB_ORIGIN).header("Referer", format!("{WEB_ORIGIN}/"));
        for (name, value) in HEADERS {
            request = request.header(name, value);
        }
        let resp = request.send().await.map_err(|e| e.without_url().to_string())?;
        if matches!(resp.status().as_u16(), 401 | 403) && attempt == 0 {
            continue;
        }
        return resp.error_for_status().map_err(|e| e.without_url().to_string())?.json().await.map_err(|e| e.to_string());
    }
    Err("jeton refusé".into())
}

async fn search(term: &str, kind: &str) -> Result<Vec<Value>, String> {
    let found = api("search", &[("term", term), ("types", kind), ("limit", "5")]).await?;
    Ok(list(&found["results"][kind]["data"]).to_vec())
}

async fn cached<F>(cache_key: String, fetch: F) -> Option<Value>
where
    F: Future<Output = Result<Option<Value>, String>>,
{
    if let Some((until, found)) = CACHE.lock().unwrap().get(&cache_key) {
        if *until > Instant::now() {
            return found.clone();
        }
    }
    match fetch.await {
        Ok(found) => {
            CACHE.lock().unwrap().insert(cache_key, (Instant::now() + CACHE_TTL, found.clone()));
            found
        }
        Err(e) => {
            tracing::info!("Vidéo Apple Music indisponible ({cache_key}) : {e}");
            None
        }
    }
}

fn video(v: &Value) -> Option<String> {
    v["video"].as_str().filter(|u| u.starts_with("https://")).map(str::to_owned)
}

/// Adresse du logo de l'artiste (PNG transparent), s'il en a un.
fn logo_url(artwork: &Value) -> Option<String> {
    let art = &artwork["musicContentColorLogoTrimmed"];
    let url = art["url"].as_str().filter(|u| u.starts_with("https://"))?;
    let (width, height) = (art["width"].as_f64().filter(|w| *w > 0.0)?, art["height"].as_f64().filter(|h| *h > 0.0)?);
    let tall = (1200.0 * height / width).round_ties_even().max(1.0) as u64;
    let url = url.replace("{w}", "1200").replace("{h}", &tall.to_string()).replace("{f}", "png");
    Some(JPEG.replace(&url, ".png").into_owned())
}

fn luminance(rgb: [u64; 3]) -> f64 {
    let [r, g, b] = rgb.map(|c| c as f64 / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Couleur moyenne des pixels opaques d'une image RGBA brute.
fn average(rgba: &[u8]) -> Option<[u64; 3]> {
    let (mut sum, mut count) = ([0u64; 3], 0u64);
    for p in rgba.chunks_exact(4).filter(|p| p[3] > 200) {
        for i in 0..3 {
            sum[i] += u64::from(p[i]);
        }
        count += 1;
    }
    (count > 0).then(|| sum.map(|s| s / count))
}

/// (couleur d'accent, logo sombre). Un logo sombre disparaîtrait sur le fond noir : l'app le dessine en blanc. Mesure impossible :
/// logo blanc, accent blanc. ffmpeg décode le PNG (réduit à 200 px).
async fn logo_look(url: &str, ffmpeg: &str) -> (String, bool) {
    let color = async {
        let png = get_url(url).await.ok()?.bytes().await.ok()?;
        let mut child = tokio::process::Command::new(ffmpeg)
            .args(["-v", "error", "-protocol_whitelist", "pipe", "-f", "png_pipe", "-i", "pipe:0", "-vf", "scale=200:200:force_original_aspect_ratio=decrease", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let mut stdin = child.stdin.take()?;
        tokio::spawn(async move {
            let _ = stdin.write_all(&png).await;
        });
        let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output()).await.ok()?.ok()?;
        average(&out.stdout)
    }
    .await;
    match color {
        Some(rgb) if luminance(rgb) < DARK_LOGO => ("ffffff".into(), true),
        Some([r, g, b]) => (format!("{r:02x}{g:02x}{b:02x}"), false),
        None => ("ffffff".into(), false),
    }
}

/// Portrait animé, logo, sa couleur : `{"square", "wide", "logo", "accent", "dark_logo"}`.
pub async fn artist_motion(name: &str, ffmpeg: &str) -> Option<Value> {
    cached(format!("artist:{}", key(name)), async {
        // Jamais un homonyme approximatif : mieux vaut pas de vidéo que celle d'un autre.
        let found = search(name, "artists").await?;
        let Some(id) = found.iter().find(|i| key(text(&i["attributes"]["name"])) == key(name)).and_then(|i| i["id"].as_str()) else { return Ok(None) };
        let data = api(&format!("artists/{id}"), &[("extend", "editorialVideo,editorialArtwork")]).await?;
        let attributes = &data["data"][0]["attributes"];
        let (square, wide) = (video(&attributes["editorialVideo"]["motionArtistSquare1x1"]), video(&attributes["editorialVideo"]["motionArtistWide16x9"]));
        let logo = logo_url(&attributes["editorialArtwork"]);
        let (accent, dark) = match &logo {
            Some(url) => {
                let (accent, dark) = logo_look(url, ffmpeg).await;
                (Some(accent), dark)
            }
            None => (None, false),
        };
        Ok((square.is_some() || wide.is_some() || logo.is_some()).then(|| json!({"square": square, "wide": wide, "logo": logo, "accent": accent, "dark_logo": dark})))
    })
    .await
}

/// Compilation : Apple l'attribue à un « artiste » générique, seul le titre peut alors servir.
fn various(name: &str) -> bool {
    ["Various Artists", "Multi-interprètes", "Artistes divers", "Varios artistas", "Verschiedene Interpreten"].iter().any(|v| key(v) == name)
}

/// Résultat dont le titre (édition mise à part) et l'artiste sont les bons ; avec `release_date`, un même titre sorti le même jour est
/// accepté même si l'artiste diffère (singles d'autres artistes rangés chez une franchise).
fn find_album<'a>(results: &'a [Value], title: &str, artist: &str, release_date: Option<&str>) -> Option<&'a Value> {
    let (wanted_title, wanted_artist) = (album_key(title), key(artist));
    let same_title = |i: &&Value| album_key(text(&i["attributes"]["name"])) == wanted_title;
    results
        .iter()
        .filter(same_title)
        .find(|i| {
            let theirs = key(text(&i["attributes"]["artistName"]));
            theirs.contains(&wanted_artist) || various(&theirs)
        })
        .or_else(|| {
            let day = release_date?.get(..10)?;
            results.iter().filter(same_title).find(|i| text(&i["attributes"]["releaseDate"]).get(..10) == Some(day))
        })
}

/// Pochette animée de l'album : `{"tall", "square"}`.
pub async fn album_motion(title: &str, artist: &str) -> Option<Value> {
    cached(format!("album:{}:{}", album_key(title), key(artist)), async {
        let found = search(&format!("{title} {artist}"), "albums").await?;
        let Some(id) = find_album(&found, title, artist, None).and_then(|i| i["id"].as_str()) else { return Ok(None) };
        let data = api(&format!("albums/{id}"), &[("extend", "editorialVideo")]).await?;
        let videos = &data["data"][0]["attributes"]["editorialVideo"];
        let (tall, square) = (video(&videos["motionTallVideo3x4"]), video(&videos["motionSquareVideo1x1"]));
        Ok((tall.is_some() || square.is_some()).then(|| json!({"tall": tall, "square": square})))
    })
    .await
}

fn day(v: &Value) -> Option<String> {
    v.as_str().and_then(|d| d.get(..10)).map(str::to_owned)
}

/// Fiche Apple Music d'un album, y compris annoncé : `{"cover_url", "release_date", "tracks"}`.
async fn album_preview(title: &str, artist: &str, with_tracks: bool, release_date: Option<&str>) -> Option<Value> {
    let cache_key = format!("preview:{}:{}:{}:{}", album_key(title), key(artist), u8::from(with_tracks), release_date.unwrap_or(""));
    cached(cache_key, async {
        let mut results = search(&format!("{title} {artist}"), "albums").await?;
        if find_album(&results, title, artist, release_date).is_none() && release_date.is_some() {
            // Le nom d'un autre artiste noie la recherche : on cherche le titre seul.
            results = search(title, "albums").await?;
        }
        let Some(item) = find_album(&results, title, artist, release_date) else { return Ok(None) };
        let attributes = &item["attributes"];
        let cover = attributes["artwork"]["url"]
            .as_str()
            .filter(|u| u.starts_with("https://"))
            .map(|u| u.replace("{w}", "1000").replace("{h}", "1000").replace("{c}", "bb").replace("{f}", "jpg"));
        let mut tracks = Vec::new();
        if with_tracks {
            let data = api(&format!("albums/{}", text(&item["id"])), &[("include", "tracks")]).await?;
            for song in list(&data["data"][0]["relationships"]["tracks"]["data"]) {
                let a = &song["attributes"];
                if song.get("type").is_some_and(|t| t != "songs") || text(&a["name"]).is_empty() || text(&song["id"]).is_empty() {
                    continue;
                }
                tracks.push(json!({
                    "id": song["id"], "title": a["name"], "artist": a["artistName"].as_str().filter(|n| !n.is_empty()).unwrap_or(artist),
                    "duration": a["durationInMillis"].as_i64().filter(|m| *m > 0).map(|m| m / 1000),
                    "track": a["trackNumber"], "disc": a["discNumber"], "release_date": day(&a["releaseDate"]), "isrc": a["isrc"],
                }));
            }
        }
        Ok(Some(json!({"cover_url": cover, "release_date": day(&attributes["releaseDate"]).filter(|d| d.len() == 10), "tracks": tracks})))
    })
    .await
}

pub fn is_upcoming(date: Option<&str>) -> bool {
    release_moment(date).is_some_and(|m| m > Utc::now())
}

/// Titre sans accents, « (feat. …) » ni « [from …] », pour rapprocher la liste de Deezer de celle d'Apple Music.
fn title_key(title: &str) -> String {
    let bare = BRACKETS.replace_all(title, "");
    bare.nfkd().filter(char::is_ascii).collect::<String>().to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Pochette et, pour un album annoncé, liste des titres et dates manquantes, lues sur Apple Music. Au mieux : sans réponse, rien ne change.
pub async fn enrich_album(album: &mut AlbumInfo) {
    let upcoming = is_upcoming(album.release_date.as_deref());
    let need_cover = album.cover_url.as_deref().is_none_or(str::is_empty);
    let need_tracks = album.tracks.is_empty() && upcoming;
    // Deezer date tous les titres d'un album annoncé du jour de l'album, même ceux déjà sortis en single : Apple Music corrige.
    let need_dates = !album.tracks.is_empty() && upcoming && album.tracks.iter().all(|t| t.release_date.is_none() || t.release_date == album.release_date);
    if !need_cover && !need_tracks && !need_dates {
        return;
    }
    let Some(found) = album_preview(&album.title, &album.artist, need_tracks || need_dates, album.release_date.as_deref()).await else { return };
    if need_cover {
        if let Some(cover) = found["cover_url"].as_str() {
            album.cover_url = Some(cover.to_owned());
            for t in &mut album.tracks {
                t.cover_url = t.cover_url.take().or_else(|| album.cover_url.clone());
            }
        }
    }
    if album.release_date.is_none() {
        if let Some(date) = found["release_date"].as_str() {
            album.year = album.year.take().or_else(|| date.get(..4).map(str::to_owned));
            album.release_date = Some(date.to_owned());
        }
    }
    let theirs = list(&found["tracks"]);
    if need_dates && !theirs.is_empty() {
        let limit = album.release_date.clone().unwrap_or_else(|| "9999".into());
        let mut earlier: HashMap<String, String> = HashMap::new();
        for t in theirs {
            if let Some(date) = t["release_date"].as_str().filter(|d| *d < limit.as_str()) {
                earlier.entry(title_key(text(&t["title"]))).or_insert_with(|| date.to_owned());
            }
        }
        for t in &mut album.tracks {
            if let Some(date) = earlier.get(&title_key(&t.title)) {
                t.release_date = Some(date.clone());
            }
        }
    }
    if need_tracks && !theirs.is_empty() {
        album.tracks = theirs
            .iter()
            .filter_map(|t| {
                let mut track: TrackInfo = serde_json::from_value(json!({"source": "apple", "source_id": t["id"], "title": t["title"], "artist": t["artist"]})).ok()?;
                track.album = Some(album.title.clone());
                track.year = album.year.clone();
                track.duration_seconds = t["duration"].as_i64();
                track.cover_url = album.cover_url.clone();
                track.artist_source_id = album.artist_source_id.clone();
                track.isrc = t["isrc"].as_str().map(str::to_owned);
                track.disc_number = t["disc"].as_i64();
                track.track_number = t["track"].as_i64();
                track.release_date = t["release_date"].as_str().map(str::to_owned).or_else(|| album.release_date.clone());
                Some(track)
            })
            .collect();
        album.track_count = album.track_count.filter(|n| *n != 0).or(Some(album.tracks.len() as i64));
    }
}

pub async fn enrich_albums(albums: Vec<&mut AlbumInfo>) {
    futures_util::stream::iter(albums).for_each_concurrent(ENRICH_CONCURRENCY, enrich_album).await;
}

/// Variante H.264 d'une liste HLS : la plus légère d'au moins `MP4_MIN_WIDTH` de large, à défaut la plus large.
fn pick_variant(master: &str, base: &str) -> Option<String> {
    let mut found: Vec<(u32, String)> = STREAM
        .captures_iter(master)
        .filter(|m| m[1].contains("CODECS=\"avc1"))
        .filter_map(|m| {
            let width = RESOLUTION.captures(&m[1])?[1].parse().ok()?;
            let uri = &m[2];
            Some((width, if uri.starts_with("http") { uri.to_owned() } else { format!("{}/{uri}", base.rsplit_once('/').map_or(base, |p| p.0)) }))
        })
        .collect();
    found.sort();
    let at = found.iter().position(|(w, _)| *w >= MP4_MIN_WIDTH).unwrap_or(found.len().saturating_sub(1));
    found.into_iter().nth(at).map(|(_, u)| u)
}

fn apple_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h.ends_with(".apple.com")))
}

/// iOS 26 n'accepte pour l'écran verrouillé qu'un fichier vidéo : la boucle HLS d'Apple est recopiée en MP4 (sans réencoder) et gardée.
pub async fn mp4_for(video_url: &str, folder: &Path, ffmpeg: &str) -> Option<PathBuf> {
    if !apple_url(video_url) {
        return None;
    }
    std::fs::create_dir_all(folder).ok()?;
    let name = hex::encode(Sha1::digest(format!("{video_url}|{MP4_MIN_WIDTH}").as_bytes()));
    let dest = folder.join(format!("{}.mp4", &name[..20]));
    if dest.is_file() {
        return Some(dest);
    }
    let _slot = CONVERSION.acquire().await;
    if dest.is_file() {
        return Some(dest);
    }
    let master = get_url(video_url).await.map_err(|e| tracing::info!("Liste HLS Apple illisible : {e}")).ok()?.text().await.ok()?;
    let source = pick_variant(&master, video_url).filter(|u| apple_url(u)).unwrap_or_else(|| video_url.to_owned());
    let part = dest.with_extension("part");
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "https,tls,tcp,crypto,http", "-i", &source, "-c", "copy", "-movflags", "+faststart", "-f", "mp4"])
        .arg(&part)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .kill_on_drop(true);
    let done = tokio::time::timeout(MP4_TIMEOUT, cmd.output()).await;
    if !matches!(&done, Ok(Ok(out)) if out.status.success()) || std::fs::metadata(&part).map_or(true, |m| m.len() == 0) {
        tracing::warn!("Conversion de la boucle Apple impossible");
        let _ = std::fs::remove_file(&part);
        return None;
    }
    std::fs::rename(&part, &dest).ok()?;
    // Les plus récents seulement.
    let mut files: Vec<(SystemTime, PathBuf)> =
        std::fs::read_dir(folder).ok()?.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "mp4")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old) in files.into_iter().skip(MP4_KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Some(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeton_variante_et_album() {
        let jwt = |payload: &str| format!("eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.{}.{}", URL_SAFE_NO_PAD.encode(payload), "s".repeat(24));
        let script = format!("a=\"{}\";b=\"{}\"", jwt(r#"{"iss":"autre","exp":9999999999}"#), jwt(r#"{"iss":"AMPWebPlay","exp":9999999999}"#));
        assert!(pick_token(&script, 0.0).unwrap().0 == jwt(r#"{"iss":"AMPWebPlay","exp":9999999999}"#));
        assert!(pick_token(&jwt(r#"{"iss":"AMPWebPlay","exp":100}"#), 0.0).is_none());

        let master = "#EXT-X-STREAM-INF:RESOLUTION=1440x1440,CODECS=\"avc1.64\"\nbig.m3u8\n#EXT-X-STREAM-INF:RESOLUTION=1080x1080,CODECS=\"avc1.64\"\nmid.m3u8\n#EXT-X-STREAM-INF:RESOLUTION=2000x2000,CODECS=\"hvc1\"\nno.m3u8";
        assert_eq!(pick_variant(master, "https://a.apple.com/x/m.m3u8").as_deref(), Some("https://a.apple.com/x/mid.m3u8"));
        assert!(apple_url("https://mvod.itunes.apple.com/x") && !apple_url("https://apple.com.evil.test/x") && !apple_url("http://a.apple.com/x"));

        let results = [json!({"id": "1", "attributes": {"name": "Disque (Deluxe)", "artistName": "Autre", "releaseDate": "2026-12-01"}}), json!({"id": "2", "attributes": {"name": "Disque", "artistName": "PNL & Co"}})];
        assert_eq!(find_album(&results, "Disque", "PNL", None).unwrap()["id"], "2");
        assert_eq!(find_album(&results, "Disque", "Inconnu", Some("2026-12-01")).unwrap()["id"], "1");
        assert!(find_album(&results, "Autre disque", "PNL", None).is_none());
        assert_eq!((average(&[10, 20, 30, 255, 99, 99, 99, 0]), title_key("Héros (feat. X)")), (Some([10, 20, 30]), "heros".into()));
    }
}
