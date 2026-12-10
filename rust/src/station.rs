//! Stations publiques : un seul programme pour tout le monde, 24 h/24. L'horloge est tenue ici : personne ne met en pause,
//! ne passe ni ne revient tout seul. Le programme est avancé à la demande (et toutes les quelques secondes) à partir de
//! l'heure de début du titre : il « tourne » donc même sans auditeur et après un redémarrage.
//!
//! Règles des votes :
//! - passer : plus de la moitié des auditeurs présents, deux voix au minimum, jamais dans les 20 premières secondes ;
//! - le suivant : trois titres tirés au sort, plus un « titre au choix » qui ne gagne qu'avec deux voix au moins ET plus que
//!   chacun des trois ; égalité entre les trois, ou aucune voix : tirage au sort ;
//! - le vote se ferme 10 s avant la fin du titre.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};

use rand::{RngExt, seq::SliceRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    device_login::now,
    party::{Member, Message, PRESENT, PartyError, Reaction, clean_message, throttle_reaction, track_key},
};

/// (identifiant, nom affiché). Le répertoire de chaque station est chargé par `routes/station.rs`.
pub const STATIONS: [(&str, &str); 1] = [("PNL", "100 % PNL")];
const CHOICES: usize = 3;
const LOCK_BEFORE_END: f64 = 10.0;
const NO_SKIP_BEFORE: f64 = 20.0;
const DEFAULT_DURATION: f64 = 210.0;
const MAX_MESSAGES: usize = 50;
const REACTION_TTL: f64 = 12.0;

type Res<T = ()> = Result<T, PartyError>;

fn err<T>(status: u16, message: &str) -> Res<T> {
    Err(PartyError(status, message.into()))
}

/// Identifiant d'un titre dans les votes.
pub fn key(track: &Value) -> String {
    let (source, id) = track_key(track).unwrap_or_default();
    format!("{}:{id}", source.as_str().unwrap_or(""))
}

