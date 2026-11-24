//! Paroles via LRCLIB (https://lrclib.net) : base publique et gratuite, sans clé, qui fournit des paroles synchronisées au format LRC pour
//! une grande partie du catalogue, et au moins le texte brut pour beaucoup d'autres (`app/providers/lrclib.py`).

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Duration,
};

use serde_json::Value;
use tokio::{sync::watch, time::Instant};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::model::{Line, Lyrics, clean_title, main_artist, parse_lrc};

const API_BASE: &str = "https://lrclib.net/api";
/// LRCLIB demande un User-Agent qui identifie l'application.
const USER_AGENT: &str = "Sona/1.0 (bot musical prive; https://github.com/LeVraiLunatix/sona)";
/// Écart de durée toléré entre notre morceau et une entrée LRCLIB : au-delà, c'est probablement une autre version.
const DURATION_TOLERANCE: f64 = 3.0;
/// Écart jusqu'auquel les paroles synchronisées d'une autre version valent mieux que le texte brut.
const APPROX_TOLERANCE: f64 = 12.0;
const CACHE_SIZE: usize = 256;
/// LRCLIB saturé répond 503 « réessayez dans 1 s » : on réessaie en respectant `Retry-After` tant que la recherche a du temps devant elle.
const MAX_RETRY_WAIT: f64 = 3.0;
/// Temps total d'une recherche, réessais compris : plus long que l'attente du service, la recherche continue après sa réponse.
const LOOKUP_BUDGET: Duration = Duration::from_secs(45);

pub type Outcome = Result<Option<Lyrics>, String>;
type Key = (String, String, String, Option<i64>);

pub struct Lrclib {
    http: reqwest::Client,
    base: String,
    cache: Mutex<(HashMap<Key, Option<Lyrics>>, VecDeque<Key>)>,
    /// Une seule recherche par morceau, qui survit à l'appelant pressé et que ses réessais retrouvent.
    inflight: Mutex<HashMap<Key, watch::Receiver<Option<Outcome>>>>,
}

fn norm(text: &str) -> String {
    text.to_lowercase().nfkd().filter(|c| c.is_alphanumeric() && !is_combining_mark(*c)).collect()
}

fn num(d: &Value, key: &str) -> Option<f64> {
    d.get(key).and_then(Value::as_f64).filter(|x| *x != 0.0)
}

fn text<'a>(d: &'a Value, key: &str) -> Option<&'a str> {
    d.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn lyrics_from_json(d: &Value) -> Option<Lyrics> {
    if d.get("instrumental").is_some_and(|v| v.as_bool().unwrap_or_else(|| v.as_i64().is_some_and(|n| n != 0))) {
        return Some(Lyrics { instrumental: true, ..Default::default() });
    }
    if let Some(synced) = text(d, "syncedLyrics") {
        let lines = parse_lrc(synced);
        if !lines.is_empty() {
            return Some(Lyrics { synced: true, lines, ..Default::default() });
        }
    }
    text(d, "plainLyrics").map(|plain| Lyrics { lines: plain.lines().map(|t| Line::plain(t.trim())).collect(), ..Default::default() })
}

/// Artiste de l'entrée LRCLIB = le nôtre (l'un contient l'autre, sans casse ni accents) : garde-fou des recherches larges.
fn same_artist(d: &Value, artist: &str) -> bool {
    let (theirs, ours) = (norm(d.get("artistName").and_then(Value::as_str).unwrap_or("")), norm(artist));
    !theirs.is_empty() && !ours.is_empty() && (ours.contains(&theirs) || theirs.contains(&ours))
}

fn duration_ok(d: &Value, duration: Option<i64>) -> bool {
    match (duration, num(d, "duration")) {
        (Some(want), Some(have)) => (have - want as f64).abs() <= DURATION_TOLERANCE,
        _ => true,
    }
}

fn retry_after(resp: &reqwest::Response) -> f64 {
    resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(1.0).clamp(0.5, MAX_RETRY_WAIT)
}

/// Entrée de durée compatible, synchronisée de préférence ; à égalité, même titre, puis même album, puis durée la plus proche.
fn best(results: &[Value], duration: Option<i64>, title: Option<&str>, album: Option<&str>) -> Option<Lyrics> {
    let mut candidates: Vec<&Value> = results.iter().filter(|d| duration_ok(d, duration)).collect();
    let gap = |d: &Value| match (duration, num(d, "duration")) {
        (Some(want), Some(have)) if want != 0 => (have - want as f64).abs(),
        _ => 0.0,
    };
    let key = |d: &Value| {
        (
            text(d, "syncedLyrics").is_none(),
            text(d, "plainLyrics").is_none(),
            title.is_some_and(|t| !t.is_empty() && norm(&clean_title(d.get("trackName").and_then(Value::as_str).unwrap_or(""))) != norm(t)),
            album.is_some_and(|a| !a.is_empty() && norm(d.get("albumName").and_then(Value::as_str).unwrap_or("")) != norm(a)),
            gap(d),
        )
    };
    candidates.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        (ka.0, ka.1, ka.2, ka.3).cmp(&(kb.0, kb.1, kb.2, kb.3)).then(ka.4.total_cmp(&kb.4))
    });
    candidates.into_iter().find_map(lyrics_from_json)
}

