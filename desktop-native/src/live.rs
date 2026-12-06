//! L'état de lecture tel qu'on le dit aux autres : Sona Connect, le plugin Stream Deck, Discord.

use serde_json::{json, Value};

use crate::api::Track;
use crate::queue::Queue;
use crate::{lock, Shared};

/// Ce que le lecteur de Windows dit, relevé quatre fois par seconde.
#[derive(Clone, Copy, Default)]
pub struct Playback {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub volume: f32,
}

/// Fenêtre de file envoyée à Sona Connect : 20 titres avant celui en cours, 150 au plus.
const BEFORE: usize = 20;
const MOST: usize = 150;

/// « DESKTOP-4F2K9QH » ne dit rien à personne.
fn pick_name(custom: &str, host: &str) -> String {
    let upper = host.to_ascii_uppercase();
    let automatic = ["DESKTOP-", "LAPTOP-", "PC-", "WIN-"].iter().any(|prefix| {
        upper.strip_prefix(prefix).is_some_and(|rest| rest.len() >= 5 && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
    });
    if !custom.trim().is_empty() {
        custom.trim().chars().take(60).collect()
    } else if host.is_empty() || automatic {
        "PC Windows".into()
    } else {
        host.chars().take(40).collect()
    }
}

pub fn device_name(shared: &Shared) -> String {
    pick_name(&shared.settings.str("deviceName"), &std::env::var("COMPUTERNAME").unwrap_or_default())
}

/// Le début de la fenêtre envoyée (la commande « jouer le rang n » s'y rapporte) et l'état.
fn connect_window(queue: &Queue, now: Playback, liked: bool) -> Option<(usize, Value)> {
    queue.current()?;
    // Les pistes d'un CD ne sortent pas du PC : tant que la file en contient, rien n'est annoncé.
    if queue.tracks().iter().any(|t| t.source == crate::cd::SOURCE) {
        return None;
    }
    let start = queue.index().saturating_sub(BEFORE);
    let tracks: Vec<&Track> = queue.tracks().iter().skip(start).take(MOST).collect();
    let state = json!({
        "queue": tracks, "index": queue.index() - start, "position": now.position, "paused": !now.playing,
        "volume": now.volume, "name": null, "shuffle": queue.shuffle, "repeat": if queue.repeat { "one" } else { "off" },
        "liked": liked,
    });
    Some((start, state))
}

fn is_liked(shared: &Shared) -> bool {
    let current = lock(&shared.queue).current().cloned();
    current.is_some_and(|t| shared.is_liked(&t))
}

pub fn connect_state(shared: &Shared) -> Value {
    let liked = is_liked(shared);
    let now = *lock(&shared.playback);
    match connect_window(&lock(&shared.queue), now, liked) {
        Some((start, state)) => {
            shared.window_start.store(start, std::sync::atomic::Ordering::SeqCst);
            state
        }
        None => Value::Null,
    }
}

fn describe(queue: &Queue, now: Playback, liked: bool) -> Value {
    let Some(track) = queue.current() else {
        return json!({ "track": null, "volume": now.volume, "shuffle": queue.shuffle, "repeat": queue.repeat });
    };
    let start = queue.index().saturating_sub(15);
    let around: Vec<Value> = queue
        .tracks()
        .iter()
        .enumerate()
        .skip(start)
        .take(55)
        .map(|(i, t)| json!({ "i": i, "title": t.title, "artist": t.artist, "cover_url": t.cover_url }))
        .collect();
    let duration = if now.duration > 0.0 { now.duration } else { track.duration_seconds.unwrap_or(0) as f64 };
    json!({
        "track": track, "paused": !now.playing, "position": now.position, "duration": duration, "volume": now.volume,
        "shuffle": queue.shuffle, "repeat": queue.repeat, "liked": liked, "index": queue.index(), "queueName": "",
        "queue": around, "devices": [], "remoteDevice": null,
    })
}

/// L'état complet (Stream Deck, Discord).
pub fn snapshot(shared: &Shared) -> Value {
    let liked = is_liked(shared);
    let now = *lock(&shared.playback);
    let mut state = describe(&lock(&shared.queue), now, liked);
    state["device"] = device_name(shared).into();
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(n: usize, at: usize) -> Queue {
        let mut q = Queue::default();
        q.set((0..n).map(|i| Track { source: "d".into(), source_id: i.to_string(), ..Default::default() }).collect(), at);
        q
    }

    #[test]
    fn fenetre_envoyee_a_connect() {
        let (start, state) = connect_window(&queue(400, 100), Playback { position: 12.0, playing: true, ..Default::default() }, true).unwrap();
        assert_eq!((start, state["index"].as_u64(), state["queue"].as_array().unwrap().len()), (80, Some(20), 150));
        assert_eq!(state["queue"][20]["source_id"], "100");
        assert_eq!(state["paused"], false);
        assert!(connect_window(&Queue::default(), Playback::default(), false).is_none());
        let mut disc = queue(3, 0);
        disc.append(Track { source: "cd".into(), source_id: "x".into(), ..Default::default() });
        assert!(connect_window(&disc, Playback::default(), false).is_none());
        assert!(describe(&Queue::default(), Playback::default(), false)["track"].is_null());
    }

    #[test]
    fn nom_du_pc() {
        assert_eq!(pick_name("", "DESKTOP-4F2K9QH"), "PC Windows");
        assert_eq!(pick_name("Salon", "x"), "Salon");
        assert_eq!(pick_name("", "PC-TV"), "PC-TV");
    }
}