fn duration(track: &Value) -> f64 {
    track["duration_seconds"].as_f64().filter(|d| *d > 30.0).unwrap_or(DEFAULT_DURATION)
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Station {
    pub id: String,
    pub catalog: Vec<Value>,
    current: Option<Value>,
    started: f64,
    /// Derniers titres passés (clés), pour ne pas tourner en rond.
    recent: Vec<String>,
    history: Vec<Value>,
    choices: Vec<Value>,
    /// Une voix par personne pour le suivant (clé du titre).
    votes: HashMap<i64, String>,
    skip_votes: HashSet<i64>,
    /// Suivant arrêté à la fermeture du vote.
    next: Option<Value>,
    messages: Vec<Message>,
    muted: HashSet<i64>,
    next_id: i64,
    version: i64,
    #[serde(skip)]
    listeners: Vec<Member>,
    #[serde(skip)]
    reactions: Vec<Reaction>,
}

impl Station {
    fn present(&self, t: f64) -> usize {
        self.listeners.iter().filter(|m| t - m.last_seen <= PRESENT).count()
    }

    fn is_present(&self, user_id: i64, t: f64) -> bool {
        self.listeners.iter().any(|m| m.user_id == user_id && t - m.last_seen <= PRESENT)
    }

    fn skip_needed(&self, t: f64) -> usize {
        2.max(self.present(t) / 2 + 1)
    }

    fn take_id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }

    fn find(&self, wanted: &str) -> Option<&Value> {
        self.catalog.iter().find(|tr| key(tr) == wanted)
    }

    /// Voix par titre, des seuls auditeurs encore là.
    fn tally(&self, t: f64) -> HashMap<&str, usize> {
        let mut count = HashMap::new();
        for (user, k) in &self.votes {
            if self.is_present(*user, t) {
                *count.entry(k.as_str()).or_insert(0) += 1;
            }
        }
        count
    }

    /// Le « titre au choix » en tête : hors des trois propositions.
    fn wildcard(&self, t: f64) -> Option<(String, usize)> {
        let offered: Vec<String> = self.choices.iter().map(key).collect();
        let mut best: Vec<(&str, usize)> = self.tally(t).into_iter().filter(|(k, _)| !offered.iter().any(|o| o == k)).collect();
        best.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        best.first().map(|(k, n)| ((*k).to_owned(), *n))
    }

    fn winner(&self, t: f64) -> Option<Value> {
        let count = self.tally(t);
        let votes = |tr: &Value| count.get(key(tr).as_str()).copied().unwrap_or(0);
        let top = self.choices.iter().map(votes).max().unwrap_or(0);
        if let Some((k, n)) = self.wildcard(t) {
            if n >= 2 && n > top {
                return self.find(&k).cloned();
            }
        }
        let tied: Vec<&Value> = self.choices.iter().filter(|tr| votes(tr) == top).collect();
        if tied.is_empty() { self.draw(1).pop() } else { Some(tied[rand::rng().random_range(0..tied.len())].clone()) }
    }

    /// `n` titres au hasard, hors titre en cours et titres récents.
    fn draw(&self, n: usize) -> Vec<Value> {
        let current = self.current.as_ref().map(key);
        let fresh = |skip_recent: bool| -> Vec<&Value> {
            self.catalog.iter().filter(|tr| Some(key(tr)) != current && !(skip_recent && self.recent.contains(&key(tr)))).collect()
        };
        let mut pool = fresh(true);
        if pool.len() < n {
            pool = fresh(false);
        }
        if pool.is_empty() {
            pool = self.catalog.iter().collect();
        }
        pool.shuffle(&mut rand::rng());
        pool.into_iter().take(n).cloned().collect()
    }

    fn play(&mut self, track: Value, at: f64) {
        self.recent.insert(0, key(&track));
        self.recent.truncate((self.catalog.len() / 2).min(40));
        self.history.insert(0, track.clone());
        self.history.truncate(20);
        self.current = Some(track);
        self.started = at;
        self.next = None;
        self.votes.clear();
        self.skip_votes.clear();
        self.choices = self.draw(CHOICES);
        self.version += 1;
    }

    /// Met le programme à l'heure : ferme le vote, enchaîne, rattrape un arrêt du serveur.
    pub fn tick(&mut self, t: f64) {
        self.reactions.retain(|r| t - r.at <= REACTION_TTL);
        let before = self.listeners.len();
        self.listeners.retain(|m| t - m.last_seen <= PRESENT);
        if self.listeners.len() != before {
            self.version += 1;
        }
        if self.catalog.is_empty() {
            return;
        }
        if self.current.is_none() {
            let first = self.draw(1).pop().expect("répertoire non vide");
            self.play(first, t);
        }
        // Serveur arrêté très longtemps : inutile de rejouer des jours de programme.
        if t - self.started > 24.0 * 3600.0 {
            self.started = t - 24.0 * 3600.0;
        }
        loop {
            let end = self.started + duration(self.current.as_ref().expect("titre"));
            if t < end - LOCK_BEFORE_END {
                return;
            }
            if self.next.is_none() {
                self.next = self.winner(t);
                self.version += 1;
            }
            if t < end {
                return;
            }
            let Some(next) = self.next.take() else { return };
            self.play(next, end);
        }
    }

    pub fn listen(&mut self, member: Member) {
        match self.listeners.iter_mut().find(|m| m.user_id == member.user_id) {
            Some(m) => m.last_seen = member.last_seen,
            None => {
                self.listeners.push(member);
                self.version += 1;
            }
        }
    }

    pub fn leave(&mut self, user_id: i64) {
        let before = self.listeners.len();
        self.listeners.retain(|m| m.user_id != user_id);
        if self.listeners.len() != before {
            self.votes.remove(&user_id);
            self.skip_votes.remove(&user_id);
            self.version += 1;
        }
    }

    fn require_listener(&self, user_id: i64, t: f64) -> Res {
        if self.is_present(user_id, t) { Ok(()) } else { err(403, "Écoute la station pour participer.") }
    }

    /// Voter pour le suivant ; revoter pour le même titre retire sa voix.
    pub fn vote(&mut self, user_id: i64, wanted: &str, t: f64) -> Res {
        self.require_listener(user_id, t)?;
        if self.next.is_some() {
            return err(409, "Le vote est fermé : le titre suivant est choisi.");
        }
        let Some(track) = self.find(wanted) else { return err(404, "Ce titre n'est pas au répertoire de la station.") };
        if self.current.as_ref().map(key) == Some(key(track)) {
            return err(409, "Ce titre passe en ce moment.");
        }
        let offered = self.choices.iter().any(|c| key(c) == wanted);
        if !offered && self.recent.iter().take(5).any(|r| r == wanted) {
            return err(409, "Ce titre vient de passer.");
        }
        if self.votes.get(&user_id).is_some_and(|k| k == wanted) {
            self.votes.remove(&user_id);
        } else {
            self.votes.insert(user_id, wanted.to_owned());
        }
        self.version += 1;
        Ok(())
    }

    pub fn vote_skip(&mut self, user_id: i64, t: f64) -> Res {
        self.require_listener(user_id, t)?;
        if !self.skip_votes.remove(&user_id) {
            self.skip_votes.insert(user_id);
        }
        self.version += 1;
        self.apply_skip(t);
        Ok(())
    }

    /// Passe si les voix y sont (revu aussi au fil du temps : la 20e seconde atteinte, des auditeurs partis).
    pub fn apply_skip(&mut self, t: f64) {
        let voters = self.skip_votes.iter().filter(|u| self.is_present(**u, t)).count();
        if self.current.is_some() && voters >= self.skip_needed(t) && t - self.started >= NO_SKIP_BEFORE {
            if let Some(next) = self.next.take().or_else(|| self.winner(t)) {
                self.play(next, t);
            }
        }
    }

    pub fn react(&mut self, user_id: i64, name: &str, emoji: &str, t: f64) -> Res {
        self.require_listener(user_id, t)?;
        throttle_reaction(&self.reactions, user_id)?;
        let id = self.take_id();
        self.reactions.push(Reaction { id, emoji: emoji.chars().take(8).collect(), by: name.to_owned(), at: t, user_id });
        if self.reactions.len() > 60 {
            self.reactions.drain(..self.reactions.len() - 60);
        }
        self.version += 1;
        Ok(())
    }

    pub fn say(&mut self, user_id: i64, text: &str, t: f64) -> Res {
        self.require_listener(user_id, t)?;
        if self.muted.contains(&user_id) {
            return err(403, "La modération a coupé ton chat sur cette station.");
        }
        let text = clean_message(&self.messages, user_id, text)?;
        let id = self.take_id();
        let member = self.listeners.iter().find(|m| m.user_id == user_id).cloned().expect("auditeur");
        self.messages.push(Message { id, user_id, by: member.name, avatar_url: member.avatar_url, text, at: t, uid: member.uid });
        if self.messages.len() > MAX_MESSAGES {
            self.messages.drain(..self.messages.len() - MAX_MESSAGES);
        }
        self.version += 1;
        Ok(())
    }

    pub fn delete_message(&mut self, message_id: i64) -> Res {
        let before = self.messages.len();
        self.messages.retain(|m| m.id != message_id);
        if self.messages.len() == before {
            return err(404, "Message introuvable.");
        }
        self.version += 1;
        Ok(())
    }

    /// Modération : couper (ou rendre) le chat d'une personne et retirer ses messages.
    pub fn mute(&mut self, user_id: i64, muted: bool) {
        if muted {
            self.muted.insert(user_id);
            self.messages.retain(|m| m.user_id != user_id);
        } else {
            self.muted.remove(&user_id);
        }
        self.version += 1;
    }

    pub fn user_of(&self, uid: Option<&str>) -> Option<i64> {
        let uid = uid?;
        let found = self.listeners.iter().find(|m| m.uid.as_deref() == Some(uid)).map(|m| m.user_id);
        found.or_else(|| self.messages.iter().find(|m| m.uid.as_deref() == Some(uid)).map(|m| m.user_id))
    }

    pub fn view(&self, viewer: i64, t: f64) -> Value {
        let count = self.tally(t);
        let mine = self.votes.get(&viewer);
        let choice = |tr: &Value| json!({"key": key(tr), "track": tr, "votes": count.get(key(tr).as_str()).copied().unwrap_or(0), "voted": mine == Some(&key(tr))});
        json!({
            "code": self.id,
            "name": STATIONS.iter().find(|(id, _)| *id == self.id).map(|(_, n)| *n),
            "track": self.current,
            "position": if self.current.is_some() { (t - self.started).max(0.0) } else { 0.0 },
            "server_time": t,
            "listeners": self.present(t),
            "members": self.listeners.iter().map(|m| json!({"id": m.user_id, "uid": m.uid, "name": m.name, "avatar_url": m.avatar_url, "is_me": m.user_id == viewer, "muted": self.muted.contains(&m.user_id)})).collect::<Vec<_>>(),
            "choices": self.choices.iter().map(choice).collect::<Vec<_>>(),
            "wildcard": self.wildcard(t).and_then(|(k, _)| self.find(&k)).map(choice),
            "closes_in": self.current.as_ref().map(|tr| (self.started + duration(tr) - LOCK_BEFORE_END - t).max(0.0)),
            "next": self.next,
            "skip": {"votes": self.skip_votes.iter().filter(|u| self.is_present(**u, t)).count(), "needed": self.skip_needed(t), "voted": self.skip_votes.contains(&viewer), "wait": (self.started + NO_SKIP_BEFORE - t).max(0.0)},
            "reactions": self.reactions.iter().map(|r| json!({"id": r.id, "emoji": r.emoji, "by": r.by, "age": t - r.at})).collect::<Vec<_>>(),
            "messages": self.messages.iter().map(|m| json!({"id": m.id, "uid": m.uid, "user_id": m.user_id, "by": m.by, "avatar_url": m.avatar_url, "text": m.text, "mine": m.user_id == viewer, "age": t - m.at})).collect::<Vec<_>>(),
            "history": self.history.iter().skip(1).collect::<Vec<_>>(),
            "catalog_size": self.catalog.len(),
            "version": self.version,
        })
    }
}

