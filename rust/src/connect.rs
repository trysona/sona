//! Sona Connect : un seul lecteur pour tous les appareils d'un compte, comme Spotify Connect
//! (`app/services/connect.py`). Chaque appareil se signale toutes les quelques secondes avec son état de
//! lecture et reçoit la liste des appareils, la dernière lecture du compte et les commandes qui l'attendent.
//! Gardé en mémoire seulement : un état de l'instant.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::Duration,
};

use serde_json::{Map, Value, json};
use tokio::sync::watch;

use crate::device_login::now;

/// Appareil considéré connecté.
/// L'iPhone au repos ne se signale que toutes les 20 s.
const ONLINE_SECONDS: f64 = 30.0;
/// Au-delà, une commande ou un envoi non relevé est abandonné : un appareil qui se réveille ne doit pas se mettre à jouer.
const PENDING_SECONDS: f64 = 30.0;
/// Appareil oublié.
const FORGET_SECONDS: f64 = 24.0 * 3600.0;
const MAX_QUEUE: usize = 150;
const MAX_COMMANDS: usize = 20;
pub const ACTIONS: [&str; 14] = ["play", "pause", "toggle", "next", "previous", "seek", "volume", "transfer", "shuffle", "repeat", "like", "play_index", "play_tracks", "clip"];

#[derive(Clone, Default)]
struct Device {
    id: String,
    name: String,
    kind: String,
    last_seen: f64,
    playing: bool,
    track: Option<Value>,
    volume: Option<Value>,
    position: f64,
    at: f64,
    shuffle: Option<Value>,
    repeat: Option<Value>,
    liked: Option<Value>,
    /// Hauteur d'image du clip quand c'est lui qui joue sur cet appareil (sa position est alors celle du clip).
    clip: Option<i64>,
    queue: Vec<Value>,
    index: usize,
    queue_name: String,
    /// Titre en chargement : la position n'avance pas encore.
    buffering: bool,
    /// Page fermée pendant la lecture : hors ligne tout de suite, jusqu'au prochain signal.
    gone: bool,
    /// Requêtes d'attente ouvertes : tant qu'il y en a, l'appareil écoute, même sans nouvelle récente.
    waiting: u32,
    /// Numéro de la dernière attente ouverte : une plus ancienne (téléphone sorti de veille, réseau changé) n'a plus
    /// personne au bout, elle ne doit pas emporter les commandes.
    turn: u64,
}

#[derive(Clone)]
struct Session {
    device_id: String,
    device_name: String,
    queue: Vec<Value>,
    index: usize,
    position: f64,
    paused: bool,
    at: f64,
    name: String,
    track: Value,
    buffering: bool,
}

/// « Écouter sur… » en attente : la lecture ne change d'appareil qu'une fois la cible en train de jouer ce titre.
struct Handoff {
    target: String,
    track: Value,
    at: f64,
}

struct Account {
    devices: HashMap<String, Device>,
    commands: HashMap<String, Vec<(f64, Value)>>,
    session: Option<Session>,
    handoff: Option<Handoff>,
    /// Appareils à faire taire (qui a pris la main, quand), jusqu'à ce qu'ils se disent en pause : la commande a pu se perdre.
    hushed: HashMap<String, (String, f64)>,
    /// Réveille les appareils qui attendent (voir `sync_wait`).
    wake: watch::Sender<u64>,
}

impl Default for Account {
    fn default() -> Self {
        Account { devices: HashMap::new(), commands: HashMap::new(), session: None, handoff: None, hushed: HashMap::new(), wake: watch::channel(0).0 }
    }
}

impl Account {
    fn notify(&self) {
        self.wake.send_modify(|n| *n += 1);
    }
}

/// État reçu d'un appareil (`PlaybackIn`, titres déjà normalisés en `Track`).
pub struct PlaybackState {
    pub queue: Vec<Value>,
    pub index: i64,
    pub position: f64,
    pub paused: bool,
    pub volume: Option<Value>,
    pub name: Option<String>,
    pub shuffle: Option<Value>,
    pub repeat: Option<Value>,
    pub liked: Option<Value>,
    pub clip: Option<i64>,
    pub buffering: bool,
}

