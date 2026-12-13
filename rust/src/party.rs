//! « Écouter ensemble » : une session où tout le monde entend le même titre au même moment.
//! La lecture appartient au serveur : l'hôte envoie ce qu'il joue et la suite de sa file ; passer, mettre en pause et enchaîner
//! se font ici (`seq` dit à l'hôte que le serveur a changé la lecture). Quitter l'écran ou perdre le réseau n'éjecte personne.
//! La position vient d'une « ancre » : l'heure (serveur) à laquelle le titre aurait commencé.
//! Les sessions sont recopiées dans la base (`live_state`) et reprises au redémarrage. Les stations publiques : `station.rs`.
//! Les membres et les sessions gardent leur ordre d'arrivée (comme les `dict` de Python).

use std::{collections::{HashMap, HashSet}, sync::Mutex, time::Duration};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{device_login::now, station::Stations};

/// Sans I ni O (confondus avec 1 et 0).
const CODE_LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LENGTH: usize = 5;
/// Un membre qui n'a pas relu l'état depuis ce délai est « absent » : il reste membre mais ne compte plus dans les votes.
pub const PRESENT: f64 = 30.0;
/// Hôte absent depuis ce délai : tout le monde peut mettre en pause et passer.
const HOST_AWAY: f64 = 120.0;
/// Absent depuis ce délai : retiré pour de bon.
const GONE: f64 = 6.0 * 3600.0;
/// Suite de la file de l'hôte gardée par le serveur.
pub const MAX_UPCOMING: usize = 30;
const REACTION_TTL: f64 = 12.0;
const MAX_QUEUE: usize = 100;
const MAX_PER_USER: usize = 5;
const RECENT_BLOCK: usize = 5;
const MAX_MESSAGES: usize = 50;
pub const MAX_MESSAGE_LENGTH: usize = 300;
const HISTORY_SIZE: usize = 30;
/// Commandes des invités : trop vieilles, elles n'ont plus de sens.
const COMMAND_TTL: f64 = 20.0;
const COMMANDS: [&str; 4] = ["play", "pause", "next", "previous"];
// Règles d'accès. Tout refus d'entrée renvoie le MÊME message : il ne révèle ni un blocage, ni un bannissement, ni un verrouillage.
const ACCESS_MODES: [&str; 3] = ["friends", "invite", "link"];
const NOT_AVAILABLE: &str = "Cette session n'est pas disponible.";
const DEFAULT_MAX_PARTICIPANTS: usize = 12;
pub const MAX_PARTICIPANTS_LIMIT: i64 = 50;
pub const INVITE_DEFAULT_TTL: i64 = 3600;
pub const INVITE_MAX_TTL: i64 = 7 * 24 * 3600;
/// Qui peut quoi : l'hôte seul, hôte + modérateurs, tout membre.
const LEVELS: [&str; 3] = ["host", "moderators", "everyone"];
const PERMISSIONS: [&str; 3] = ["add_tracks", "change_track", "pause"];

#[derive(Debug)]
pub struct PartyError(pub u16, pub String);

type Res<T = ()> = Result<T, PartyError>;