pub struct Stations(Mutex<Vec<Station>>);

impl Default for Stations {
    fn default() -> Self {
        Stations(Mutex::new(STATIONS.iter().map(|(id, _)| Station { id: (*id).to_owned(), ..Default::default() }).collect()))
    }
}

impl Stations {
    pub fn exists(&self, code: &str) -> bool {
        STATIONS.iter().any(|(id, _)| id.eq_ignore_ascii_case(code.trim()))
    }

    /// La station mise à l'heure, puis `f` ; `404` si elle n'existe pas.
    pub fn with<R>(&self, code: &str, f: impl FnOnce(&mut Station, f64) -> Res<R>) -> Res<R> {
        let t = now();
        let mut all = self.0.lock().unwrap();
        let Some(s) = all.iter_mut().find(|s| s.id.eq_ignore_ascii_case(code.trim())) else { return err(404, "Station introuvable.") };
        s.tick(t);
        s.apply_skip(t);
        f(s, t)
    }

    /// Compte supprimé : plus de présence, de voix ni de messages.
    pub fn forget(&self, user_id: i64) {
        for s in self.0.lock().unwrap().iter_mut() {
            s.leave(user_id);
            s.messages.retain(|m| m.user_id != user_id);
        }
    }

    pub fn dump(&self) -> String {
        let t = now();
        let mut all = self.0.lock().unwrap();
        all.iter_mut().for_each(|s| s.tick(t));
        serde_json::to_string(&*all).unwrap_or_default()
    }

