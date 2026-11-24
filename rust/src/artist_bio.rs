//! Biographie d'un artiste d'après Wikipédia (français) : le résumé de sa page et son lien (`app/services/artist_bio.py`).
//! Rien d'inventé : sans page de musicien, pas de biographie. Réponses gardées 24 h, « rien trouvé » compris.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use regex::Regex;
use serde_json::{Value, json};

const API_URL: &str = "https://fr.wikipedia.org/w/api.php";
const SUMMARY_URL: &str = "https://fr.wikipedia.org/api/rest_v1/page/summary/";
const CACHE_TTL: Duration = Duration::from_secs(24 * 3600);
const USER_AGENT: &str = "Sona/1.0 (bot musical prive; https://github.com/LeVraiLunatix/sona)";

/// Une page de musicien le dit dans son résumé : garde-fou contre un homonyme.
static MUSIC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(chanteu\w*|rappeu\w*|musici\w*|compositeu\w*|groupe|duo|trio|dj|producteu\w*|auteur-compositeur|interprète|album\w*|rap|musique)\b").unwrap()
});
static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Option<Value>)>>> = LazyLock::new(Default::default);
static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let mut h = reqwest::header::HeaderMap::new();
    h.insert(reqwest::header::ACCEPT, "application/json".parse().unwrap());
    reqwest::Client::builder().timeout(Duration::from_secs(8)).user_agent(USER_AGENT).default_headers(h).build().expect("client Wikipédia")
});

/// Résumé Wikipédia → `{"text", "url", "source"}` s'il s'agit d'un musicien.
pub fn pick_summary(data: &Value) -> Option<Value> {
    if !data.is_object() || data.get("type").and_then(Value::as_str) == Some("disambiguation") {
        return None;
    }
    let text = data.get("extract").and_then(Value::as_str).unwrap_or("").trim();
    let description = data.get("description").and_then(Value::as_str).unwrap_or("");
    if text.chars().count() < 40 || !MUSIC.is_match(&format!("{description} {text}")) {
        return None;
    }
    let url = data.pointer("/content_urls/desktop/page").cloned().unwrap_or(Value::Null);
    Some(json!({ "text": text, "url": url, "source": "Wikipédia" }))
}

async fn summary(title: &str) -> Result<Option<Value>, reqwest::Error> {
    let resp = HTTP.get(format!("{SUMMARY_URL}{}", crate::routes::url_encode(&title.replace(' ', "_")))).send().await?;
    if resp.status().as_u16() != 200 {
        return Ok(None);
    }
    Ok(pick_summary(&resp.json::<Value>().await?))
}

async fn lookup(name: &str) -> Result<Option<Value>, reqwest::Error> {
    if let Some(bio) = summary(name).await? {
        return Ok(Some(bio));
    }
    let resp = HTTP
        .get(API_URL)
        .query(&[("action", "query"), ("list", "search"), ("srsearch", &format!("{name} musique")), ("srlimit", "3"), ("format", "json")])
        .send()
        .await?;
    if resp.status().as_u16() != 200 {
        return Ok(None);
    }
    let found: Value = resp.json().await?;
    for hit in found.pointer("/query/search").and_then(Value::as_array).into_iter().flatten() {
        if let Some(bio) = summary(hit.get("title").and_then(Value::as_str).unwrap_or("")).await? {
            return Ok(Some(bio));
        }
    }
    Ok(None)
}

/// `None` aussi en cas de panne (alors non gardé : on réessaiera).
pub async fn get_bio(name: &str) -> Option<Value> {
    let key = name.to_lowercase();
    if let Some((until, bio)) = CACHE.lock().unwrap().get(&key) {
        if *until > Instant::now() {
            return bio.clone();
        }
    }
    match lookup(name).await {
        Ok(bio) => {
            CACHE.lock().unwrap().insert(key, (Instant::now() + CACHE_TTL, bio.clone()));
            bio
        }
        Err(e) => {
            tracing::info!("Biographie de {name} indisponible : {}", e.without_url());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_de_musicien() {
        let long = "Daft Punk est un duo de musique électronique français formé en 1993 à Paris.";
        assert_eq!(pick_summary(&json!({"extract": long, "content_urls": {"desktop": {"page": "u"}}})).unwrap()["url"], "u");
        assert!(pick_summary(&json!({"extract": "Court.", "description": "musique"})).is_none());
        assert!(pick_summary(&json!({"extract": long, "type": "disambiguation"})).is_none());
        assert!(pick_summary(&json!({"extract": "Un village de Normandie situé dans le département de la Manche, en France."})).is_none());
    }
}