/// « Écouter sur… » alors que rien n'a encore été lancé sur le compte.
#[derive(Debug, PartialEq)]
pub enum CommandError {
    Unknown,
    NothingToPlay,
}

/// Compte une attente ouverte ; rendu même si l'appareil coupe la requête en route.
struct Waiting<'a> {
    connect: &'a Connect,
    user_id: i64,
    device_id: &'a str,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.connect.with_account(self.user_id, |a, t| {
            if let Some(d) = a.devices.get_mut(self.device_id) {
                d.waiting = d.waiting.saturating_sub(1);
                d.last_seen = t;
            }
        });
    }
}

#[derive(Default)]
pub struct Connect {
    accounts: Mutex<HashMap<i64, Account>>,
    /// PC déjà inscrits dans « Appareils » par ce processus (compte, appareil, nom : un PC renommé est réécrit).
    pub autosaved: Mutex<HashSet<(i64, String, String)>>,
}

/// `round(x, n)` de Python : arrondi exact de la valeur binaire.
fn round_to(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap_or(x)
}

fn online(d: &Device, t: f64) -> bool {
    !d.gone && (d.waiting > 0 || t - d.last_seen <= ONLINE_SECONDS)
}

fn duration_of(track: Option<&Value>) -> Option<f64> {
    track.and_then(|t| t.get("duration_seconds")).and_then(Value::as_f64).filter(|d| *d != 0.0)
}

/// Position actuelle de la lecture : elle avance toute seule tant que l'appareil qui joue donne des nouvelles, puis se fige.
fn session_position(a: &Account, s: &Session, t: f64) -> f64 {
    let mut position = s.position;
    if !s.paused && !s.buffering {
        let until = a.devices.get(&s.device_id).map_or(s.at, |d| if online(d, t) { t } else { d.last_seen });
        position += (until - s.at).max(0.0);
    }
    match duration_of(Some(&s.track)) {
        Some(d) => position.min(d).max(0.0),
        None => position.max(0.0),
    }
}

fn device_position(d: &Device, t: f64) -> f64 {
    let until = if online(d, t) { t } else { d.last_seen };
    let position = d.position + if d.playing && !d.buffering { (until - d.at).max(0.0) } else { 0.0 };
    match duration_of(d.track.as_ref()) {
        Some(dur) => position.min(dur).max(0.0),
        None => position.max(0.0),
    }
}

fn device_value(d: &Device, t: f64, me: Option<&str>) -> Value {
    let on = online(d, t);
    json!({
        "id": d.id, "name": d.name, "kind": d.kind, "is_me": Some(d.id.as_str()) == me,
        "playing": d.playing && on, "track": d.track, "volume": d.volume,
        "position": round_to(device_position(d, t), 2), "online": on,
        "seen_seconds": round_to(t - d.last_seen, 1),
        "shuffle": d.shuffle, "repeat": d.repeat, "liked": d.liked, "clip": d.clip, "buffering": d.buffering,
    })
}

/// Ce qui, en changeant, doit réveiller les appareils qui attendent.
fn signature(a: &Account, t: f64) -> Value {
    let mut on: Vec<Value> = a.devices.values().filter(|d| online(d, t)).map(|d| json!([d.id, d.playing, d.buffering, d.shuffle, d.repeat, d.liked, d.clip, d.volume])).collect();
    on.sort_by_key(Value::to_string);
    match &a.session {
        None => json!([null, on]),
        Some(s) => json!([s.device_id, s.paused, s.index, s.track.get("source_id"), on]),
    }
}

fn push(a: &mut Account, device_id: &str, command: Value, t: f64) {
    let queue = a.commands.entry(device_id.to_owned()).or_default();
    queue.push((t, command));
    if queue.len() > MAX_COMMANDS {
        queue.drain(..queue.len() - MAX_COMMANDS);
    }
}

/// Commandes à remettre à cet appareil, sans celles qui ont trop attendu.
fn take_commands(a: &mut Account, device_id: &str, t: f64) -> Value {
    Value::Array(a.commands.remove(device_id).unwrap_or_default().into_iter().filter(|(at, _)| t - at <= PENDING_SECONDS).map(|(_, c)| c).collect())
}