fn err<T>(status: u16, message: impl Into<String>) -> Res<T> {
    Err(PartyError(status, message.into()))
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Member {
    pub user_id: i64,
    pub name: String,
    pub avatar_url: Option<String>,
    pub last_seen: f64,
    /// Identifiant du compte Sona : pour signaler quelqu'un et pour le blocage.
    pub uid: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct QueueItem {
    id: i64,
    track: Value,
    by: String,
    votes: HashSet<i64>,
    by_user_id: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Message {
    pub id: i64,
    pub user_id: i64,
    pub by: String,
    pub avatar_url: Option<String>,
    pub text: String,
    pub at: f64,
    pub uid: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Command {
    id: i64,
    action: String,
    by: String,
    at: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Reaction {
    pub id: i64,
    pub emoji: String,
    pub by: String,
    pub at: f64,
    pub user_id: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Party {
    code: String,
    host_user_id: i64,
    members: Vec<Member>,
    track: Option<Value>,
    anchor: Option<f64>,
    paused: bool,
    paused_position: f64,
    queue: Vec<QueueItem>,
    reactions: Vec<Reaction>,
    messages: Vec<Message>,
    commands: Vec<Command>,
    history: Vec<Value>,
    skip_votes: HashSet<i64>,
    open_controls: bool,
    banned: HashSet<i64>,
    access: String,
    locked: bool,
    chat_enabled: bool,
    max_participants: usize,
    /// (droit, niveau), dans l'ordre de `PERMISSIONS`.
    permissions: Vec<(String, String)>,
    moderators: HashSet<i64>,
    muted: HashSet<i64>,
    /// Invitation : seule l'empreinte du jeton est gardée ; il expire.
    invite_hash: Option<String>,
    invite_expires: f64,
    /// Amis invités depuis l'application : compte → (qui invite, son avatar, expiration).
    invited: HashMap<i64, (String, Option<String>, f64)>,
    version: i64,
    next_id: i64,
    /// Ce que l'hôte jouera ensuite : le serveur enchaîne dessus quand on passe ou quand l'hôte est absent.
    upcoming: Vec<Value>,
    /// Monte quand le SERVEUR change la lecture : un envoi de l'hôte parti d'avant est ignoré.
    seq: i64,
    /// Appareil de l'hôte qui pilote (deux appareils ouverts ne se contredisent pas).
    device: Option<String>,
    #[serde(default)]
    clip: bool,
}

impl Party {
    fn member(&self, user_id: i64) -> Option<&Member> {
        self.members.iter().find(|m| m.user_id == user_id)
    }

    fn member_mut(&mut self, user_id: i64) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.user_id == user_id)
    }

    fn position(&self, t: f64) -> f64 {
        match (self.paused, self.anchor) {
            (false, Some(a)) => (t - a).max(0.0),
            _ => self.paused_position,
        }
    }

    fn take_id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// La moitié des invités (arrondie au-dessus), au moins un.
    fn skip_needed(&self) -> i64 {
        let t = now();
        let guests = self.members.iter().filter(|m| m.user_id != self.host_user_id && t - m.last_seen <= PRESENT).count() as i64;
        1.max((guests + 1) / 2)
    }

    fn new(code: String, host: Member) -> Self {
        Party {
            code,
            host_user_id: host.user_id,
            members: vec![host],
            track: None,
            anchor: None,
            paused: true,
            paused_position: 0.0,
            queue: vec![],
            reactions: vec![],
            messages: vec![],
            commands: vec![],
            history: vec![],
            skip_votes: HashSet::new(),
            open_controls: false,
            banned: HashSet::new(),
            access: "friends".into(),
            locked: false,
            chat_enabled: true,
            max_participants: DEFAULT_MAX_PARTICIPANTS,
            permissions: [("add_tracks", "everyone"), ("change_track", "moderators"), ("pause", "moderators")].map(|(k, v)| (k.to_owned(), v.to_owned())).to_vec(),
            moderators: HashSet::new(),
            muted: HashSet::new(),
            invite_hash: None,
            invite_expires: 0.0,
            invited: HashMap::new(),
            version: 0,
            next_id: 1,
            upcoming: vec![],
            seq: 0,
            device: None,
            clip: false,
        }
    }

    fn role_of(&self, user_id: i64) -> &'static str {
        if user_id == self.host_user_id {
            "host"
        } else if self.moderators.contains(&user_id) {
            "moderator"
        } else {
            "listener"
        }
    }

    fn host_away(&self, t: f64) -> bool {
        self.member(self.host_user_id).is_none_or(|h| t - h.last_seen > HOST_AWAY)
    }

    fn may(&self, user_id: i64, permission: &str) -> bool {
        let role = self.role_of(user_id);
        if permission != "add_tracks" && self.host_away(now()) {
            return true;
        }
        match self.permissions.iter().find(|(k, _)| k == permission).map_or("moderators", |(_, level)| level.as_str()) {
            "everyone" => true,
            "moderators" => role != "listener",
            _ => role == "host",
        }
    }

    /// Présent dans la session : un modérateur expulsé ou parti ne commande plus rien.
    fn is_staff(&self, user_id: i64) -> bool {
        self.member(user_id).is_some() && self.role_of(user_id) != "listener"
    }

    fn set_host(&mut self, user_id: i64) {
        self.host_user_id = user_id;
        self.skip_votes.remove(&user_id);
        self.commands.clear();
        self.device = None;
        self.version += 1;
    }

    /// Change de titre côté serveur.
    fn put(&mut self, track: Value, t: f64) {
        self.history.retain(|h| track_key(h) != track_key(&track));
        self.history.insert(0, track.clone());
        self.history.truncate(HISTORY_SIZE);
        self.track = Some(track);
        self.anchor = Some(t);
        self.paused = false;
        self.paused_position = 0.0;
        self.skip_votes.clear();
        self.seq += 1;
        self.version += 1;
    }

    /// Titre suivant : la proposition la plus votée, sinon la suite de la file de l'hôte.
    fn advance(&mut self, t: f64) -> bool {
        let top = self.queue.iter().enumerate().min_by_key(|(_, q)| (-(q.votes.len() as i64), q.id)).map(|(i, _)| i);
        let next = match top {
            Some(i) => self.queue.remove(i).track,
            None if !self.upcoming.is_empty() => self.upcoming.remove(0),
            None => return false,
        };
        let key = track_key(&next);
        self.upcoming.retain(|u| track_key(u) != key);
        self.put(next, t);
        true
    }

    /// Titre fini et lecteur de l'hôte muet : le serveur enchaîne. Hôte présent, son lecteur a 30 s de marge.
    fn tick(&mut self, t: f64) {
        let Some(duration) = self.track.as_ref().and_then(|tr| tr["duration_seconds"].as_f64()).filter(|d| *d > 0.0) else { return };
        let host_present = self.member(self.host_user_id).is_some_and(|h| t - h.last_seen <= PRESENT);
        if !self.paused && self.position(t) >= duration + if host_present { 30.0 } else { 1.0 } {
            self.advance(t);
        }
    }

    fn touch(&mut self, user_id: i64) -> Res {
        match self.member_mut(user_id) {
            Some(m) => {
                m.last_seen = now();
                Ok(())
            }
            None => err(403, "Tu ne fais pas partie de cette session."),
        }
    }

    fn name_of(&self, user_id: i64) -> String {
        self.member(user_id).map(|m| m.name.clone()).unwrap_or_default()
    }

    fn remove_member(&mut self, user_id: i64) -> bool {
        let before = self.members.len();
        self.members.retain(|m| m.user_id != user_id);
        self.members.len() != before
    }
}

pub(crate) fn track_key(track: &Value) -> Option<(Value, String)> {
    if track.is_null() {
        return None;
    }
    let id = track.get("source_id").map_or_else(|| "None".to_owned(), |v| v.as_str().map_or_else(|| v.to_string(), str::to_owned));
    Some((track.get("source").cloned().unwrap_or(Value::Null), id))
}

/// Réglages changés par l'hôte (`None` : inchangé).
#[derive(serde::Deserialize, Default)]
pub struct Settings {
    pub open_controls: Option<bool>,
    pub access: Option<String>,
    pub locked: Option<bool>,
    pub chat_enabled: Option<bool>,
    pub max_participants: Option<i64>,
    pub permissions: Option<serde_json::Map<String, Value>>,
}

fn hash_invite(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Texte du chat : espaces réduits, longueur bornée, 5 messages au plus en 10 s.
pub(crate) fn clean_message(sent: &[Message], user_id: i64, text: &str) -> Res<String> {
    let t = now();
    if sent.iter().filter(|m| m.user_id == user_id && t - m.at < 10.0).count() >= 5 {
        return err(429, "Doucement : attends quelques secondes avant de réécrire.");
    }
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_MESSAGE_LENGTH).collect();
    if text.is_empty() {
        return err(400, "Message vide.");
    }
    Ok(text)
}

pub(crate) fn throttle_reaction(sent: &[Reaction], user_id: i64) -> Res {
    let t = now();
    if sent.iter().filter(|r| r.user_id == user_id && t - r.at < 3.0).count() >= 6 {
        return err(429, "Doucement sur les réactions !");
    }
    Ok(())
}

/// D'où vient un envoi de l'hôte. Les anciennes applis n'envoient rien de tout ça et gardent l'ancien comportement.
#[derive(serde::Deserialize, Default)]
pub struct Publisher {
    pub upcoming: Option<Vec<Value>>,
    pub seq: Option<i64>,
    pub device: Option<String>,
    /// La personne reprend la main depuis cet appareil.
    #[serde(default)]
    pub take: bool,
    /// Heure du serveur (estimée par l'appareil) à laquelle la position a été lue : le trajet ne retarde pas les autres.
    pub at: Option<f64>,
    /// Le pilote regarde le clip du titre : la position est celle du clip, les invités passent dessus.
    #[serde(default)]
    pub clip: bool,
}

#[derive(Default)]
pub struct Parties {
    live: Mutex<Vec<Party>>,
    pub stations: Stations,
}

fn cleanup(all: &mut Vec<Party>, t: f64) {
    let mut i = 0;
    while i < all.len() {
        let p = &mut all[i];
        let stale: Vec<i64> = p.members.iter().filter(|m| t - m.last_seen > GONE).map(|m| m.user_id).collect();
        for id in stale {
            p.remove_member(id);
            p.skip_votes.remove(&id);
            p.version += 1;
        }
        if p.member(p.host_user_id).is_none() {
            let Some(new_host) = p.members.iter().max_by(|a, b| a.last_seen.total_cmp(&b.last_seen)).map(|m| m.user_id) else {
                all.remove(i);
                continue;
            };
            p.set_host(new_host);
        }
        p.reactions.retain(|r| t - r.at <= REACTION_TTL);
        p.commands.retain(|c| t - c.at <= COMMAND_TTL);
        p.tick(t);
        i += 1;
    }
}

fn new_code(all: &[Party]) -> String {
    let mut rng = rand::rng();
    loop {
        let code: String = (0..CODE_LENGTH).map(|_| CODE_LETTERS[rng.random_range(0..CODE_LETTERS.len())] as char).collect();
        if all.iter().all(|p| p.code != code) {
            return code;
        }
    }
}

fn leave_in(all: &mut Vec<Party>, code: &str, user_id: i64) {
    let Some(i) = all.iter().position(|p| p.code == code) else { return };
    if user_id == all[i].host_user_id {
        all.remove(i); // l'hôte part : la session s'arrête
        return;
    }
    let p = &mut all[i];
    if p.remove_member(user_id) {
        p.skip_votes.remove(&user_id);
        p.version += 1;
    }
}

fn leave_all(all: &mut Vec<Party>, user_id: i64) {
    let codes: Vec<String> = all.iter().filter(|p| p.member(user_id).is_some()).map(|p| p.code.clone()).collect();
    for c in codes {
        leave_in(all, &c, user_id);
    }
}

fn find<'a>(all: &'a mut [Party], code: &str) -> Res<&'a mut Party> {
    let wanted = code.to_uppercase();
    let wanted = wanted.trim();
    all.iter_mut().find(|p| p.code == wanted).map_or_else(|| err(404, "Session introuvable ou terminée."), Ok)
}

impl Parties {
    /// Session `code` après nettoyage, puis `f` ; `404` si elle n'existe plus.
    pub fn with<R>(&self, code: &str, f: impl FnOnce(&mut Party, f64) -> Res<R>) -> Res<R> {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        f(find(&mut all, code)?, t)
    }

    pub fn create(&self, user_id: i64, name: &str, avatar_url: Option<String>, uid: Option<String>) -> Value {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        if let Some(p) = all.iter_mut().find(|p| p.host_user_id == user_id) {
            if let Some(m) = p.member_mut(user_id) {
                m.last_seen = t;
            }
            return snapshot(p, user_id, t);
        }
        // Un hôte ne peut pas être en même temps invité ailleurs.
        leave_all(&mut all, user_id);
        let code = new_code(&all);
        let party = Party::new(code, Member { user_id, name: name.to_owned(), avatar_url, last_seen: t, uid });
        let snap = snapshot(&party, user_id, t);
        all.push(party);
        snap
    }

    /// Sessions en cours (`/active`), de la plus ancienne à la plus récente.
    pub fn active(&self, user_id: i64, visible_hosts: &HashSet<i64>) -> Vec<Value> {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        all.iter()
            .filter(|p| visible_hosts.contains(&p.host_user_id) || p.member(user_id).is_some())
            .map(|p| {
                let host = p.member(p.host_user_id);
                json!({
                    "code": p.code, "host_name": host.map(|h| h.name.clone()), "host_avatar_url": host.and_then(|h| h.avatar_url.clone()),
                    "members": p.members.len(), "track": p.track, "joined": p.member(user_id).is_some(),
                })
            })
            .collect()
    }

    /// Entrée dans une session. `is_friend` : ami accepté de l'hôte ; `blocked` : un blocage existe entre la personne et un membre
    /// (calculés par le service de comptes).
    #[allow(clippy::too_many_arguments)]
    pub fn join(&self, code: &str, user_id: i64, name: &str, avatar_url: Option<String>, uid: Option<String>, is_friend: bool, blocked: bool, invite: Option<&str>) -> Res<Value> {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        let p = find(&mut all, code)?;
        let real = p.code.clone();
        if p.banned.contains(&user_id) || p.member(user_id).is_none() {
            let invited = || invite.filter(|v| !v.is_empty()).is_some_and(|v| p.invite_hash.as_deref() == Some(hash_invite(v).as_str()) && t <= p.invite_expires);
            // Invité depuis l'application : l'accès est donné, mais ni le verrou ni la limite ne sautent.
            let direct = p.invited.get(&user_id).is_some_and(|i| t <= i.2);
            if p.banned.contains(&user_id)
                || blocked
                || p.locked
                || p.members.len() >= p.max_participants
                || (p.access == "friends" && !is_friend && !direct)
                || (p.access == "invite" && !invited() && !direct)
            {
                return err(404, NOT_AVAILABLE);
            }
            leave_all(&mut all, user_id);
            cleanup(&mut all, t);
            let p = find(&mut all, &real)?;
            p.members.push(Member { user_id, name: name.to_owned(), avatar_url, last_seen: t, uid });
            p.invited.remove(&user_id);
            p.version += 1;
        }
        let p = find(&mut all, &real)?;
        if let Some(m) = p.member_mut(user_id) {
            m.last_seen = t;
        }
        Ok(snapshot(p, user_id, t))
    }

    /// Invitations reçues et encore valables, hors sessions déjà rejointes.
    pub fn invites_for(&self, user_id: i64) -> Vec<Value> {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        all.iter()
            .filter(|p| p.member(user_id).is_none())
            .filter_map(|p| {
                let (from, avatar, _) = p.invited.get(&user_id).filter(|i| t <= i.2)?;
                Some(json!({ "code": p.code, "from": from, "avatar_url": avatar }))
            })
            .collect()
    }

    /// La personne quitte toutes les sessions (compte supprimé).
    pub fn leave_all(&self, user_id: i64) {
        leave_all(&mut self.live.lock().unwrap(), user_id);
    }

    /// Fermeture par la modération : la session disparaît pour tout le monde.
    pub fn close(&self, code: &str) {
        let wanted = code.to_uppercase();
        self.live.lock().unwrap().retain(|p| p.code != wanted.trim());
    }

    /// Action de la modération (`/internal/sessions`) : retirer une personne (par son compte Sona) pour de bon.
    pub fn moderation_kick(&self, code: &str, uid: Option<&str>) -> Res {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        let p = find(&mut all, code)?;
        let real = p.code.clone();
        let Some(member) = p.members.iter().find(|m| m.uid.as_deref() == uid).map(|m| m.user_id) else { return err(404, "Membre introuvable.") };
        p.banned.insert(member);
        leave_in(&mut all, &real, member);
        Ok(())
    }

    pub fn leave(&self, code: &str, user_id: i64) -> Res {
        let t = now();
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, t);
        let real = find(&mut all, code)?.code.clone();
        leave_in(&mut all, &real, user_id);
        Ok(())
    }

    /// Copie à écrire dans la base (le nettoyage et l'enchaînement tournent ainsi même sans auditeur).
    pub fn dump(&self) -> String {
        let mut all = self.live.lock().unwrap();
        cleanup(&mut all, now());
        serde_json::to_string(&*all).unwrap_or_default()
    }

    /// Reprise après un redémarrage : chacun a de nouveau le délai complet pour revenir.
    pub fn restore(&self, raw: &str) {
        let Ok(mut saved) = serde_json::from_str::<Vec<Party>>(raw) else { return };
        let t = now();
        saved.iter_mut().flat_map(|p| p.members.iter_mut()).for_each(|m| m.last_seen = m.last_seen.max(t - PRESENT));
        *self.live.lock().unwrap() = saved;
    }

    /// Les invités suivent un changement de titre ou une pause tout de suite, sans relire l'état en boucle.
    pub async fn wait_change(&self, code: &str, since: i64, timeout: f64) {
        let deadline = now() + timeout.clamp(0.0, 25.0);
        loop {
            let live = {
                let mut all = self.live.lock().unwrap();
                cleanup(&mut all, now());
                all.iter().find(|p| p.code == code.to_uppercase().trim()).map(|p| p.version)
            };
            if live != Some(since) || now() >= deadline {
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

pub fn snapshot(p: &Party, viewer: i64, t: f64) -> Value {
    let host = p.member(p.host_user_id);
    let mut members: Vec<&Member> = p.members.iter().collect();
    members.sort_by(|a, b| ((a.user_id != p.host_user_id), &a.name).cmp(&((b.user_id != p.host_user_id), &b.name)));
    let mut queue: Vec<&QueueItem> = p.queue.iter().collect();
    queue.sort_by_key(|q| (-(q.votes.len() as i64), q.id));
    json!({
        "code": p.code,
        "is_host": viewer == p.host_user_id,
        "host_name": host.map(|h| h.name.clone()),
        "members": members.iter().map(|m| json!({"id": m.user_id, "uid": m.uid, "name": m.name, "avatar_url": m.avatar_url, "is_host": m.user_id == p.host_user_id, "is_me": m.user_id == viewer, "role": p.role_of(m.user_id), "muted": p.muted.contains(&m.user_id), "away": t - m.last_seen > PRESENT})).collect::<Vec<_>>(),
        "track": p.track,
        "paused": p.paused,
        "position": p.position(t),
        "server_time": t,
        "queue": queue.iter().map(|q| json!({"id": q.id, "track": q.track, "by": q.by, "votes": q.votes.len(), "voted": q.votes.contains(&viewer), "mine": q.by_user_id == viewer})).collect::<Vec<_>>(),
        "reactions": p.reactions.iter().map(|r| json!({"id": r.id, "emoji": r.emoji, "by": r.by, "age": t - r.at})).collect::<Vec<_>>(),
        "messages": p.messages.iter().map(|m| json!({"id": m.id, "uid": m.uid, "by": m.by, "avatar_url": m.avatar_url, "text": m.text, "mine": m.user_id == viewer, "age": t - m.at})).collect::<Vec<_>>(),
        "skip": {"votes": p.skip_votes.len(), "needed": p.skip_needed(), "voted": p.skip_votes.contains(&viewer)},
        "open_controls": p.open_controls,
        "access": p.access,
        "locked": p.locked,
        "chat_enabled": p.chat_enabled,
        "max_participants": p.max_participants,
        "permissions": p.permissions.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect::<serde_json::Map<_, _>>(),
        "role": p.role_of(viewer),
        "per_user": MAX_PER_USER,
        "commands": if viewer == p.host_user_id { p.commands.iter().map(|c| json!({"id": c.id, "action": c.action, "by": c.by})).collect::<Vec<_>>() } else { vec![] },
        "history": p.history,
        "version": p.version,
        "seq": p.seq,
        "clip": p.clip,
        "device": if viewer == p.host_user_id { p.device.clone() } else { None },
        "host_away": p.host_away(t),
    })
}

impl Party {
    pub fn view(&self, viewer: i64, t: f64) -> Value {
        snapshot(self, viewer, t)
    }

    /// Comptes Sona des autres membres, et celui de l'hôte.
    pub fn uids(&self, me: &str) -> (Vec<String>, Option<String>) {
        let others = self.members.iter().filter_map(|m| m.uid.clone()).filter(|u| u != me).collect();
        (others, self.member(self.host_user_id).and_then(|m| m.uid.clone()))
    }

    pub fn members_contains(&self, user_id: i64) -> bool {
        self.member(user_id).is_some()
    }

    pub fn touch_member(&mut self, user_id: i64) -> Res {
        self.touch(user_id)
    }

    pub fn set_state(&mut self, user_id: i64, track: Option<Value>, position: f64, paused: bool, t: f64, from: Publisher) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte pilote la lecture.");
        }
        if let Some(m) = self.member_mut(user_id) {
            m.last_seen = t;
        }
        // Envoi parti avant un changement du serveur (titre passé…), ou d'un second appareil : ignoré, la réponse le recale.
        if from.seq.is_some_and(|s| s < self.seq) || (!from.take && from.device.is_some() && self.device.is_some() && from.device != self.device) {
            return Ok(());
        }
        if from.device.is_some() {
            self.device = from.device;
        }
        if let Some(mut upcoming) = from.upcoming {
            upcoming.truncate(MAX_UPCOMING);
            self.upcoming = upcoming;
        }
        let new_key = track.as_ref().and_then(track_key);
        if new_key != self.track.as_ref().and_then(track_key) {
            self.skip_votes.clear();
            if let Some(tr) = &track {
                self.history.retain(|h| track_key(h) != new_key);
                self.history.insert(0, tr.clone());
                self.history.truncate(HISTORY_SIZE);
            }
        }
        self.track = track;
        self.clip = from.clip;
        self.paused = paused;
        self.paused_position = position.max(0.0);
        let read_at = from.at.filter(|at| (-1.0..=5.0).contains(&(t - at))).unwrap_or(t);
        self.anchor = if paused { None } else { Some(read_at - position.max(0.0)) };
        self.version += 1;
        Ok(())
    }

    pub fn propose(&mut self, user_id: i64, track: Value) -> Res {
        self.touch(user_id)?;
        if !self.may(user_id, "add_tracks") {
            return err(403, "L'hôte n'a pas ouvert l'ajout de titres.");
        }
        let key = track_key(&track);
        if self.queue.len() >= MAX_QUEUE {
            return err(400, "La file de la session est pleine.");
        }
        if self.queue.iter().any(|q| track_key(&q.track) == key) {
            return err(409, "Ce titre est déjà proposé : vote pour lui !");
        }
        if self.history.iter().take(RECENT_BLOCK).any(|h| track_key(h) == key) {
            return err(409, "Ce titre vient de passer : propose-en un autre.");
        }
        if self.queue.iter().filter(|q| q.by_user_id == user_id).count() >= MAX_PER_USER && user_id != self.host_user_id {
            return err(429, format!("Tu as déjà {MAX_PER_USER} propositions en attente : laisse-les passer ou retires-en une."));
        }
        let id = self.take_id();
        let by = self.name_of(user_id);
        self.queue.push(QueueItem { id, track, by, votes: HashSet::from([user_id]), by_user_id: user_id });
        self.version += 1;
        Ok(())
    }

    /// Vote (ou retire son vote) pour une proposition.
    pub fn vote(&mut self, user_id: i64, item_id: i64) -> Res {
        self.touch(user_id)?;
        let Some(item) = self.queue.iter_mut().find(|q| q.id == item_id) else { return err(404, "Proposition introuvable (déjà jouée ?).") };
        if !item.votes.remove(&user_id) {
            item.votes.insert(user_id);
        }
        self.version += 1;
        Ok(())
    }

    /// L'hôte a repris ces propositions dans sa file de lecture.
    pub fn consume(&mut self, user_id: i64, ids: &[i64]) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte gère la file.");
        }
        self.queue.retain(|q| !ids.contains(&q.id));
        self.version += 1;
        Ok(())
    }

    /// Retire une proposition : l'hôte, ou celui qui l'a faite.
    pub fn unpropose(&mut self, user_id: i64, item_id: i64) -> Res {
        self.touch(user_id)?;
        let Some(i) = self.queue.iter().position(|q| q.id == item_id) else { return err(404, "Proposition introuvable (déjà jouée ?).") };
        if user_id != self.host_user_id && user_id != self.queue[i].by_user_id {
            return err(403, "Seul l'hôte ou l'auteur retire une proposition.");
        }
        self.queue.remove(i);
        self.version += 1;
        Ok(())
    }

    pub fn react(&mut self, user_id: i64, emoji: &str) -> Res {
        self.touch(user_id)?;
        throttle_reaction(&self.reactions, user_id)?;
        let (id, by) = (self.take_id(), self.name_of(user_id));
        self.reactions.push(Reaction { id, emoji: emoji.chars().take(8).collect(), by, at: now(), user_id });
        if self.reactions.len() > 30 {
            self.reactions.drain(..self.reactions.len() - 30);
        }
        self.version += 1;
        Ok(())
    }

    pub fn say(&mut self, user_id: i64, text: &str) -> Res {
        self.touch(user_id)?;
        if !self.chat_enabled {
            return err(403, "Le chat est désactivé dans cette session.");
        }
        if self.muted.contains(&user_id) {
            return err(403, "Ton chat a été coupé dans cette session.");
        }
        let text = clean_message(&self.messages, user_id, text)?;
        let (id, member) = (self.take_id(), self.member(user_id).cloned().expect("membre"));
        self.messages.push(Message { id, user_id, by: member.name, avatar_url: member.avatar_url, text, at: now(), uid: member.uid });
        if self.messages.len() > MAX_MESSAGES {
            self.messages.drain(..self.messages.len() - MAX_MESSAGES);
        }
        self.version += 1;
        Ok(())
    }

    /// Vote (ou retire son vote) pour passer le titre en cours.
    pub fn vote_skip(&mut self, user_id: i64) -> Res {
        self.touch(user_id)?;
        if self.track.is_none() {
            return err(409, "Rien à passer pour l'instant.");
        }
        if user_id == self.host_user_id {
            return err(400, "Tu es l'hôte : passe le titre directement.");
        }
        if !self.skip_votes.remove(&user_id) {
            self.skip_votes.insert(user_id);
        }
        // Assez de voix : tout le monde passe, tout de suite. Rien de prévu : le lecteur de l'hôte cherchera la suite.
        if self.skip_votes.len() as i64 >= self.skip_needed() {
            self.advance(now());
        }
        self.version += 1;
        Ok(())
    }

    /// Contrôle partagé : un invité demande lecture, pause ou titre suivant.
    pub fn command(&mut self, user_id: i64, action: &str) -> Res {
        self.touch(user_id)?;
        if !COMMANDS.contains(&action) {
            return err(400, format!("Action inconnue : {action}"));
        }
        let permission = if matches!(action, "play" | "pause") { "pause" } else { "change_track" };
        if user_id != self.host_user_id && !self.open_controls && !self.may(user_id, permission) {
            return err(403, "L'hôte n'a pas ouvert le contrôle aux invités.");
        }
        let t = now();
        let done = match action {
            "play" | "pause" if self.track.is_some() => {
                let position = self.position(t);
                self.paused = action == "pause";
                self.paused_position = position;
                self.anchor = (!self.paused).then(|| t - position);
                self.seq += 1;
                true
            }
            "next" => self.advance(t),
            "previous" if self.history.len() > 1 => {
                let current = self.history.remove(0);
                self.upcoming.insert(0, current);
                self.upcoming.truncate(MAX_UPCOMING);
                let before = self.history[0].clone();
                self.put(before, t);
                true
            }
            _ => false,
        };
        // Ce que le serveur ne sait pas faire (rien de prévu ensuite) reste demandé au lecteur de l'hôte.
        if !done {
            let (id, by) = (self.take_id(), self.name_of(user_id));
            self.commands.push(Command { id, action: action.to_owned(), by, at: t });
        }
        self.version += 1;
        Ok(())
    }

    pub fn configure(&mut self, user_id: i64, change: Settings) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte règle la session.");
        }
        if let Some(v) = change.open_controls {
            self.open_controls = v;
        }
        if let Some(access) = change.access {
            if !ACCESS_MODES.contains(&access.as_str()) {
                return err(400, format!("Accès inconnu : {access}"));
            }
            self.access = access;
        }
        if let Some(v) = change.locked {
            self.locked = v;
        }
        if let Some(v) = change.chat_enabled {
            self.chat_enabled = v;
        }
        if let Some(v) = change.max_participants {
            if !(2..=MAX_PARTICIPANTS_LIMIT).contains(&v) {
                return err(400, format!("Entre 2 et {MAX_PARTICIPANTS_LIMIT} participants."));
            }
            self.max_participants = v as usize;
        }
        for (key, level) in change.permissions.unwrap_or_default() {
            let (Some(key_at), Some(level_at)) = (PERMISSIONS.iter().position(|p| *p == key), LEVELS.iter().position(|l| level == *l)) else {
                return err(400, format!("Droit inconnu : {key}={}", level.as_str().map_or_else(|| level.to_string(), str::to_owned)));
            };
            for slot in self.permissions.iter_mut().filter(|(k, _)| k == PERMISSIONS[key_at]) {
                slot.1 = LEVELS[level_at].to_owned();
            }
        }
        self.version += 1;
        Ok(())
    }

    /// Jeton d'invitation (montré une seule fois), valable au plus 7 jours : (jeton, instant d'expiration).
    pub fn create_invite(&mut self, user_id: i64, ttl: i64) -> Res<(String, f64)> {
        if !self.is_staff(user_id) {
            return err(403, "Seul l'hôte ou un modérateur invite.");
        }
        let mut bytes = [0u8; 24];
        rand::rng().fill(&mut bytes);
        let token = URL_SAFE_NO_PAD.encode(bytes);
        self.invite_hash = Some(hash_invite(&token));
        self.invite_expires = now() + ttl.clamp(60, INVITE_MAX_TTL) as f64;
        self.version += 1;
        Ok((token, self.invite_expires))
    }

    /// Invite un ami (`friend` : son compte, vérifié par l'appelant) pour dix minutes.
    pub fn invite_friend(&mut self, user_id: i64, friend: i64) -> Res {
        if !self.is_staff(user_id) {
            return err(403, "Seul l'hôte ou un modérateur invite.");
        }
        if self.banned.contains(&friend) {
            return err(403, "Cette personne a été bannie de la session.");
        }
        let Some((name, avatar)) = self.member(user_id).map(|m| (m.name.clone(), m.avatar_url.clone())) else { return err(403, "Tu ne fais plus partie de cette session.") };
        self.invited.insert(friend, (name, avatar, now() + 600.0));
        Ok(())
    }

    pub fn decline_invite(&mut self, user_id: i64) {
        self.invited.remove(&user_id);
    }

    pub fn revoke_invite(&mut self, user_id: i64) -> Res {
        if !self.is_staff(user_id) {
            return err(403, "Seul l'hôte ou un modérateur révoque.");
        }
        self.invite_hash = None;
        self.version += 1;
        Ok(())
    }

    /// Hôte et modérateurs agissent sur un membre ordinaire ; seul l'hôte agit sur un modérateur ; jamais sur l'hôte.
    fn target(&self, user_id: i64, member_id: i64) -> Res {
        if !self.is_staff(user_id) {
            return err(403, "Seuls l'hôte et les modérateurs peuvent faire ça.");
        }
        if member_id == user_id {
            return err(400, "Tu ne peux pas faire ça sur toi-même.");
        }
        if member_id == self.host_user_id || (self.moderators.contains(&member_id) && user_id != self.host_user_id) {
            return err(403, "Tu ne peux pas agir sur ce membre.");
        }
        if self.member(member_id).is_none() {
            return err(404, "Ce membre n'est plus dans la session.");
        }
        Ok(())
    }

    fn drop_member(&mut self, member_id: i64) {
        self.moderators.remove(&member_id);
        if self.remove_member(member_id) {
            self.skip_votes.remove(&member_id);
            self.version += 1;
        }
    }

    /// Expulsion : la personne peut revenir (si l'accès le permet). Pour l'en empêcher : `ban`.
    pub fn kick(&mut self, user_id: i64, member_id: i64) -> Res {
        self.target(user_id, member_id)?;
        self.drop_member(member_id);
        Ok(())
    }

    pub fn ban(&mut self, user_id: i64, member_id: i64) -> Res {
        self.target(user_id, member_id)?;
        self.banned.insert(member_id);
        self.drop_member(member_id);
        Ok(())
    }

    pub fn mute(&mut self, user_id: i64, member_id: i64, muted: bool) -> Res {
        self.target(user_id, member_id)?;
        if muted {
            self.muted.insert(member_id);
        } else {
            self.muted.remove(&member_id);
        }
        self.version += 1;
        Ok(())
    }

    pub fn set_moderator(&mut self, user_id: i64, member_id: i64, moderator: bool) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte nomme les modérateurs.");
        }
        if member_id == user_id || self.member(member_id).is_none() {
            return err(404, "Ce membre n'est plus dans la session.");
        }
        if moderator {
            self.moderators.insert(member_id);
        } else {
            self.moderators.remove(&member_id);
        }
        self.version += 1;
        Ok(())
    }

    pub fn delete_message(&mut self, user_id: Option<i64>, message_id: i64) -> Res {
        // `None` : la modération du service de comptes, sans être membre.
        if user_id.is_some_and(|u| !self.is_staff(u)) {
            return err(403, "Seuls l'hôte et les modérateurs suppriment un message.");
        }
        let before = self.messages.len();
        self.messages.retain(|m| m.id != message_id);
        if self.messages.len() == before {
            return err(404, "Message introuvable.");
        }
        self.version += 1;
        Ok(())
    }

    /// L'hôte passe la main à un autre membre.
    pub fn transfer(&mut self, user_id: i64, new_host: i64) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte peut passer la main.");
        }
        if self.member(new_host).is_none() || new_host == user_id {
            return err(404, "Ce membre n'est plus dans la session.");
        }
        self.set_host(new_host);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64, last_seen: f64) -> Member {
        Member { user_id: id, name: format!("m{id}"), avatar_url: None, last_seen, uid: None }
    }

    fn party(host: i64, members: Vec<Member>) -> Party {
        let mut p = Party::new("ABCDE".into(), member(host, 0.0));
        p.members = members;
        p
    }

    #[test]
    fn personne_n_est_ejecte_en_quittant_l_ecran() {
        let t = now();
        let mut all = vec![party(1, vec![member(1, t - 600.0), member(2, t - 90.0), member(3, t - 2.0)])];
        cleanup(&mut all, t);
        assert_eq!((all[0].host_user_id, all[0].members.len()), (1, 3));
        assert_eq!(all[0].skip_needed(), 1); // seul le 3 est présent
        assert!(all[0].may(3, "pause")); // hôte parti depuis plus de 2 min
        let mut all = vec![party(1, vec![member(1, t - GONE - 1.0), member(2, t - 5.0)])];
        cleanup(&mut all, t);
        assert_eq!((all[0].host_user_id, all[0].members.len()), (2, 1));
    }

    #[test]
    fn le_serveur_passe_pour_tout_le_monde() {
        let t = now();
        let track = |i: i64| json!({"source": "deezer", "source_id": i.to_string(), "duration_seconds": 100});
        let mut p = party(1, vec![member(1, t), member(2, t)]);
        let from = |seq| Publisher { upcoming: Some(vec![track(2), track(3)]), seq: Some(seq), ..Default::default() };
        p.set_state(1, Some(track(1)), 0.0, false, t, from(0)).unwrap();
        p.vote_skip(2).unwrap();
        assert_eq!((p.track.clone().unwrap()["source_id"].clone(), p.seq), (json!("2"), 1));
        // L'envoi de l'hôte parti avant le saut ne revient pas en arrière.
        p.set_state(1, Some(track(1)), 50.0, false, t, from(0)).unwrap();
        assert_eq!(p.track.as_ref().unwrap()["source_id"], "2");
        p.set_moderator(1, 2, true).unwrap();
        p.command(2, "previous").unwrap();
        assert_eq!(p.track.as_ref().unwrap()["source_id"], "1");
        // Hôte absent : à la fin du titre, la suite démarre seule.
        p.member_mut(1).unwrap().last_seen = t - 60.0;
        p.tick(t + 102.0);
        assert_eq!(p.track.as_ref().unwrap()["source_id"], "2");
        // Un second appareil ne reprend la main que s'il le demande.
        let other = |take| Publisher { device: Some("b".into()), take, seq: Some(p.seq), ..Default::default() };
        let (first, second) = (Publisher { device: Some("a".into()), ..Default::default() }, other(false));
        let third = other(true);
        p.set_state(1, Some(track(5)), 0.0, false, t, first).unwrap();
        p.set_state(1, Some(track(6)), 0.0, false, t, second).unwrap();
        assert_eq!(p.track.as_ref().unwrap()["source_id"], "5");
        p.set_state(1, Some(track(6)), 0.0, false, t, third).unwrap();
        assert_eq!(p.track.as_ref().unwrap()["source_id"], "6");
    }

    #[test]
    fn une_session_survit_au_redemarrage_et_le_chat_est_limite() {
        let parties = Parties::default();
        let code = parties.create(1, "Hote", None, None)["code"].as_str().unwrap().to_owned();
        parties.with(&code, |p, _| (0..5).try_for_each(|i| p.say(1, &format!("m{i}")))).unwrap();
        assert_eq!(parties.with(&code, |p, _| p.say(1, "trop")).unwrap_err().0, 429);
        let again = Parties::default();
        again.restore(&parties.dump());
        assert_eq!(again.with(&code, |p, t| Ok(p.view(1, t)["messages"].as_array().unwrap().len())).unwrap(), 5);
    }

    #[test]
    fn le_trajet_de_l_hote_ne_retarde_personne() {
        let t = now();
        let mut p = party(1, vec![member(1, t)]);
        let track = json!({"source": "deezer", "source_id": "1"});
        let sent = |at| Publisher { at: Some(at), ..Default::default() };
        p.set_state(1, Some(track.clone()), 10.0, false, t, sent(t - 2.0)).unwrap();
        assert!((p.position(t) - 12.0).abs() < 1e-6);
        // Une heure fantaisiste est ignorée.
        p.set_state(1, Some(track), 10.0, false, t, sent(t - 600.0)).unwrap();
        assert!((p.position(t) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn les_invites_savent_quand_le_pilote_regarde_le_clip() {
        let t = now();
        let mut p = party(1, vec![member(1, t), member(2, t)]);
        let track = json!({"source": "deezer", "source_id": "1"});
        p.set_state(1, Some(track.clone()), 0.0, false, t, Publisher { clip: true, ..Default::default() }).unwrap();
        assert_eq!(p.view(2, t)["clip"], true);
        // Une ancienne appli ne dit rien : pas de clip.
        p.set_state(1, Some(track), 0.0, false, t, Publisher::default()).unwrap();
        assert_eq!(p.view(2, t)["clip"], false);
    }

    #[test]
    fn proposition_et_file() {
        let mut p = party(1, vec![member(1, now()), member(2, now())]);
        let track = |i: i64| json!({"source": "deezer", "source_id": i.to_string()});
        p.propose(2, track(1)).unwrap();
        assert_eq!(p.propose(1, track(1)).unwrap_err().0, 409);
        for i in 2..=5 {
            p.propose(2, track(i)).unwrap();
        }
        assert_eq!(p.propose(2, track(6)).unwrap_err().0, 429);
        p.propose(1, track(6)).unwrap(); // l'hôte n'a pas de plafond
        assert_eq!(p.skip_needed(), 1);
    }

    #[test]
    fn droits_et_moderation() {
        let mut p = party(1, vec![member(1, now()), member(2, now()), member(3, now())]);
        assert_eq!(p.command(2, "pause").unwrap_err().0, 403);
        p.set_moderator(1, 2, true).unwrap();
        p.command(2, "pause").unwrap();
        // Un modérateur agit sur un auditeur, jamais sur l'hôte ; un auditeur sur personne.
        assert_eq!((p.kick(2, 1).unwrap_err().0, p.mute(3, 2, true).unwrap_err().0), (403, 403));
        p.mute(2, 3, true).unwrap();
        assert_eq!(p.say(3, "salut").unwrap_err().0, 403);
        p.ban(2, 3).unwrap();
        assert!(p.banned.contains(&3) && p.member(3).is_none());
        let wrong: Settings = serde_json::from_value(json!({"permissions": {"pause": "personne"}})).unwrap();
        assert_eq!(p.configure(1, wrong).unwrap_err().1, "Droit inconnu : pause=personne");
    }

    #[test]
    fn entree_selon_l_acces() {
        let parties = Parties::default();
        let code = parties.create(1, "Hote", None, None)["code"].as_str().unwrap().to_owned();
        let join = |user, friend, blocked, invite: Option<&str>| parties.join(&code, user, "x", None, None, friend, blocked, invite);
        assert_eq!(join(2, false, false, None).unwrap_err().1, NOT_AVAILABLE);
        assert_eq!(join(2, true, true, None).unwrap_err().1, NOT_AVAILABLE);
        let token = parties.with(&code, |p, _| {
            p.configure(1, Settings { access: Some("invite".into()), ..Default::default() })?;
            p.create_invite(1, 60)
        })
        .unwrap()
        .0;
        assert!(join(3, true, false, Some("faux")).is_err());
        assert_eq!(join(3, false, false, Some(&token)).unwrap()["role"], "listener");
        // Invitation directe : seul l'hôte ou un modérateur ; elle ouvre la porte puis disparaît.
        assert!(parties.with(&code, |p, _| p.invite_friend(3, 4)).is_err());
        parties.with(&code, |p, _| p.invite_friend(1, 4)).unwrap();
        assert_eq!(parties.invites_for(4)[0]["from"], "Hote");
        assert!(join(4, false, false, None).is_ok());
        assert!(parties.invites_for(4).is_empty());
        parties.with(&code, |p, _| p.invite_friend(1, 5)).unwrap();
        parties.with(&code, |p, _| Ok(p.decline_invite(5))).unwrap();
        assert!(join(5, false, false, None).is_err());
    }
}
