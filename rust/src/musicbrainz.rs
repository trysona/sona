//! Crédits d'un enregistrement via MusicBrainz (`app/providers/musicbrainz.py`) : compositeurs,
//! auteurs, producteurs, ingénieurs…, retrouvés par le code ISRC. MusicBrainz impose un User-Agent
//! qui identifie l'application et au plus une requête par seconde : appels espacés, réponses
//! gardées en mémoire (« rien trouvé » compris).

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;
use tokio::time::Instant;

const USER_AGENT: &str = "Sona/1.0 (bot musical prive; https://github.com/LeVraiLunatix/sona)";
const MIN_INTERVAL: Duration = Duration::from_millis(1100);
const CACHE_SIZE: usize = 512;

/// Type de relation MusicBrainz → intitulé affiché, dans l'ordre d'affichage. Le même intitulé
/// regroupe plusieurs types (« writer » = auteur-compositeur).
const ROLE_LABELS: [(&str, &str); 21] = [
    ("composer", "Compositeur"),
    ("writer", "Auteur-compositeur"),
    ("lyricist", "Parolier"),
    ("librettist", "Parolier"),
    ("arranger", "Arrangeur"),
    ("orchestrator", "Orchestrateur"),
    ("producer", "Producteur"),
    ("co-producer", "Co-producteur"),
    ("executive producer", "Producteur exécutif"),
    ("mix", "Mixage"),
    ("mixer", "Mixage"),
    ("recording", "Enregistrement"),
    ("engineer", "Ingénieur du son"),
    ("sound", "Ingénieur du son"),
    ("mastering", "Mastering"),
    ("remixer", "Remix"),
    ("vocal", "Chant"),
    ("instrument", "Instruments"),
    ("performer", "Interprète"),
    ("programming", "Programmation"),
    ("dj-mix", "Mix DJ"),
];
/// Relations de l'œuvre (la chanson), écrites et non jouées.
const WORK_ROLES: [&str; 6] = ["composer", "writer", "lyricist", "librettist", "arranger", "orchestrator"];
/// Instruments et chant : trop nombreux et peu parlants hors d'un livret.
const SKIPPED_ROLES: [&str; 3] = ["instrument", "vocal", "performer"];

#[derive(Debug)]
pub struct MusicBrainzError(pub String);

#[derive(Serialize, Clone)]
pub struct Credit {
    pub role: &'static str,
    pub names: Vec<String>,
}

/// Enregistrement (`inc=artist-rels+work-rels+work-level-rels`) → crédits par rôle, sans doublon.
pub fn parse_credits(recording: &Value) -> Vec<Credit> {
    let mut found: HashMap<&'static str, Vec<String>> = HashMap::new();
    let mut add = |rel: &Value| {
        let kind = rel.get("type").and_then(Value::as_str).unwrap_or("").to_lowercase();
        let label = ROLE_LABELS.iter().find(|(k, _)| *k == kind).map(|(_, l)| *l);
        let name = rel.get("artist").and_then(|a| a.get("name")).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        let Some(label) = label.filter(|_| !SKIPPED_ROLES.contains(&kind.as_str()) && !name.is_empty()) else { return };
        let names = found.entry(label).or_default();
        if !names.contains(&name) {
            names.push(name);
        }
    };
    for rel in recording.get("relations").and_then(Value::as_array).into_iter().flatten() {
        if rel.get("target-type").and_then(Value::as_str) == Some("artist") || rel.get("artist").is_some() {
            add(rel);
        }
        if let Some(work) = rel.get("work").filter(|w| w.is_object()) {
            for inner in work.get("relations").and_then(Value::as_array).into_iter().flatten() {
                let kind = inner.get("type").and_then(Value::as_str).unwrap_or("").to_lowercase();
                if WORK_ROLES.contains(&kind.as_str()) {
                    add(inner);
                }
            }
        }
    }
    let mut order: Vec<&'static str> = Vec::new();
    for (_, label) in ROLE_LABELS {
        if !order.contains(&label) {
            order.push(label);
        }
    }
    order.into_iter().filter_map(|role| found.remove(role).map(|names| Credit { role, names })).collect()
}

#[derive(Default)]
struct Memory {
    credits: HashMap<String, Vec<Credit>>,
    order: VecDeque<String>,
}

