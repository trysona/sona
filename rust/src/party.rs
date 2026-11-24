//! « Écouter ensemble » : une session où tout le monde entend le même titre au même moment
//! (`app/services/party.py`). Tout est en mémoire. L'hôte pilote ; les autres suivent en relisant l'état.
//! La position vient d'une « ancre » : l'heure (serveur) à laquelle le titre aurait commencé.
//! Les membres et les sessions gardent leur ordre d'arrivée (comme les `dict` de Python).

use std::{collections::HashSet, sync::Mutex, time::Duration};

use rand::RngExt;
use serde_json::{Value, json};

use crate::device_login::now;

/// Sans I ni O (confondus avec 1 et 0).
const CODE_LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LENGTH: usize = 5;
/// Un membre qui n'a pas relu l'état depuis ce délai n'est plus compté.
const MEMBER_TIMEOUT: f64 = 30.0;
/// Hôte silencieux depuis ce délai : la main passe, ou la session est close.
const HOST_TIMEOUT: f64 = 120.0;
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

#[derive(Debug)]
pub struct PartyError(pub u16, pub String);

type Res<T = ()> = Result<T, PartyError>;

fn err<T>(status: u16, message: impl Into<String>) -> Res<T> {
    Err(PartyError(status, message.into()))
}

#[derive(Clone)]
struct Member {
    user_id: i64,
    name: String,
    avatar_url: Option<String>,
    last_seen: f64,
}

#[derive(Clone)]
struct QueueItem {
    id: i64,
    track: Value,
    by: String,
    votes: HashSet<i64>,
    by_user_id: i64,
}

#[derive(Clone)]
struct Message {
    id: i64,
    user_id: i64,
    by: String,
    avatar_url: Option<String>,
    text: String,
    at: f64,
}

#[derive(Clone)]
struct Command {
    id: i64,
    action: String,
    by: String,
    at: f64,
}

#[derive(Clone)]
struct Reaction {
    id: i64,
    emoji: String,
    by: String,
    at: f64,
}

