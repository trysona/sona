//! Paroles via NetEase (`app/providers/netease.py`) : mot par mot (yrc) pour beaucoup de titres internationaux, sinon LRC.

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::Value;

use super::model::{Line, Lyrics, Word, parse_lrc};

const API_BASE: &str = "https://music.163.com/api";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const SEARCH_LIMIT: usize = 8;

static YRC_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[(\d+),(\d+)\](.*)$").unwrap());
static YRC_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((\d+),(\d+),\d+\)").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
/// Crédits glissés dans les paroles : « 作词 : X », « 吉他：Y », « Written by：Z »…
static CREDIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:[\x{3400}-\x{9FFF}\s/&]{1,12}|(?:written|composed|produced|lyrics|lyricist|music|composer|producer|arranged|arranger|mixed|mastered|recorded|vocals?|guitar|bass|drums|keyboards?)(?:\s+by)?)\s*[:：]",
    )
    .unwrap()
});
const NO_LYRICS: &str = "暂无歌词";
const INSTRUMENTAL: [&str; 2] = ["纯音乐，请欣赏", "纯音乐, 请欣赏"];

#[derive(Clone, Debug)]
pub struct NeteaseSong {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// secondes
    pub duration: Option<f64>,
}

/// yrc → lignes avec leurs mots horodatés (début et fin de chaque mot) ; les lignes de crédits sont ignorées.
pub fn parse_yrc(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let Some(m) = YRC_LINE.captures(raw.trim()) else { continue };
        let start = m[1].parse::<f64>().unwrap_or(0.0) / 1000.0;
        let length = m[2].parse::<f64>().unwrap_or(0.0) / 1000.0;
        let body = &m[3];
        let stamps: Vec<_> = YRC_WORD.captures_iter(body).collect();
        let mut words: Vec<Word> = Vec::new();
        for (i, w) in stamps.iter().enumerate() {
            let whole = w.get(0).unwrap();
            let end = stamps.get(i + 1).map_or(body.len(), |n| n.get(0).unwrap().start());
            let chunk = &body[whole.end()..end];
            if chunk.is_empty() {
                continue;
            }
            let begin = w[1].parse::<f64>().unwrap_or(0.0) / 1000.0;
            words.push(Word { time: begin, text: chunk.to_owned(), end: Some(begin + w[2].parse::<f64>().unwrap_or(0.0) / 1000.0) });
        }
        let joined: String = words.iter().map(|w| w.text.as_str()).collect();
        let line_text = SPACES.replace_all(&joined, " ").trim().to_owned();
        if line_text.is_empty() || CREDIT.is_match(&line_text) {
            continue;
        }
        lines.push(Line { time: Some(start), text: line_text, words: if words.is_empty() { None } else { Some(words) }, end: Some(start + length) });
    }
    lines.sort_by(|a, b| a.time.unwrap_or(0.0).total_cmp(&b.time.unwrap_or(0.0)));
    lines
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Réponse de `/song/lyric/v1` → paroles : au mot près si le yrc est là, sinon à la ligne (LRC). `None` quand NetEase n'a rien de lisible.
pub fn lyrics_from_payload(payload: &Value) -> Option<Lyrics> {
    if truthy(payload.get("nolyric")) || truthy(payload.get("uncollected")) {
        return None;
    }
    let field = |k: &str| payload.get(k).and_then(|v| v.get("lyric")).and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let yrc = field("yrc");
    if !yrc.is_empty() {
        let lines = parse_yrc(&yrc);
        if !lines.is_empty() {
            return Some(Lyrics { synced: true, lines, ..Default::default() });
        }
    }
    let lrc = field("lrc");
    if INSTRUMENTAL.iter().any(|m| lrc.contains(m)) {
        return Some(Lyrics { instrumental: true, ..Default::default() });
    }
    if lrc.is_empty() || lrc.contains(NO_LYRICS) {
        return None;
    }
    let lines: Vec<Line> = parse_lrc(&lrc).into_iter().filter(|l| !l.text.is_empty() && !CREDIT.is_match(&l.text)).collect();
    (!lines.is_empty()).then(|| Lyrics { synced: true, lines, ..Default::default() })
}

