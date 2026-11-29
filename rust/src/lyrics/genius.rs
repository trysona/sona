//! Paroles via Genius (`app/providers/genius.py`) : texte brut seulement, lu dans la page du titre. Source de dernier recours : elle ne
//! passe devant les autres que si personne n'a mieux.

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::Value;

use super::model::{Line, Lyrics};

const BASE_URL: &str = "https://genius.com";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const SEARCH_LIMIT: usize = 5;

static CONTAINER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)<div[^>]*data-lyrics-container="true"[^>]*>"#).unwrap());
static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static DIV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<(/?)div\b").unwrap());
/// Mentions de structure ([Couplet 1], [Refrain: X]…) : pas des paroles.
static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[[^\]]*\]$").unwrap());
static EMBED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d*\s*Embed$").unwrap());

#[derive(Clone, Debug)]
pub struct GeniusSong {
    pub title: String,
    pub artist: String,
    pub url: String,
}

/// Contenu du `<div>` qui s'ouvre à `start`, en comptant les `<div>` imbriqués.
fn container_text(page: &str, start: usize) -> &str {
    let rest = &page[start..];
    let mut depth = 1;
    for tag in DIV.captures_iter(rest) {
        depth += if tag[1].is_empty() { 1 } else { -1 };
        if depth == 0 {
            return &rest[..tag.get(0).unwrap().start()];
        }
    }
    rest
}

pub fn parse_lyrics_page(page: &str) -> Option<Lyrics> {
    let chunks: Vec<&str> = CONTAINER.find_iter(page).map(|o| container_text(page, o.end())).collect();
    if chunks.is_empty() {
        return None;
    }
    let joined = chunks.join("\n");
    let with_breaks = BR.replace_all(&joined, "\n");
    let text = html_escape::decode_html_entities(&TAG.replace_all(&with_breaks, "")).into_owned();
    let mut lines: Vec<Option<String>> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            lines.push(None);
        } else if !SECTION.is_match(line) && !EMBED.is_match(line) {
            lines.push(Some(line.to_owned()));
        }
    }
    // Lignes vides en tête, en queue ou doublées : on les écarte ; un couplet sépare deux blocs par une ligne vide.
    let mut out: Vec<Line> = Vec::new();
    for line in lines {
        match line {
            None => {
                if out.last().is_some_and(|l| !l.text.is_empty()) {
                    out.push(Line::plain(""));
                }
            }
            Some(t) => out.push(Line::plain(&t)),
        }
    }
    while out.last().is_some_and(|l| l.text.is_empty()) {
        out.pop();
    }
    out.iter().any(|l| !l.text.is_empty()).then(|| Lyrics { lines: out, ..Default::default() })
}

pub struct Genius {
    http: reqwest::Client,
    base: String,
}

impl Genius {
    pub fn new(base: Option<&str>) -> Self {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::ACCEPT_LANGUAGE, "en,fr;q=0.8".parse().unwrap());
        let http = reqwest::Client::builder().timeout(Duration::from_secs(8)).user_agent(USER_AGENT).default_headers(headers).build().expect("client Genius");
        Genius { http, base: base.unwrap_or(BASE_URL).trim_end_matches('/').to_owned() }
    }

    async fn get(&self, path: &str, params: &[(&str, String)]) -> Result<reqwest::Response, String> {
        let resp = self.http.get(format!("{}{path}", self.base)).query(params).send().await.map_err(|e| format!("Genius injoignable : {}", e.without_url()))?;
        if resp.status().as_u16() != 200 {
            return Err(format!("Genius a répondu {}", resp.status().as_u16()));
        }
        Ok(resp)
    }

    pub async fn search(&self, title: &str, artist: &str) -> Result<Vec<GeniusSong>, String> {
        let resp = self.get("/api/search/song", &[("q", format!("{artist} {title}")), ("per_page", SEARCH_LIMIT.to_string())]).await?;
        let data: Value = resp.json().await.map_err(|_| "Réponse Genius illisible".to_owned())?;
        let mut songs = Vec::new();
        for section in data.pointer("/response/sections").and_then(Value::as_array).into_iter().flatten() {
            for hit in section.get("hits").and_then(Value::as_array).into_iter().flatten() {
                let result = hit.get("result").cloned().unwrap_or(Value::Null);
                let url = result.get("url").and_then(Value::as_str).filter(|u| !u.is_empty());
                let title = result.get("title").and_then(Value::as_str).filter(|t| !t.is_empty());
                let (Some(url), Some(title)) = (url, title) else { continue };
                let artist = result.pointer("/primary_artist/name").and_then(Value::as_str).filter(|n| !n.is_empty()).or_else(|| result.get("artist_names").and_then(Value::as_str)).unwrap_or("");
                songs.push(GeniusSong { title: title.to_owned(), artist: artist.to_owned(), url: url.to_owned() });
            }
        }
        Ok(songs)
    }

    pub async fn lyrics(&self, song: &GeniusSong) -> Result<Option<Lyrics>, String> {
        let prefix = format!("{BASE_URL}/");
        let Some(path) = song.url.strip_prefix(&prefix) else { return Ok(None) };
        let resp = self.get(&format!("/{path}"), &[]).await?;
        Ok(parse_lyrics_page(&resp.text().await.map_err(|e| e.to_string())?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_de_paroles() {
        let page = r#"<html><div data-lyrics-container="true" class="x">[Couplet 1]<br/>Ligne un<br>Ligne &amp; deux<br/><br/>[Refrain]<br/>Refrain<div>imbriqué</div>fin<br/>12 Embed</div></html>"#;
        let l = parse_lyrics_page(page).unwrap();
        let texts: Vec<&str> = l.lines.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["Ligne un", "Ligne & deux", "", "Refrainimbriquéfin"]);
        assert!(parse_lyrics_page("<html>rien</html>").is_none());
    }
}