#[derive(Clone)]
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
    version: i64,
    next_id: i64,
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
        let guests = self.members.len() as i64 - 1;
        1.max((guests + 1) / 2)
    }

    fn set_host(&mut self, user_id: i64) {
        self.host_user_id = user_id;
        self.skip_votes.remove(&user_id);
        self.commands.clear();
        self.version += 1;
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

fn track_key(track: &Value) -> Option<(Value, String)> {
    if track.is_null() {
        return None;
    }
    let id = track.get("source_id").map_or_else(|| "None".to_owned(), |v| v.as_str().map_or_else(|| v.to_string(), str::to_owned));
    Some((track.get("source").cloned().unwrap_or(Value::Null), id))
}

#[derive(Default)]
pub struct Parties(Mutex<Vec<Party>>);

fn cleanup(all: &mut Vec<Party>, t: f64) {
    let mut i = 0;
    while i < all.len() {
        let p = &mut all[i];
        let host_id = p.host_user_id;
        let stale: Vec<i64> = p.members.iter().filter(|m| m.user_id != host_id && t - m.last_seen > MEMBER_TIMEOUT).map(|m| m.user_id).collect();
        for id in stale {
            p.remove_member(id);
            p.skip_votes.remove(&id);
            p.version += 1;
        }
        let host_seen = p.member(host_id).map(|m| m.last_seen);
        if host_seen.is_none_or(|s| t - s > HOST_TIMEOUT) {
            // Téléphone de l'hôte éteint ou hors réseau : le membre le plus présent reprend la main.
            let best = p.members.iter().filter(|m| m.user_id != host_id).fold(None::<&Member>, |b, m| if b.is_none_or(|b| m.last_seen > b.last_seen) { Some(m) } else { b }).map(|m| m.user_id);
            let Some(new_host) = best else {
                all.remove(i);
                continue;
            };
            if host_seen.is_some() {
                p.remove_member(host_id);
            }
            p.set_host(new_host);
        }
        p.reactions.retain(|r| t - r.at <= REACTION_TTL);
        p.commands.retain(|c| t - c.at <= COMMAND_TTL);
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
        let mut all = self.0.lock().unwrap();
        cleanup(&mut all, t);
        f(find(&mut all, code)?, t)
    }

    pub fn create(&self, user_id: i64, name: &str, avatar_url: Option<String>) -> Value {
        let t = now();
        let mut all = self.0.lock().unwrap();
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
        let party = Party {
            code,
            host_user_id: user_id,
            members: vec![Member { user_id, name: name.to_owned(), avatar_url, last_seen: t }],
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
            version: 0,
            next_id: 1,
        };
        let snap = snapshot(&party, user_id, t);
        all.push(party);
        snap
    }

    /// Sessions en cours (`/active`), de la plus ancienne à la plus récente.
    pub fn active(&self, user_id: i64, visible_hosts: &HashSet<i64>) -> Vec<Value> {
        let t = now();
        let mut all = self.0.lock().unwrap();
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

    pub fn join(&self, code: &str, user_id: i64, name: &str, avatar_url: Option<String>) -> Res<Value> {
        let t = now();
        let mut all = self.0.lock().unwrap();
        cleanup(&mut all, t);
        let real = find(&mut all, code)?.code.clone();
        if find(&mut all, &real)?.banned.contains(&user_id) {
            return err(403, "L'hôte t'a retiré de cette session.");
        }
        if find(&mut all, &real)?.member(user_id).is_none() {
            leave_all(&mut all, user_id);
            cleanup(&mut all, t);
            let p = find(&mut all, &real)?;
            p.members.push(Member { user_id, name: name.to_owned(), avatar_url, last_seen: t });
            p.version += 1;
        }
        let p = find(&mut all, &real)?;
        if let Some(m) = p.member_mut(user_id) {
            m.last_seen = now();
        }
        Ok(snapshot(p, user_id, t))
    }

    pub fn leave(&self, code: &str, user_id: i64) -> Res {
        let t = now();
        let mut all = self.0.lock().unwrap();
        cleanup(&mut all, t);
        let real = find(&mut all, code)?.code.clone();
        leave_in(&mut all, &real, user_id);
        Ok(())
    }

    /// Les invités suivent un changement de titre ou une pause tout de suite, sans relire l'état en boucle.
    pub async fn wait_change(&self, code: &str, since: i64, timeout: f64) {
        let deadline = now() + timeout.clamp(0.0, 25.0);
        loop {
            let live = {
                let all = self.0.lock().unwrap();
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
        "members": members.iter().map(|m| json!({"id": m.user_id, "name": m.name, "avatar_url": m.avatar_url, "is_host": m.user_id == p.host_user_id, "is_me": m.user_id == viewer})).collect::<Vec<_>>(),
        "track": p.track,
        "paused": p.paused,
        "position": p.position(t),
        "server_time": t,
        "queue": queue.iter().map(|q| json!({"id": q.id, "track": q.track, "by": q.by, "votes": q.votes.len(), "voted": q.votes.contains(&viewer), "mine": q.by_user_id == viewer})).collect::<Vec<_>>(),
        "reactions": p.reactions.iter().map(|r| json!({"id": r.id, "emoji": r.emoji, "by": r.by, "age": t - r.at})).collect::<Vec<_>>(),
        "messages": p.messages.iter().map(|m| json!({"id": m.id, "by": m.by, "avatar_url": m.avatar_url, "text": m.text, "mine": m.user_id == viewer, "age": t - m.at})).collect::<Vec<_>>(),
        "skip": {"votes": p.skip_votes.len(), "needed": p.skip_needed(), "voted": p.skip_votes.contains(&viewer)},
        "open_controls": p.open_controls,
        "per_user": MAX_PER_USER,
        "commands": if viewer == p.host_user_id { p.commands.iter().map(|c| json!({"id": c.id, "action": c.action, "by": c.by})).collect::<Vec<_>>() } else { vec![] },
        "history": p.history,
        "version": p.version,
    })
}

impl Party {
    pub fn view(&self, viewer: i64, t: f64) -> Value {
        snapshot(self, viewer, t)
    }

    pub fn members_contains(&self, user_id: i64) -> bool {
        self.member(user_id).is_some()
    }

    pub fn touch_member(&mut self, user_id: i64) -> Res {
        self.touch(user_id)
    }

    pub fn set_state(&mut self, user_id: i64, track: Option<Value>, position: f64, paused: bool, t: f64) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte pilote la lecture.");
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
        self.paused = paused;
        self.paused_position = position.max(0.0);
        self.anchor = if paused { None } else { Some(t - position.max(0.0)) };
        if let Some(m) = self.member_mut(user_id) {
            m.last_seen = t;
        }
        self.version += 1;
        Ok(())
    }

    pub fn propose(&mut self, user_id: i64, track: Value) -> Res {
        self.touch(user_id)?;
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
        let (id, by) = (self.take_id(), self.name_of(user_id));
        self.reactions.push(Reaction { id, emoji: emoji.chars().take(8).collect(), by, at: now() });
        if self.reactions.len() > 30 {
            self.reactions.drain(..self.reactions.len() - 30);
        }
        self.version += 1;
        Ok(())
    }

    pub fn say(&mut self, user_id: i64, text: &str) -> Res {
        self.touch(user_id)?;
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_MESSAGE_LENGTH).collect();
        if text.is_empty() {
            return err(400, "Message vide.");
        }
        let (id, member) = (self.take_id(), self.member(user_id).cloned().expect("membre"));
        self.messages.push(Message { id, user_id, by: member.name, avatar_url: member.avatar_url, text, at: now() });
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
        self.version += 1;
        Ok(())
    }

    /// Contrôle partagé : un invité demande lecture, pause ou titre suivant.
    pub fn command(&mut self, user_id: i64, action: &str) -> Res {
        self.touch(user_id)?;
        if !COMMANDS.contains(&action) {
            return err(400, format!("Action inconnue : {action}"));
        }
        if user_id != self.host_user_id && !self.open_controls {
            return err(403, "L'hôte n'a pas ouvert le contrôle aux invités.");
        }
        let (id, by) = (self.take_id(), self.name_of(user_id));
        self.commands.push(Command { id, action: action.to_owned(), by, at: now() });
        self.version += 1;
        Ok(())
    }

    pub fn configure(&mut self, user_id: i64, open_controls: Option<bool>) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte règle la session.");
        }
        if let Some(v) = open_controls {
            self.open_controls = v;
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

    /// Retire un membre (et lui interdit de revenir). La session ne s'arrête pas : l'hôte ne peut pas se retirer lui-même.
    pub fn kick(&mut self, user_id: i64, member_id: i64) -> Res {
        if user_id != self.host_user_id {
            return err(403, "Seul l'hôte peut retirer quelqu'un.");
        }
        if member_id == user_id {
            return err(400, "Tu ne peux pas te retirer toi-même : quitte la session.");
        }
        if self.member(member_id).is_none() {
            return err(404, "Ce membre n'est plus dans la session.");
        }
        self.banned.insert(member_id);
        if self.remove_member(member_id) {
            self.skip_votes.remove(&member_id);
            self.version += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64, last_seen: f64) -> Member {
        Member { user_id: id, name: format!("m{id}"), avatar_url: None, last_seen }
    }

    fn party(host: i64, members: Vec<Member>) -> Party {
        Party { code: "ABCDE".into(), host_user_id: host, members, track: None, anchor: None, paused: true, paused_position: 0.0, queue: vec![], reactions: vec![], messages: vec![], commands: vec![], history: vec![], skip_votes: HashSet::new(), open_controls: false, banned: HashSet::new(), version: 0, next_id: 1 }
    }

    #[test]
    fn hote_silencieux_la_main_passe_au_plus_present() {
        let t = 1000.0;
        // Hôte muet depuis 200 s ; le membre 3 s'est signalé plus récemment que le 2 : il prend la main, l'hôte part.
        let mut all = vec![party(1, vec![member(1, t - 200.0), member(2, t - 10.0), member(3, t - 2.0)])];
        cleanup(&mut all, t);
        assert_eq!((all[0].host_user_id, all[0].members.len(), all[0].version), (3, 2, 1));
        // Plus personne d'autre : la session disparaît. Un invité muet depuis plus de 30 s n'est plus compté.
        let mut all = vec![party(1, vec![member(1, t - 200.0), member(2, t - 40.0)])];
        cleanup(&mut all, t);
        assert!(all.is_empty());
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
}
