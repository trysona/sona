//! Santé de la lecture : Sona sait-il encore sortir du son de YouTube ? (`app/services/stream_health.py`)
//!
//! Chaque préparation de titre (réussie ou non) est notée avec la cause de l'échec. Quand les échecs s'accumulent,
//! l'état passe à « dégradé » puis « en panne », avec la cause la plus probable et quoi faire — affichés dans l'app,
//! sur `/health` et envoyés aux admins sur Telegram. Causes : `cookies` (mur anti-robot), `ytdlp` (YouTube a changé),
//! `network` (YouTube injoignable), `other` (titre introuvable, audio non conforme… : pas une panne).

#![allow(dead_code)] // branché par le groupe lecture (étape 3b-3)

use std::{collections::VecDeque, sync::Mutex, time::SystemTime};

use serde::Serialize;

const WINDOW_SECONDS: f64 = 30.0 * 60.0;
const MAX_EVENTS: usize = 200;

#[derive(Clone)]
struct Event {
    at: f64,
    ok: bool,
    cause: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Status {
    pub state: &'static str,
    pub cause: Option<String>,
    pub cause_label: Option<&'static str>,
    pub advice: Option<&'static str>,
    pub recent_ok: usize,
    pub recent_failures: usize,
    pub last_success_seconds: Option<i64>,
}

fn advice(cause: &str) -> Option<&'static str> {
    Some(match cause {
        "cookies" => "YouTube bloque le serveur (vérification anti-robot). Renvoie des cookies YouTube frais : Réglages → Santé de la lecture → Cookies YouTube.",
        "ytdlp" => "YouTube a changé quelque chose. La mise à jour automatique de yt-dlp passe chaque nuit ; pour la lancer tout de suite : Réglages → Santé de la lecture → Mettre à jour.",
        "network" => "YouTube ne répond pas au serveur, ou le refuse. Souvent passager ; si ça dure, renouvelle les cookies YouTube.",
        _ => return None,
    })
}

fn label(cause: &str) -> Option<&'static str> {
    Some(match cause {
        "cookies" => "cookies YouTube",
        "ytdlp" => "yt-dlp dépassé",
        "network" => "YouTube injoignable",
        "other" => "titres introuvables",
        _ => return None,
    })
}

/// Cause d'un échec de téléchargement, d'après le message de yt-dlp.
pub fn classify(message: &str, bot_wall: bool) -> &'static str {
    let text = message.to_lowercase();
    let any = |keys: &[&str]| keys.iter().any(|k| text.contains(k));
    if bot_wall || any(&["sign in to confirm", "not a bot", "cookies"]) {
        "cookies"
    } else if any(&["signature", "nsig", "n challenge", "requested format is not available", "unable to extract", "player response", "js challenge", "ejs", "only images are available"]) {
        "ytdlp"
    } else if any(&["http error 403", "http error 429", "timed out", "timeout", "connection", "unreachable"]) {
        "network"
    } else {
        "other"
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

#[derive(Default)]
pub struct StreamHealth {
    events: Mutex<VecDeque<Event>>,
}

impl StreamHealth {
    pub fn record(&self, ok: bool, cause: Option<&str>) {
        self.record_at(ok, cause, now());
    }

    pub fn record_at(&self, ok: bool, cause: Option<&str>, at: f64) {
        let mut events = self.events.lock().unwrap();
        if events.len() == MAX_EVENTS {
            events.pop_front();
        }
        events.push_back(Event { at, ok, cause: if ok { None } else { Some(cause.unwrap_or("other").to_owned()) } });
    }

    pub fn status(&self) -> Status {
        self.status_at(now())
    }

    /// État sur la dernière demi-heure. Seuls les échecs « de panne » (cookies, yt-dlp, réseau) comptent.
    pub fn status_at(&self, now: f64) -> Status {
        let events = self.events.lock().unwrap();
        let recent: Vec<&Event> = events.iter().filter(|e| now - e.at <= WINDOW_SECONDS).collect();
        let outages: Vec<&&Event> = recent.iter().filter(|e| !e.ok && e.cause.as_deref() != Some("other")).collect();
        let successes = recent.iter().filter(|e| e.ok).count();
        let total = successes + outages.len();
        let ratio = if total > 0 { outages.len() as f64 / total as f64 } else { 0.0 };
        // Pas de fausse alerte sur un seul échec : il en faut plusieurs d'affilée.
        let relevant: Vec<&&Event> = recent.iter().filter(|e| e.ok || e.cause.as_deref() != Some("other")).collect();
        let last: Vec<&&&Event> = relevant.iter().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect();
        let streak = last.len() == 3 && last.iter().all(|e| !e.ok);
        let state = if outages.len() >= 3 && (ratio >= 0.6 || streak) {
            "down"
        } else if outages.len() >= 2 && ratio >= 0.3 {
            "degraded"
        } else {
            "ok"
        };
        // Cause la plus fréquente ; à égalité, la première rencontrée (comme `Counter.most_common`).
        let cause = if state != "ok" {
            let mut counts: Vec<(&str, usize)> = Vec::new();
            for e in &outages {
                let c = e.cause.as_deref().unwrap_or("other");
                match counts.iter_mut().find(|(k, _)| *k == c) {
                    Some(entry) => entry.1 += 1,
                    None => counts.push((c, 1)),
                }
            }
            counts.iter().fold(None::<(&str, usize)>, |best, c| if best.is_none_or(|b| c.1 > b.1) { Some(*c) } else { best }).map(|(c, _)| c.to_owned())
        } else {
            None
        };
        let last_ok = recent.iter().filter(|e| e.ok).map(|e| e.at).fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.max(t))));
        Status {
            state,
            cause_label: cause.as_deref().and_then(label),
            advice: cause.as_deref().and_then(advice),
            cause,
            recent_ok: successes,
            recent_failures: outages.len(),
            last_success_seconds: last_ok.map(|t| python_round(now - t)),
        }
    }
}