/// Les autres appareils qui jouent se mettent en pause : un seul lecteur à la fois.
fn pause_others(a: &mut Account, t: f64, keep: &str, from: &str) {
    a.hushed.remove(keep);
    if let Some(waiting) = a.commands.get_mut(keep) {
        waiting.retain(|(_, c)| c["action"] != "pause");
    }
    let others: Vec<String> = a.devices.values().filter(|o| o.id != keep && o.playing && online(o, t)).map(|o| o.id.clone()).collect();
    for id in others {
        push(a, &id, json!({"action": "pause", "from": from}), t);
        if let Some(o) = a.devices.get_mut(&id) {
            o.playing = false;
        }
        a.hushed.insert(id, (from.to_owned(), t));
    }
}

/// Un appareil à faire taire donne des nouvelles : il joue encore, la pause lui est redonnée ; sinon c'est réglé.
fn hush(a: &mut Account, t: f64, device_id: &str, paused: bool) {
    let Some((from, at)) = a.hushed.get(device_id).cloned() else { return };
    let other_plays = session_playing(a, t) && a.session.as_ref().is_some_and(|s| s.device_id != device_id);
    if paused || t - at > PENDING_SECONDS || !other_plays {
        a.hushed.remove(device_id);
    } else if !a.commands.get(device_id).is_some_and(|q| q.iter().any(|(_, c)| c["action"] == "pause")) {
        push(a, device_id, json!({"action": "pause", "from": from}), t);
    }
}

fn session_playing(a: &Account, t: f64) -> bool {
    a.session.as_ref().is_some_and(|s| !s.paused && a.devices.get(&s.device_id).is_some_and(|d| online(d, t) && d.playing))
}

fn snapshot_of(a: &Account, device_id: Option<&str>, t: f64) -> Map<String, Value> {
    let active = a.session.as_ref().filter(|_| session_playing(a, t)).map(|s| s.device_id.clone());
    let mut devices: Vec<&Device> = a.devices.values().filter(|d| online(d, t) || Some(d.id.as_str()) == device_id).collect();
    devices.sort_by_key(|d| (Some(d.id.as_str()) != device_id, d.name.to_lowercase()));
    let session = a.session.as_ref().map(|s| {
        json!({
            "device_id": s.device_id, "device_name": s.device_name, "queue": s.queue, "index": s.index, "name": s.name,
            "track": s.track, "position": round_to(session_position(a, s, t), 2), "paused": active.is_none(),
            "age_seconds": round_to(t - s.at, 1), "buffering": active.is_some() && s.buffering,
        })
    });
    let mut out = Map::new();
    out.insert("devices".into(), Value::Array(devices.into_iter().map(|d| device_value(d, t, device_id)).collect()));
    out.insert("active_device_id".into(), json!(active));
    out.insert("session".into(), session.unwrap_or(Value::Null));
    out
}

impl Connect {
    /// Compte du jour, après oubli des appareils absents depuis plus de 24 h.
    fn with_account<R>(&self, user_id: i64, f: impl FnOnce(&mut Account, f64) -> R) -> R {
        let t = now();
        let mut all = self.accounts.lock().unwrap();
        let a = all.entry(user_id).or_default();
        let gone: Vec<String> = a.devices.values().filter(|d| t - d.last_seen > FORGET_SECONDS).map(|d| d.id.clone()).collect();
        for id in gone {
            a.devices.remove(&id);
            a.commands.remove(&id);
        }
        f(a, t)
    }

    /// Un appareil se signale. `state` : sa lecture (`None` s'il ne joue rien) ; `claim` : lecture lancée à la
    /// main sur cet appareil, les autres qui jouent se mettent en pause (un seul lecteur à la fois).
    #[cfg(test)]
    pub fn sync(&self, user_id: i64, device_id: &str, name: &str, kind: &str, state: Option<PlaybackState>, claim: bool) -> Value {
        self.with_account(user_id, |a, t| sync_in(a, t, device_id, name, kind, state, claim))
    }