    pub fn restore(&self, raw: &str) {
        let Ok(saved) = serde_json::from_str::<Vec<Station>>(raw) else { return };
        let mut all = self.0.lock().unwrap();
        for old in saved {
            if let Some(s) = all.iter_mut().find(|s| s.id == old.id) {
                *s = old;
            }
        }
    }

    pub async fn wait_change(&self, code: &str, since: i64, timeout: f64) {
        let deadline = now() + timeout.clamp(0.0, 25.0);
        while self.with(code, |s, _| Ok(s.version)).is_ok_and(|v| v == since) && now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station() -> Station {
        let catalog = (0..20).map(|i| json!({"source": "deezer", "source_id": i.to_string(), "duration_seconds": 100})).collect();
        Station { id: "PNL".into(), catalog, ..Default::default() }
    }

    fn join(s: &mut Station, ids: &[i64], t: f64) {
        for &id in ids {
            s.listen(Member { user_id: id, name: format!("m{id}"), avatar_url: None, last_seen: t, uid: None });
        }
    }

    #[test]
    fn tourne_sans_personne_et_apres_un_redemarrage() {
        let mut s = station();
        s.tick(1000.0);
        let first = s.current.clone();
        s.tick(1099.0);
        assert_eq!(s.current, first);
        s.tick(1000.0 + 100.0 * 50.0 + 30.0);
        assert_eq!(s.started, 6000.0); // 50 titres plus tard, sans décalage
        assert_eq!(s.history.len(), 20);
    }

    #[test]
    fn passer_demande_deux_voix_et_vingt_secondes() {
        let mut s = station();
        s.tick(1000.0);
        let first = s.current.clone();
        join(&mut s, &[1], 1030.0);
        s.vote_skip(1, 1030.0).unwrap();
        assert_eq!(s.current, first); // seul : on ne passe pas
        join(&mut s, &[2, 3], 1030.0);
        s.vote_skip(2, 1010.0).unwrap();
        assert_eq!(s.current, first); // 2 voix sur 3, mais avant la 20e seconde
        s.apply_skip(1030.0);
        assert_ne!(s.current, first);
        assert_eq!(s.started, 1030.0);
    }

    #[test]
    fn le_titre_au_choix_demande_un_accord() {
        let mut s = station();
        s.tick(1000.0);
        join(&mut s, &[1, 2, 3], 1050.0);
        let offered: Vec<String> = s.choices.iter().map(key).collect();
        let other = s.catalog.iter().map(key).find(|k| !offered.contains(k) && !s.recent.contains(k)).unwrap();
        s.vote(1, &other, 1050.0).unwrap();
        s.vote(2, &offered[1], 1050.0).unwrap();
        assert_eq!(key(&s.winner(1050.0).unwrap()), offered[1]); // une seule voix : il ne passe pas
        s.vote(3, &other, 1050.0).unwrap();
        assert_eq!(key(&s.winner(1050.0).unwrap()), other);
        s.listen(Member { user_id: 3, name: "m3".into(), avatar_url: None, last_seen: 1085.0, uid: None });
        join(&mut s, &[1, 2], 1085.0);
        s.tick(1091.0); // vote fermé 10 s avant la fin
        assert_eq!(s.vote(1, &offered[0], 1091.0).unwrap_err().0, 409);
        s.tick(1101.0);
        assert_eq!(key(s.current.as_ref().unwrap()), other);
    }
}