pub struct MusicBrainz {
    http: reqwest::Client,
    base: String,
    memory: Mutex<Memory>,
    /// Verrou et date du dernier appel : un seul appel à la fois, espacés.
    last_call: tokio::sync::Mutex<Option<Instant>>,
}

impl MusicBrainz {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).user_agent(USER_AGENT).build().expect("client MusicBrainz");
        MusicBrainz { http, base: base.trim_end_matches('/').to_owned(), memory: Mutex::default(), last_call: tokio::sync::Mutex::new(None) }
    }

    async fn get(&self, path: &str, params: &[(&str, &str)]) -> Result<Option<Value>, MusicBrainzError> {
        let mut last = self.last_call.lock().await;
        if let Some(t) = *last {
            tokio::time::sleep_until(t + MIN_INTERVAL).await;
        }
        let response = self
            .http
            .get(format!("{}{path}", self.base))
            .header("Accept", "application/json")
            .query(params)
            .query(&[("fmt", "json")])
            .send()
            .await;
        *last = Some(Instant::now());
        drop(last);
        let response = response.map_err(|e| MusicBrainzError(format!("MusicBrainz injoignable : {}", e.without_url())))?;
        let status = response.status();
        if status.as_u16() == 404 {
            return Ok(None);
        }
        if status.as_u16() >= 400 {
            return Err(MusicBrainzError(format!("MusicBrainz a répondu {}", status.as_u16())));
        }
        Ok(response.json::<Value>().await.ok().filter(Value::is_object))
    }

    /// Crédits du titre portant ce code ISRC ; liste vide si inconnu.
    pub async fn credits_by_isrc(&self, isrc: &str) -> Result<Vec<Credit>, MusicBrainzError> {
        let key = isrc.trim().to_uppercase();
        if key.is_empty() {
            return Ok(Vec::new());
        }
        {
            let mut m = self.memory.lock().unwrap();
            if let Some(hit) = m.credits.get(&key).cloned() {
                m.order.retain(|k| k != &key);
                m.order.push_back(key);
                return Ok(hit);
            }
        }
        let found = self.get(&format!("/isrc/{key}"), &[]).await?; // sans `inc` : MusicBrainz refuse `inc=recordings` sur /isrc (400)
        let first_id = found
            .as_ref()
            .and_then(|f| f.get("recordings"))
            .and_then(Value::as_array)
            .and_then(|r| r.first())
            .and_then(|r| r.get("id"))
            .and_then(Value::as_str)
            .filter(|i| !i.is_empty())
            .map(str::to_owned);
        let credits = match first_id {
            Some(id) => {
                let detail = self.get(&format!("/recording/{id}"), &[("inc", "artist-rels+work-rels+work-level-rels")]).await?;
                parse_credits(&detail.unwrap_or(Value::Null))
            }
            None => Vec::new(),
        };
        let mut m = self.memory.lock().unwrap();
        m.order.retain(|k| k != &key);
        m.order.push_back(key.clone());
        m.credits.insert(key, credits.clone());
        if m.credits.len() > CACHE_SIZE {
            if let Some(old) = m.order.pop_front() {
                m.credits.remove(&old);
            }
        }
        Ok(credits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn credits_dans_l_ordre_d_affichage() {
        let recording = json!({"relations": [
            {"type": "producer", "target-type": "artist", "artist": {"name": " Prod "}},
            {"type": "vocal", "target-type": "artist", "artist": {"name": "Chanteur"}},
            {"type": "mix", "target-type": "artist", "artist": {"name": "Mix"}},
            {"type": "mixer", "target-type": "artist", "artist": {"name": "Mix"}},
            {"type": "mixer", "target-type": "artist", "artist": {"name": "Autre"}},
            {"type": "performance", "target-type": "work", "work": {"relations": [
                {"type": "composer", "artist": {"name": "Comp"}}, {"type": "producer", "artist": {"name": "Ignoré"}},
                {"type": "writer", "artist": {"name": "Comp"}}]}},
        ]});
        let got: Vec<(String, Vec<String>)> = parse_credits(&recording).into_iter().map(|c| (c.role.to_owned(), c.names)).collect();
        assert_eq!(
            got,
            [("Compositeur", vec!["Comp"]), ("Auteur-compositeur", vec!["Comp"]), ("Producteur", vec!["Prod"]), ("Mixage", vec!["Mix", "Autre"])]
                .map(|(r, n)| (r.to_owned(), n.into_iter().map(str::to_owned).collect()))
        );
    }
}