/// `round()` de Python : au pair le plus proche.
fn python_round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Message aux admins quand l'état change (panne, ou retour à la normale).
pub fn alert_for(previous: &str, current: &Status) -> Option<String> {
    let state = current.state;
    if state == previous {
        return None;
    }
    let (label, advice) = (current.cause_label.unwrap_or("None"), current.advice.unwrap_or("None"));
    match state {
        "down" => Some(format!("🔴 Lecture en panne sur Sona ({label}).\n\n{advice}")),
        "degraded" if previous == "ok" => Some(format!("🟠 Lecture perturbée sur Sona ({label}).\n\n{advice}")),
        "ok" if previous == "down" || previous == "degraded" => Some("✅ La lecture refonctionne normalement sur Sona.".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn identique_au_python() {
        let corpus: Value = serde_json::from_str(include_str!("../tests/fixtures/health_cases.json")).unwrap();
        for c in corpus["classify"].as_array().unwrap() {
            assert_eq!(classify(c["message"].as_str().unwrap(), c["bot_wall"].as_bool().unwrap()), c["cause"].as_str().unwrap(), "{c}");
        }
        let (mut downs, mut degraded, mut alerts) = (0, 0, 0);
        for scenario in corpus["scenarios"].as_array().unwrap() {
            let health = StreamHealth::default();
            for e in scenario["events"].as_array().unwrap() {
                health.record_at(e["ok"].as_bool().unwrap(), e["cause"].as_str(), 1_000_000.0 + e["at"].as_f64().unwrap());
            }
            let mut previous = "ok".to_owned();
            for check in scenario["checks"].as_array().unwrap() {
                let at = check["at"].as_f64().unwrap();
                let got = health.status_at(1_000_000.0 + at);
                let want = &check["status"];
                let ctx = format!("{} à {at}", scenario["name"]);
                assert_eq!(got.state, want["state"].as_str().unwrap(), "{ctx}");
                assert_eq!(got.cause.as_deref(), want["cause"].as_str(), "{ctx}");
                assert_eq!(got.cause_label, want["cause_label"].as_str(), "{ctx}");
                assert_eq!(got.advice, want["advice"].as_str(), "{ctx}");
                assert_eq!((got.recent_ok as u64, got.recent_failures as u64), (want["recent_ok"].as_u64().unwrap(), want["recent_failures"].as_u64().unwrap()), "{ctx}");
                assert_eq!(got.last_success_seconds, want["last_success_seconds"].as_i64(), "{ctx}");
                let alert = alert_for(&previous, &got);
                assert_eq!(alert.as_deref(), check["alert"].as_str(), "alerte {ctx}");
                previous = got.state.to_owned();
                downs += (got.state == "down") as usize;
                degraded += (got.state == "degraded") as usize;
                alerts += alert.is_some() as usize;
            }
        }
        assert!(downs > 3 && degraded > 1 && alerts > 3, "le corpus doit exercer les trois états ({downs}, {degraded}, {alerts})");
    }
}
