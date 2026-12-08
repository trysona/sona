//! « Écoute ensemble » : mêmes règles que la page web. L'hôte publie ce qu'il joue, les invités le suivent
//! (même titre, même seconde). Le chat, les réactions et la modération restent sur le site.

use std::time::Instant;

use serde::Deserialize;

use crate::api::Track;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Snapshot {
    pub code: String,
    pub is_host: bool,
    pub host_name: Option<String>,
    pub members: Vec<Member>,
    pub track: Option<Track>,
    pub paused: bool,
    pub position: f64,
    pub queue: Vec<Proposal>,
    pub commands: Vec<Order>,
    pub skip: Skip,
    pub version: u64,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Member {
    pub name: String,
    pub is_host: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Proposal {
    pub id: u64,
    pub track: Track,
    pub by: String,
}

/// La commande d'un invité, que seul l'hôte exécute.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Order {
    pub id: u64,
    pub action: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Skip {
    pub votes: u32,
    pub needed: u32,
}

/// Ce que l'hôte a dit en dernier au serveur.
pub struct Sent {
    pub key: String,
    pub paused: bool,
    pub position: f64,
    pub at: Instant,
}

pub struct Live {
    pub snap: Snapshot,
    pub fetched: Instant,
    pub sent: Option<Sent>,
    pub last_order: u64,
    /// Le titre déjà passé par vote, et celui pendant lequel une proposition a été prise.
    pub skipped: String,
    pub taken: String,
}

impl Live {
    pub fn new(snap: Snapshot) -> Self {
        // Les commandes déjà en attente à l'arrivée ne sont pas rejouées.
        let last_order = snap.commands.iter().map(|c| c.id).max().unwrap_or(0);
        Live { snap, fetched: Instant::now(), sent: None, last_order, skipped: String::new(), taken: String::new() }
    }

    pub fn update(&mut self, snap: Snapshot) {
        // Une réponse partie avant la dernière reçue ne fait pas reculer la session.
        if snap.version < self.snap.version {
            return;
        }
        if snap.is_host != self.snap.is_host {
            self.sent = None;
        }
        self.snap = snap;
        self.fetched = Instant::now();
    }
}

#[derive(Debug, PartialEq)]
pub enum Follow {
    Nothing,
    Load(Box<Track>, f64),
    Pause,
    Resume,
    Seek(f64),
}

/// Ce qu'un invité doit faire. `since` : secondes depuis la réception de l'état.
pub fn follow(snap: &Snapshot, since: f64, current: &str, position: f64, duration: f64, playing: bool) -> Follow {
    let Some(track) = &snap.track else { return Follow::Nothing };
    let target = snap.position + if snap.paused { 0.0 } else { since };
    if track.key() != current {
        return Follow::Load(Box::new(track.clone()), target);
    }
    // Encore en chargement : on attend.
    if duration <= 0.0 {
        return Follow::Nothing;
    }
    if snap.paused && playing {
        Follow::Pause
    } else if (position - target).abs() > 2.0 && target < duration - 1.0 {
        Follow::Seek(target)
    } else if !snap.paused && !playing && target < duration - 1.0 {
        Follow::Resume
    } else {
        Follow::Nothing
    }
}

/// L'hôte reparle quand le titre ou la pause changent, ou après un saut.
pub fn must_publish(sent: Option<&Sent>, key: &str, paused: bool, position: f64, now: Instant) -> bool {
    let Some(sent) = sent else { return true };
    let expected = sent.position + if sent.paused { 0.0 } else { now.duration_since(sent.at).as_secs_f64() };
    sent.key != key || sent.paused != paused || (expected - position).abs() > 1.5
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn snap(paused: bool) -> Snapshot {
        serde_json::from_value(serde_json::json!({ "code": "ABC", "track": { "source": "d", "source_id": "1" }, "paused": paused, "position": 30.0, "host_name": null })).unwrap()
    }

    #[test]
    fn invite_suit_l_hote() {
        assert!(matches!(follow(&snap(false), 2.0, "d:9", 0.0, 0.0, false), Follow::Load(_, p) if p == 32.0));
        assert_eq!(follow(&snap(false), 0.0, "d:1", 0.0, 0.0, false), Follow::Nothing);
        assert_eq!(follow(&snap(true), 5.0, "d:1", 30.0, 200.0, true), Follow::Pause);
        assert_eq!(follow(&snap(false), 10.0, "d:1", 20.0, 200.0, true), Follow::Seek(40.0));
        assert_eq!(follow(&snap(false), 0.0, "d:1", 30.5, 200.0, false), Follow::Resume);
        assert_eq!(follow(&snap(false), 0.0, "d:1", 30.5, 200.0, true), Follow::Nothing);
    }

    #[test]
    fn hote_ne_reparle_que_si_ca_change() {
        let at = Instant::now();
        let sent = Sent { key: "d:1".into(), paused: false, position: 10.0, at };
        let later = at + Duration::from_secs(5);
        assert!(!must_publish(Some(&sent), "d:1", false, 15.2, later));
        assert!(must_publish(Some(&sent), "d:1", false, 60.0, later));
        assert!(must_publish(Some(&sent), "d:1", true, 15.0, later));
        assert!(must_publish(Some(&sent), "d:2", false, 15.0, later));
        assert!(must_publish(None, "d:1", false, 0.0, at));
    }
}