    /// `sync`, puis, s'il n'y a rien de neuf, attente (au plus `wait` secondes) d'une commande ou d'un changement.
    pub async fn sync_wait(&self, user_id: i64, device_id: &str, name: &str, kind: &str, state: Option<PlaybackState>, claim: bool, wait: f64) -> Value {
        let (result, mut rx) = self.with_account(user_id, |a, t| {
            // On s'abonne après `sync_in` : ses propres changements ne doivent pas réveiller l'appareil qui les cause.
            let result = sync_in(a, t, device_id, name, kind, state, claim);
            (result, a.wake.subscribe())
        });
        let no_commands = result.get("commands").and_then(Value::as_array).is_some_and(Vec::is_empty);
        if wait <= 0.0 || !no_commands {
            return result;
        }
        let turn = self.with_account(user_id, |a, _| {
            a.devices.get_mut(device_id).map(|d| {
                d.waiting += 1;
                d.turn += 1;
                d.turn
            })
        });
        {
            let _waiting = Waiting { connect: self, user_id, device_id };
            let _ = tokio::time::timeout(Duration::from_secs_f64(wait), rx.changed()).await;
        }
        self.with_account(user_id, |a, t| {
            let mut out = snapshot_of(a, Some(device_id), t);
            let lost = a.devices.get(device_id).map(|d| d.turn) != turn;
            out.insert("commands".into(), if lost { json!([]) } else { take_commands(a, device_id, t) });
            Value::Object(out)
        })
    }

    /// La page qui jouait se ferme : sa lecture se fige ici, sans attendre qu'elle soit portée disparue.
    pub fn bye(&self, user_id: i64, device_id: &str) {
        self.with_account(user_id, |a, t| {
            let Some(position) = a.devices.get(device_id).map(|d| device_position(d, t)) else { return };
            let frozen = a.session.as_ref().filter(|s| s.device_id == device_id && !s.paused).map(|s| session_position(a, s, t));
            if let (Some(p), Some(s)) = (frozen, a.session.as_mut()) {
                (s.position, s.paused, s.at) = (p, true, t);
            }
            if let Some(d) = a.devices.get_mut(device_id) {
                (d.position, d.at, d.last_seen) = (position, t, t);
                (d.playing, d.buffering, d.gone) = (false, false, true);
            }
            a.commands.remove(device_id);
            a.notify();
        });
    }

    /// Réveille les appareils du compte qui attendent des nouvelles.
    pub fn wake(&self, user_id: i64) {
        if let Some(a) = self.accounts.lock().unwrap().get(&user_id) {
            a.notify();
        }
    }

    /// Ce qu'on sait d'un appareil du compte (vu dans les dernières 24 h).
    pub fn device_info(&self, user_id: i64, device_id: &str) -> Option<Value> {
        self.with_account(user_id, |a, t| a.devices.get(device_id).map(|d| device_value(d, t, None)))
    }

    /// File d'attente d'un appareil allumé : titre en cours et suivants.
    pub fn device_queue(&self, user_id: i64, device_id: &str) -> Option<Value> {
        self.with_account(user_id, |a, t| a.devices.get(device_id).filter(|d| online(d, t)).map(|d| json!({"index": d.index, "name": d.queue_name, "queue": d.queue})))
    }

    /// Commande envoyée à un autre appareil ; relevée à son prochain `sync`. `transfer` : « écoute sur cet
    /// appareil » — la cible reçoit la file ; les autres ne se mettent en pause que lorsqu'elle joue (`sync_in`).
    pub fn command(&self, user_id: i64, from_device: &str, target: &str, action: &str, payload: Map<String, Value>) -> Result<bool, CommandError> {
        if !ACTIONS.contains(&action) {
            return Err(CommandError::Unknown);
        }
        self.with_account(user_id, |a, t| {
            if !a.devices.get(target).is_some_and(|d| online(d, t)) {
                return Ok(false);
            }
            let sender = a.devices.get(from_device).map(|d| d.name.clone()).unwrap_or_default();
            let mut body = Map::new();
            body.insert("action".into(), json!(action));
            body.insert("from".into(), json!(sender));
            body.extend(payload);
            if action == "pause" {
                body.remove("from"); // simple pause à distance : « Lecture passée sur… » n'est que pour une reprise
            }
            if action == "transfer" {
                let Some(session) = a.session.clone() else { return Err(CommandError::NothingToPlay) };
                let position = round_to(session_position(a, &session, t), 2);
                for (k, v) in [("queue", json!(session.queue)), ("index", json!(session.index)), ("name", json!(session.name)), ("position", json!(position))] {
                    body.insert(k.into(), v);
                }
                a.handoff = Some(Handoff { target: target.to_owned(), track: session.track["source_id"].clone(), at: t });
            }
            // Une liste lancée à distance se confirme pareil : les autres s'arrêtent quand la cible joue.
            if action == "play_tracks" {
                let index = body.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(track) = body.get("queue").and_then(|q| q.get(index)).map(|t| t["source_id"].clone()) {
                    a.handoff = Some(Handoff { target: target.to_owned(), track, at: t });
                }
            }
            push(a, target, Value::Object(body), t);
            a.notify();
            Ok(true)
        })
    }
}