impl Lrclib {
    pub fn new(base: Option<&str>) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).user_agent(USER_AGENT).build().expect("client LRCLIB");
        Lrclib { http, base: base.unwrap_or(API_BASE).trim_end_matches('/').to_owned(), cache: Mutex::default(), inflight: Mutex::default() }
    }

    async fn request(&self, path: &str, params: &[(&str, String)], deadline: Instant) -> Result<(u16, Value), String> {
        loop {
            let resp = self.http.get(format!("{}{path}", self.base)).query(params).send().await.map_err(|e| format!("LRCLIB injoignable : {}", e.without_url()))?;
            let status = resp.status().as_u16();
            if matches!(status, 429 | 502 | 503 | 504) {
                let wait = retry_after(&resp);
                if Instant::now() + Duration::from_secs_f64(wait) < deadline {
                    tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                    continue;
                }
            }
            if status >= 500 || status == 429 {
                return Err(format!("LRCLIB a répondu {status}"));
            }
            let body = resp.json::<Value>().await.unwrap_or(Value::Null);
            return Ok((status, body));
        }
    }

    async fn exact(&self, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, deadline: Instant) -> Result<Option<Lyrics>, String> {
        let mut params = vec![("track_name", title.to_owned()), ("artist_name", artist.to_owned())];
        if let Some(d) = duration.filter(|d| *d != 0) {
            params.push(("duration", d.to_string()));
        }
        if let Some(a) = album.filter(|a| !a.is_empty()) {
            params.push(("album_name", a.to_owned()));
        }
        let (status, body) = self.request("/get", &params, deadline).await?;
        Ok(if status == 200 && body.is_object() { lyrics_from_json(&body) } else { None })
    }

    async fn search(&self, params: &[(&str, String)], deadline: Instant) -> Result<Vec<Value>, String> {
        let (status, body) = self.request("/search", params, deadline).await?;
        if status != 200 {
            return Ok(Vec::new());
        }
        Ok(body.as_array().map(|a| a.iter().filter(|d| d.is_object()).cloned().collect()).unwrap_or_default())
    }

    /// Étapes 1 à 5 de la recherche ; les entrées vues s'accumulent dans `pool`.
    async fn steps(&self, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, cleaned: &str, lead: &str, pool: &mut Vec<Value>, deadline: Instant) -> Result<Option<Lyrics>, String> {
        // 1) Titre nettoyé et artiste principal : LRCLIB ne connaît le plus souvent ni le « (feat. X) » ni les invités.
        let results = self.search(&[("track_name", cleaned.to_owned()), ("artist_name", lead.to_owned())], deadline).await?;
        pool.extend(results.iter().cloned());
        let plain = best(&results, duration, Some(cleaned), album);
        if let Some(p) = &plain {
            if p.synced || p.instrumental {
                return Ok(plain);
            }
        }
        // 2) Correspondance exacte, qui va aussi chercher hors de la base de LRCLIB.
        if duration.is_some_and(|d| d != 0) {
            if let Some(found) = self.exact(title, artist, album, duration, deadline).await? {
                return Ok(Some(found));
            }
        }
        // 3) Même chose avec le titre nettoyé et l'artiste principal.
        if duration.is_some_and(|d| d != 0) && (cleaned, lead) != (title, artist) {
            if let Some(found) = self.exact(cleaned, lead, album, duration, deadline).await? {
                return Ok(Some(found));
            }
        }
        if plain.is_some() {
            return Ok(plain);
        }
        // 4) Recherche libre « artiste titre » : rattrape les graphies différentes.
        let free: Vec<Value> = self.search(&[("q", format!("{lead} {cleaned}"))], deadline).await?.into_iter().filter(|d| same_artist(d, lead)).collect();
        pool.extend(free.iter().cloned());
        if let Some(found) = best(&free, duration, Some(cleaned), album) {
            return Ok(Some(found));
        }
        // 5) Titre seul, artiste comparé plus largement.
        if duration.is_some_and(|d| d != 0) {
            let alone: Vec<Value> = self.search(&[("track_name", cleaned.to_owned())], deadline).await?.into_iter().filter(|d| num(d, "duration").is_some() && same_artist(d, lead)).collect();
            pool.extend(alone.iter().cloned());
            if let Some(found) = best(&alone, duration, Some(cleaned), album) {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn lookup(&self, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> Outcome {
        let deadline = Instant::now() + LOOKUP_BUDGET;
        let (cleaned, lead) = (clean_title(title), main_artist(artist));
        let mut pool: Vec<Value> = Vec::new();
        let found = self.steps(title, artist, album, duration, &cleaned, &lead, &mut pool, deadline).await?;
        if let Some(f) = &found {
            if f.synced || f.instrumental {
                return Ok(found);
            }
        }
        // Seulement du texte brut (ou rien) : les paroles synchronisées d'une autre version, de durée proche, valent mieux (« approximatives »).
        if let Some(want) = duration.filter(|d| *d != 0) {
            if pool.is_empty() {
                pool = self.search(&[("track_name", cleaned.clone()), ("artist_name", lead.clone())], deadline).await?;
            }
            let mut close: Vec<&Value> = pool
                .iter()
                .filter(|d| text(d, "syncedLyrics").is_some() && num(d, "duration").is_some() && same_artist(d, &lead) && (num(d, "duration").unwrap_or(0.0) - want as f64).abs() <= APPROX_TOLERANCE)
                .collect();
            close.sort_by(|a, b| (num(a, "duration").unwrap_or(0.0) - want as f64).abs().total_cmp(&(num(b, "duration").unwrap_or(0.0) - want as f64).abs()));
            for d in close {
                if let Some(synced) = text(d, "syncedLyrics") {
                    let lines = parse_lrc(synced);
                    if !lines.is_empty() {
                        return Ok(Some(Lyrics { synced: true, lines, approximate: true, ..Default::default() }));
                    }
                }
            }
        }
        if found.is_some() {
            return Ok(found);
        }
        // Aucune version utilisable : les paroles brutes d'une autre version restent justes, seul l'horodatage serait décalé.
        for d in &pool {
            if let Some(plain) = text(d, "plainLyrics") {
                if !d.get("instrumental").is_some_and(|v| v.as_bool().unwrap_or(false)) {
                    return Ok(Some(Lyrics { lines: plain.lines().map(|t| Line::plain(t.trim())).collect(), ..Default::default() }));
                }
            }
        }
        Ok(None)
    }

    pub async fn get_lyrics(self: &std::sync::Arc<Self>, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> Outcome {
        let key: Key = (title.to_lowercase(), artist.to_lowercase(), album.unwrap_or("").to_lowercase(), duration);
        if let Some(hit) = self.cache.lock().unwrap().0.get(&key) {
            return Ok(hit.clone());
        }
        let mut rx = {
            let mut inflight = self.inflight.lock().unwrap();
            match inflight.get(&key) {
                Some(rx) => rx.clone(),
                None => {
                    let (tx, rx) = watch::channel(None);
                    inflight.insert(key.clone(), rx.clone());
                    let (me, k) = (self.clone(), key.clone());
                    let (t, a, al) = (title.to_owned(), artist.to_owned(), album.map(str::to_owned));
                    // La recherche continue même si l'appelant abandonne (délai) : elle est dans sa propre tâche.
                    tokio::spawn(async move {
                        let outcome = me.lookup(&t, &a, al.as_deref(), duration).await;
                        me.inflight.lock().unwrap().remove(&k);
                        // Une erreur n'est pas gardée : la demande suivante cherche de nouveau.
                        if let Ok(found) = &outcome {
                            let mut cache = me.cache.lock().unwrap();
                            if cache.0.insert(k.clone(), found.clone()).is_none() {
                                cache.1.push_back(k);
                            }
                            while cache.1.len() > CACHE_SIZE {
                                if let Some(old) = cache.1.pop_front() {
                                    cache.0.remove(&old);
                                }
                            }
                        }
                        let _ = tx.send(Some(outcome));
                    });
                    rx
                }
            }
        };
        let done = rx.wait_for(|v| v.is_some()).await.map_err(|_| "recherche LRCLIB interrompue".to_owned())?;
        done.clone().unwrap_or(Ok(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn choix_dans_les_resultats() {
        let results = vec![
            json!({"trackName": "Song", "artistName": "A", "albumName": "X", "duration": 200.0, "plainLyrics": "a\nb"}),
            json!({"trackName": "Song", "artistName": "A", "albumName": "Y", "duration": 201.0, "syncedLyrics": "[00:01.00]hello", "plainLyrics": "hello"}),
            json!({"trackName": "Song", "artistName": "A", "albumName": "Y", "duration": 260.0, "syncedLyrics": "[00:01.00]loin"}),
        ];
        let b = best(&results, Some(200), Some("Song"), None).unwrap();
        assert!(b.synced && b.lines[0].text == "hello");
        let b = best(&results, None, Some("Song"), Some("X")).unwrap();
        assert!(b.synced); // la synchro prime sur l'album
        assert!(!duration_ok(&results[2], Some(200)));
        assert!(same_artist(&json!({"artistName": "Ziak & Co"}), "Ziak"));
        assert!(!same_artist(&json!({"artistName": "Autre"}), "Ziak"));
    }
}
