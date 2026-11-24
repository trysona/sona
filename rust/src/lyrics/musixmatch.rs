//! Paroles via Musixmatch (`app/providers/musixmatch.py`) : mot par mot (richsync), sinon ligne par ligne, sinon texte brut. Sans jeton
//! valide, la source se met en veille 30 minutes après le premier refus.

use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use regex::Regex;
use serde_json::Value;

use super::model::{Line, Lyrics, Word};

const API_BASE: &str = "https://apic-desktop.musixmatch.com/ws/1.1";
const APP_ID: &str = "web-desktop-app-v1.0";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Musixmatch/3.14.0 Chrome/120.0 Electron/28.0 Safari/537.36";
/// Jeton refusé ou factice : on ne réessaie pas avant ce délai.
const COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// Mention ajoutée par Musixmatch au bas des paroles brutes gratuites.
static TRAILER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\n*\*{3,}.*$").unwrap());

fn valid_token(token: Option<&str>) -> bool {
    token.is_some_and(|t| !t.is_empty() && !t.chars().all(|c| c == '0'))
}

fn f(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn truthy_f(v: Option<&Value>) -> Option<f64> {
    v.and_then(f).filter(|x| *x != 0.0)
}

/// richsync : `[{"ts": 12.3, "te": 15.0, "l": [{"c": "Hello", "o": 0}, …], "x": "Hello world"}]` → lignes, chaque mot à `ts + o`.
/// `None` : forme inattendue (Python lève une exception, la source retombe sur les sous-titres).
pub fn parse_richsync(body: &str) -> Option<Vec<Line>> {
    let data: Value = serde_json::from_str(body).ok()?;
    let mut lines = Vec::new();
    for raw in data.as_array()? {
        let start = f(raw.get("ts")?)?;
        let end = truthy_f(raw.get("te")).unwrap_or(start);
        let mut words: Vec<Word> = Vec::new();
        for chunk in raw.get("l").and_then(Value::as_array).into_iter().flatten().filter(|c| c.get("c").is_some_and(|v| !v.is_null() && v.as_str() != Some(""))) {
            let text = match chunk.get("c")? {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let begin = start + truthy_f(chunk.get("o")).unwrap_or(0.0);
            if text.trim().is_empty() {
                // Espace entre deux mots : on le recolle au mot d'avant.
                if let Some(last) = words.last_mut() {
                    last.text.push_str(&text);
                }
                continue;
            }
            words.push(Word { time: begin, text, end: None });
        }
        let n = words.len();
        let times: Vec<f64> = words.iter().map(|w| w.time).collect();
        for (i, w) in words.iter_mut().enumerate() {
            w.end = Some(if i + 1 < n { times[i + 1] } else { end });
        }
        let text = match raw.get("x").and_then(Value::as_str).filter(|x| !x.is_empty()) {
            Some(x) => x.trim().to_owned(),
            None => words.iter().map(|w| w.text.as_str()).collect::<String>().trim().to_owned(),
        };
        if !text.is_empty() {
            lines.push(Line { time: Some(start), text, words: if words.is_empty() { None } else { Some(words) }, end: Some(end) });
        }
    }
    Some(lines)
}

/// Sous-titres (une ligne horodatée par vers) : `[{"text": "…", "time": {"total": 12.3}}]`.
pub fn parse_subtitles(body: &str) -> Option<Vec<Line>> {
    let data: Value = serde_json::from_str(body).ok()?;
    let mut lines = Vec::new();
    for raw in data.as_array()? {
        let time = f(raw.get("time")?.get("total")?)?;
        let text = raw.get("text").and_then(Value::as_str).unwrap_or("").trim().to_owned();
        if !text.is_empty() {
            lines.push(Line { time: Some(time), text, words: None, end: None });
        }
    }
    Some(lines)
}

/// Morceau reconnu par Musixmatch : ses métadonnées (pour vérifier la correspondance).
#[derive(Clone, Debug)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub language: Option<String>,
}

pub struct Musixmatch {
    http: reqwest::Client,
    base: String,
    configured: Option<String>,
    token: Mutex<Option<String>>,
    sleep_until: Mutex<Option<Instant>>,
}

impl Musixmatch {
    pub fn new(token: Option<&str>, base: Option<&str>) -> Self {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::COOKIE, "AWSELB=0; AWSELBCORS=0".parse().unwrap());
        let http = reqwest::Client::builder().timeout(Duration::from_secs(8)).user_agent(USER_AGENT).default_headers(headers).build().expect("client Musixmatch");
        let token = token.map(str::to_owned);
        Musixmatch { http, base: base.unwrap_or(API_BASE).trim_end_matches('/').to_owned(), token: Mutex::new(token.clone().filter(|t| valid_token(Some(t)))), configured: token, sleep_until: Mutex::new(None) }
    }

    fn available(&self) -> bool {
        self.sleep_until.lock().unwrap().is_none_or(|t| Instant::now() >= t)
    }

    fn pause(&self, why: &str) {
        tracing::info!("Musixmatch en veille {} min : {why}", COOLDOWN.as_secs() / 60);
        *self.sleep_until.lock().unwrap() = Some(Instant::now() + COOLDOWN);
        if !valid_token(self.configured.as_deref()) {
            *self.token.lock().unwrap() = None;
        }
    }

    async fn call(&self, method: &str, params: &[(&str, String)]) -> Result<Value, String> {
        let resp = self
            .http
            .get(format!("{}/{method}", self.base))
            .query(&[("app_id", APP_ID), ("format", "json")])
            .query(params)
            .send()
            .await
            .map_err(|e| format!("Musixmatch injoignable : {}", e.without_url()))?;
        if resp.status().as_u16() != 200 {
            return Err(format!("Musixmatch a répondu {}", resp.status().as_u16()));
        }
        let body: Value = resp.json().await.map_err(|_| "Réponse Musixmatch illisible".to_owned())?;
        let message = body.get("message").cloned().ok_or_else(|| "Réponse Musixmatch illisible".to_owned())?;
        let status = message.pointer("/header/status_code").and_then(Value::as_i64);
        if matches!(status, Some(401 | 402)) {
            self.pause(&format!("jeton refusé ({})", status.unwrap_or(0)));
            return Err("Jeton Musixmatch refusé".into());
        }
        Ok(message)
    }

    async fn ensure_token(&self) -> Result<String, String> {
        if let Some(t) = self.token.lock().unwrap().clone() {
            return Ok(t);
        }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let message = self.call("token.get", &[("user_language", "fr".into()), ("t", ms.to_string())]).await?;
        let token = message.pointer("/body/user_token").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned);
        if !valid_token(token.as_deref()) {
            self.pause("jeton anonyme factice");
            return Err("Musixmatch ne donne pas de jeton (MUSIXMATCH_TOKEN absent)".into());
        }
        let token = token.unwrap_or_default();
        *self.token.lock().unwrap() = Some(token.clone());
        Ok(token)
    }

    /// Morceau reconnu et ses meilleures paroles. `None` : rien de connu.
    pub async fn find(&self, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> Result<Option<(Meta, Lyrics)>, String> {
        if !self.available() {
            return Ok(None);
        }
        let token = self.ensure_token().await?;
        let mut params = vec![("namespace", "lyrics_richsynched".to_owned()), ("subtitle_format", "mxm".into()), ("q_track", title.to_owned()), ("q_artist", artist.to_owned()), ("q_artists", artist.to_owned()), ("usertoken", token.clone())];
        if let Some(a) = album.filter(|a| !a.is_empty()) {
            params.push(("q_album", a.to_owned()));
        }
        if let Some(d) = duration.filter(|d| *d != 0) {
            params.push(("q_duration", d.to_string()));
            params.push(("f_subtitle_length", d.to_string()));
        }
        let params_ref: Vec<(&str, String)> = params.iter().map(|(k, v)| (*k, v.clone())).collect();
        let message = self.call("macro.subtitles.get", &params_ref).await?;
        let calls = message.pointer("/body/macro_calls").cloned().unwrap_or(Value::Null);
        let call_body = |name: &str| -> Value {
            let body = calls.get(name).and_then(|c| c.pointer("/message/body"));
            match body {
                Some(b) if b.is_object() => b.clone(),
                _ => Value::Null,
            }
        };
        let track = call_body("matcher.track.get").get("track").cloned().filter(Value::is_object);
        let Some(track) = track.filter(|t| t.get("track_id").is_some_and(|v| !v.is_null() && v.as_i64() != Some(0) && v.as_str() != Some(""))) else { return Ok(None) };
        let s = |k: &str| track.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let mut meta = Meta {
            title: s("track_name"),
            artist: s("artist_name"),
            album: Some(s("album_name")).filter(|a| !a.is_empty()),
            duration: truthy_f(track.get("track_length")),
            language: None,
        };
        let truthy = |k: &str| track.get(k).is_some_and(|v| v.as_bool().unwrap_or_else(|| v.as_i64().is_some_and(|n| n != 0)));
        if truthy("instrumental") {
            return Ok(Some((meta, Lyrics { instrumental: true, ..Default::default() })));
        }
        let lyrics_body = call_body("track.lyrics.get").get("lyrics").cloned().unwrap_or(Value::Null);
        let language = lyrics_body.get("lyrics_language").and_then(Value::as_str).filter(|l| !l.is_empty()).map(str::to_owned);

        let mut lines: Vec<Line> = Vec::new();
        if truthy("has_richsync") {
            let track_id = track.get("track_id").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default();
            // Richsync illisible ou en erreur : on retombe sur les sous-titres.
            if let Ok(rich) = self.call("track.richsync.get", &[("track_id", track_id), ("usertoken", token.clone())]).await {
                if let Some(body) = rich.pointer("/body/richsync/richsync_body").and_then(Value::as_str).filter(|b| !b.is_empty()) {
                    lines = parse_richsync(body).unwrap_or_default();
                }
            }
        }
        if lines.is_empty() {
            let sub_body = call_body("track.subtitles.get").get("subtitle_list").and_then(Value::as_array).and_then(|l| l.first()).and_then(|s| s.pointer("/subtitle/subtitle_body")).and_then(Value::as_str).filter(|b| !b.is_empty()).map(str::to_owned);
            lines = sub_body.and_then(|b| parse_subtitles(&b)).unwrap_or_default();
        }
        if !lines.is_empty() {
            meta.language = language;
            return Ok(Some((meta, Lyrics { synced: true, lines, ..Default::default() })));
        }
        let raw_plain = lyrics_body.get("lyrics_body").and_then(Value::as_str).unwrap_or("");
        let plain = TRAILER.replace(raw_plain, "").trim().to_owned();
        if !plain.is_empty() {
            meta.language = language;
            return Ok(Some((meta, Lyrics { lines: plain.lines().map(|t| Line::plain(t.trim())).collect(), ..Default::default() })));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn richsync_et_sous_titres() {
        let body = r#"[{"ts": 1.0, "te": 3.0, "l": [{"c": "Hello", "o": 0}, {"c": " ", "o": 0.4}, {"c": "world", "o": 0.5}], "x": "Hello world"}, {"ts": 4, "l": [], "x": ""}]"#;
        let lines = parse_richsync(body).unwrap();
        assert_eq!(lines.len(), 1);
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!((words[0].text.as_str(), words[0].end), ("Hello ", Some(1.5)));
        assert_eq!((words[1].time, words[1].end), (1.5, Some(3.0)));
        let subs = parse_subtitles(r#"[{"text": " a ", "time": {"total": 2.5}}, {"text": "", "time": {"total": 3}}]"#).unwrap();
        assert_eq!(subs.len(), 1);
        assert!(parse_richsync("pas du json").is_none());
        assert!(!valid_token(Some("0000")) && valid_token(Some("abc")));
    }
}