fn sync_in(a: &mut Account, t: f64, device_id: &str, name: &str, kind: &str, state: Option<PlaybackState>, claim: bool) -> Value {
    let before = signature(a, t);
    let mut device = a.devices.get(device_id).cloned().unwrap_or_else(|| Device { id: device_id.to_owned(), name: name.to_owned(), kind: kind.to_owned(), ..Default::default() });
    (device.name, device.kind, device.last_seen, device.gone) = (name.to_owned(), kind.to_owned(), t, false);
    let mut moved = false;
    match state.filter(|s| !s.queue.is_empty()) {
        Some(s) => {
            let queue: Vec<Value> = s.queue.into_iter().take(MAX_QUEUE).collect();
            let index = s.index.max(0).min(queue.len() as i64 - 1) as usize;
            let buffering = !s.paused && s.buffering;
            (device.playing, device.buffering) = (!s.paused, buffering);
            device.track = Some(queue[index].clone());
            device.volume = s.volume;
            (device.position, device.at) = (s.position, t);
            (device.shuffle, device.repeat, device.liked, device.clip) = (s.shuffle, s.repeat, s.liked, s.clip);
            device.queue = queue.clone();
            device.index = index;
            device.queue_name = s.name.clone().unwrap_or_default();
            // Un envoi n'est confirmé que quand le son sort : la source ne se tait pas pendant le chargement.
            let confirmed = !s.paused && !buffering && a.handoff.as_ref().is_some_and(|h| h.target == device_id && t - h.at <= PENDING_SECONDS && h.track == queue[index]["source_id"]);
            let claim = !s.paused && (claim || confirmed);
            if claim {
                a.handoff = None;
            }
            // Un CD n'existe que sur cet appareil : il se pilote à distance, mais ne se reprend pas ailleurs.
            let cd = queue[index]["source"] == "cd";
            moved = a.session.as_ref().is_some_and(|c| c.device_id == device_id && (session_position(a, c, t) - s.position).abs() > 1.5);
            // La session suit l'appareil qui joue. Elle ne passe d'un appareil à l'autre que sur une lecture réclamée, ou si
            // le précédent ne joue plus : sinon deux appareils qui jouent se la reprennent sans fin.
            let mine = a.session.as_ref().is_none_or(|c| c.device_id == device_id);
            if cd {
                let frozen = a.session.as_ref().filter(|c| c.device_id == device_id && !c.paused).map(|c| session_position(a, c, t));
                if let (Some(position), Some(c)) = (frozen, a.session.as_mut()) {
                    (c.position, c.paused, c.at) = (position, true, t);
                }
            } else if mine || (!s.paused && (claim || !session_playing(a, t))) {
                a.session = Some(Session { device_id: device_id.to_owned(), device_name: name.to_owned(), queue: queue.clone(), index, position: s.position, paused: s.paused, at: t, name: s.name.unwrap_or_default(), track: queue[index].clone(), buffering });
            }
            a.devices.insert(device_id.to_owned(), device);
            if claim {
                pause_others(a, t, device_id, name);
            } else {
                hush(a, t, device_id, s.paused);
            }
        }
        None => {
            (device.playing, device.buffering) = (false, false);
            a.hushed.remove(device_id);
            device.track = None;
            device.queue = Vec::new();
            device.index = 0;
            a.devices.insert(device_id.to_owned(), device);
        }
    }
    if signature(a, t) != before || moved {
        a.notify();
    }
    let commands = take_commands(a, device_id, t);
    let mut out = snapshot_of(a, Some(device_id), t);
    out.insert("commands".into(), commands);
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Value {
        json!({"source": "deezer", "source_id": id, "title": id, "artist": "A", "duration_seconds": 200})
    }

    fn state(ids: &[&str], paused: bool) -> PlaybackState {
        PlaybackState { queue: ids.iter().map(|i| track(i)).collect(), index: 0, position: 10.0, paused, volume: None, name: None, shuffle: None, repeat: None, liked: None, clip: None, buffering: false }
    }

    #[test]
    fn chargement_fermeture_et_pause_a_distance() {
        let c = Connect::default();
        let loading = PlaybackState { buffering: true, ..state(&["a"], false) };
        let r = c.sync(1, "web-001", "Web", "web", Some(loading), false);
        assert_eq!(r["session"]["buffering"], true);
        c.sync(1, "phone-1", "iPhone", "iphone", None, false);
        assert_eq!(c.command(1, "phone-1", "web-001", "pause", Map::new()), Ok(true));
        let web = c.sync(1, "web-001", "Web", "web", Some(state(&["a"], false)), false);
        assert!(web["commands"][0].get("from").is_none());
        c.bye(1, "web-001");
        let phone = c.sync(1, "phone-1", "iPhone", "iphone", None, false);
        assert!(phone["devices"].as_array().unwrap().iter().all(|d| d["id"] != "web-001"));
        assert_eq!(phone["session"]["paused"], true);
        assert_eq!(phone["active_device_id"], Value::Null);
    }

    #[test]
    fn le_clip_qui_joue_est_annonce_aux_autres_appareils() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", Some(PlaybackState { clip: Some(1080), ..state(&["a"], false) }), false);
        let phone = c.sync(1, "phone-1", "iPhone", "iphone", None, false);
        let web = phone["devices"].as_array().unwrap().iter().find(|d| d["id"] == "web-001").unwrap();
        assert_eq!(web["clip"], 1080);
        // Le clip s'arrête : plus d'annonce.
        c.sync(1, "web-001", "Web", "web", Some(state(&["a"], false)), false);
        let phone = c.sync(1, "phone-1", "iPhone", "iphone", None, false);
        assert_eq!(phone["devices"].as_array().unwrap().iter().find(|d| d["id"] == "web-001").unwrap()["clip"], Value::Null);
    }

    #[test]
    fn un_seul_lecteur_et_transfert() {
        let c = Connect::default();
        c.sync(1, "phone-1", "iPhone", "iphone", Some(state(&["a", "b"], false)), false);
        let r = c.sync(1, "web-001", "Web", "web", None, false);
        assert_eq!(r["active_device_id"], "phone-1");
        // « Écoute ici » sur le web : rien ne change tant que le web ne joue pas.
        assert_eq!(c.command(1, "web-001", "web-001", "transfer", Map::new()), Ok(true));
        let phone = c.sync(1, "phone-1", "iPhone", "iphone", Some(state(&["a", "b"], false)), false);
        assert!(phone["commands"].as_array().unwrap().is_empty());
        assert_eq!(c.sync(1, "web-001", "Web", "web", None, false)["commands"][0]["action"], "transfer");
        // Il joue : la session passe à lui et le téléphone reçoit une pause.
        assert_eq!(c.sync(1, "web-001", "Web", "web", Some(state(&["a", "b"], false)), false)["session"]["device_id"], "web-001");
        assert_eq!(c.sync(1, "phone-1", "iPhone", "iphone", None, false)["commands"][0]["action"], "pause");
        assert_eq!(c.command(1, "x", "inconnu", "play", Map::new()), Ok(false));
        assert_eq!(c.command(1, "x", "web-001", "danse", Map::new()), Err(CommandError::Unknown));
    }

    /// La TV prend la main mais la pause se perd en route : le téléphone jouait en même temps qu'elle.
    #[test]
    fn une_pause_perdue_est_redonnee() {
        let c = Connect::default();
        let play = |id: &str, paused: bool, claim: bool| c.sync(1, id, id, "web", Some(state(&["a"], paused)), claim)["commands"].clone();
        play("phone-1", false, true);
        play("tv-salon", false, true);
        for _ in 0..2 {
            assert_eq!(play("phone-1", false, false), json!([{"action": "pause", "from": "tv-salon"}]));
        }
        play("phone-1", true, false);
        assert_eq!(play("phone-1", true, false), json!([]));
        // Relancé à la main : c'est la TV qui s'arrête.
        assert_eq!(play("phone-1", false, true), json!([]));
        assert_eq!(play("phone-1", false, false), json!([]));
        assert_eq!(play("tv-salon", false, false)[0]["action"], "pause");
    }

    /// Téléphone sorti de veille : son ancienne attente est encore ouverte ici, mais plus personne ne la lit.
    #[tokio::test]
    async fn une_attente_abandonnee_n_emporte_pas_les_commandes() {
        let c = Connect::default();
        c.sync(1, "tv-salon", "TV", "tv", None, false);
        let send = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            c.command(1, "tv-salon", "phone-1", "pause", Map::new())
        };
        let (old, new, sent) = tokio::join!(c.sync_wait(1, "phone-1", "Web", "web", None, false, 5.0), c.sync_wait(1, "phone-1", "Web", "web", None, false, 5.0), send);
        assert_eq!(sent, Ok(true));
        assert_eq!((old["commands"].clone(), new["commands"][0]["action"].clone()), (json!([]), json!("pause")));
    }

    #[test]
    fn deux_appareils_qui_jouent_ne_se_disputent_pas_la_session() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", Some(state(&["a"], false)), true);
        for _ in 0..3 {
            let r = c.sync(1, "quest-1", "Quest", "quest", Some(state(&["b"], false)), false);
            assert_eq!(r["session"]["device_id"], "web-001");
            assert_eq!(c.sync(1, "web-001", "Web", "web", Some(state(&["a"], false)), false)["session"]["device_id"], "web-001");
        }
        // Une lecture réclamée prend la main.
        assert_eq!(c.sync(1, "quest-1", "Quest", "quest", Some(state(&["b"], false)), true)["session"]["device_id"], "quest-1");
    }

    #[test]
    fn position_figee_quand_l_appareil_disparait() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", Some(state(&["a"], false)), false);
        c.with_account(1, |a, t| {
            let s = a.session.clone().unwrap();
            assert!((session_position(a, &s, t + 20.0) - 30.0).abs() < 1.0);
            assert!((session_position(a, &s, t + 3600.0) - 10.0).abs() < 1.0);
        });
    }

    #[test]
    fn un_cd_ne_devient_pas_la_session() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", Some(state(&["a"], false)), false);
        let mut cd = state(&["x"], false);
        cd.queue[0]["source"] = json!("cd");
        let r = c.sync(1, "web-001", "Web", "web", Some(cd), true);
        assert_eq!((r["session"]["track"]["source_id"].clone(), r["session"]["paused"].clone()), (json!("a"), json!(true)));
        assert_eq!(r["devices"][0]["track"]["source"], "cd");
    }

    #[test]
    fn une_commande_trop_ancienne_est_abandonnee() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", None, false);
        c.with_account(1, |a, t| {
            push(a, "web-001", json!({"action": "play"}), t - PENDING_SECONDS - 1.0);
            assert_eq!(take_commands(a, "web-001", t), json!([]));
        });
    }

    #[test]
    fn rien_a_transferer() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", None, false);
        assert_eq!(c.command(1, "web-001", "web-001", "transfer", Map::new()), Err(CommandError::NothingToPlay));
    }

    #[test]
    fn plafond_de_commandes_et_file() {
        let c = Connect::default();
        c.sync(1, "web-001", "Web", "web", None, false);
        for _ in 0..25 {
            let _ = c.command(1, "web-001", "web-001", "play", Map::new());
        }
        assert_eq!(c.sync(1, "web-001", "Web", "web", None, false)["commands"].as_array().unwrap().len(), MAX_COMMANDS);
        c.sync(1, "web-001", "Web", "web", Some(state(&["a"], true)), false);
        assert_eq!(c.device_queue(1, "web-001").unwrap()["queue"][0]["source_id"], "a");
    }
}