/// Titres d'une réponse de recherche : `/cloudsearch/pc` (« ar », « al », « dt ») ou l'ancien `/search/get` (« artists », « album », « duration »).
fn songs(data: &Value) -> Vec<NeteaseSong> {
    let truthy_get = |v: &Value, a: &str, b: &str| -> Value {
        for k in [a, b] {
            if truthy(v.get(k)) {
                return v[k].clone();
            }
        }
        Value::Null
    };
    data.pointer("/result/songs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|raw| {
            let artists = truthy_get(raw, "ar", "artists");
            let album = truthy_get(raw, "al", "album");
            let length = truthy_get(raw, "dt", "duration");
            let id = raw.get("id").and_then(|i| i.as_i64().or_else(|| i.as_str().and_then(|s| s.parse().ok())))?;
            let names: Vec<String> = match &artists {
                Value::Array(a) => a.iter().map(|x| x.as_object().map(|o| o.get("name").and_then(Value::as_str).unwrap_or("").to_owned())).collect::<Option<Vec<_>>>()?,
                Value::Null => Vec::new(),
                _ => return None,
            };
            Some(NeteaseSong {
                id,
                title: raw.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                artist: names.into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", "),
                album: album.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned),
                duration: length.as_f64().filter(|l| *l != 0.0).map(|l| l / 1000.0),
            })
        })
        .collect()
}

pub struct Netease {
    http: reqwest::Client,
    base: String,
}

impl Netease {
    pub fn new(base: Option<&str>) -> Self {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::REFERER, "https://music.163.com/".parse().unwrap());
        let http = reqwest::Client::builder().timeout(Duration::from_secs(8)).user_agent(USER_AGENT).default_headers(headers).build().expect("client NetEase");
        Netease { http, base: base.unwrap_or(API_BASE).trim_end_matches('/').to_owned() }
    }

    async fn get(&self, path: &str, params: &[(&str, String)], post: bool) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let req = if post { self.http.post(url).form(params) } else { self.http.get(url).query(params) };
        let resp = req.send().await.map_err(|e| format!("NetEase injoignable : {}", e.without_url()))?;
        if resp.status().as_u16() != 200 {
            return Err(format!("NetEase a répondu {}", resp.status().as_u16()));
        }
        let data: Value = resp.json().await.map_err(|_| "Réponse NetEase illisible".to_owned())?;
        if !data.is_object() {
            return Err("Réponse NetEase inattendue".into());
        }
        Ok(data)
    }

    /// `/cloudsearch/pc` rend les bons titres ; l'ancien `/search/get` renvoie souvent des chansons sans rapport : il ne sert que si l'autre est en panne.
    pub async fn search(&self, title: &str, artist: &str) -> Result<Vec<NeteaseSong>, String> {
        let query = format!("{title} {artist}");
        let first = self.get("/cloudsearch/pc", &[("s", query), ("type", "1".into()), ("limit", SEARCH_LIMIT.to_string()), ("offset", "0".into())], true).await.map(|d| songs(&d)).unwrap_or_default();
        if !first.is_empty() {
            return Ok(first);
        }
        Ok(songs(&self.get("/search/get", &[("s", format!("{artist} {title}")), ("type", "1".into()), ("limit", SEARCH_LIMIT.to_string())], false).await?))
    }

    pub async fn lyrics(&self, song_id: i64) -> Result<Option<Lyrics>, String> {
        let params = [("id", song_id.to_string()), ("cp", "false".into()), ("tv", "0".into()), ("lv", "0".into()), ("rv", "0".into()), ("kv", "0".into()), ("yv", "0".into()), ("ytv", "0".into()), ("yrv", "0".into())];
        Ok(lyrics_from_payload(&self.get("/song/lyric/v1", &params, false).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn yrc_et_credits() {
        let yrc = "[0,2000](0,500,0)Hel(500,500,0)lo (1000,1000,0)you\n[2000,1000](0,1000,0)作词 : X\n{\"t\":0}\n[3000,500](0,500,0)Bye";
        let lines = parse_yrc(yrc);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Hello you");
        assert_eq!(lines[0].words.as_ref().unwrap()[1].end, Some(1.0));
        assert_eq!(lines[1].time, Some(3.0));
        let got = lyrics_from_payload(&json!({"lrc": {"lyric": "[00:01.00]Written by: Foo\n[00:02.00]vraie ligne"}})).unwrap();
        assert_eq!(got.lines.len(), 1);
        assert!(lyrics_from_payload(&json!({"nolyric": true})).is_none());
        assert!(lyrics_from_payload(&json!({"lrc": {"lyric": "[00:00.00]纯音乐，请欣赏"}})).unwrap().instrumental);
    }
}
