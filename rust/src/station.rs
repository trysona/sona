//! Stations publiques : un seul programme pour tout le monde, 24 h/24. L'horloge est tenue ici : personne ne met en pause,
//! ne passe ni ne revient tout seul. Le programme est avancé à la demande (et toutes les quelques secondes) à partir de
//! l'heure de début du titre : il « tourne » donc même sans auditeur et après un redémarrage.
//!
//! Règles des votes :
//! - passer : plus de la moitié des auditeurs présents, deux voix au minimum, jamais dans les 20 premières secondes ;
//! - le suivant : trois titres tirés au sort, plus un « titre au choix » qui ne gagne qu'avec deux voix au moins ET plus que
//!   chacun des trois ; égalité entre les trois, ou aucune voix : tirage au sort ;
//! - le vote se ferme 10 s avant la fin du titre.
//!
//! Une soirée d'écoute est une station à rendez-vous : elle ouvre à `opens`, joue un album une fois, dans l'ordre, sans
//! vote ni saut ; chacun note les titres (1 à 5) et le classement reste affiché à la fin.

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
/// Une soirée d'écoute annoncée. La liste des titres sert à l'affichage avant la sortie ; l'audio vient de l'album Deezer.
pub struct Soiree {
    pub code: &'static str,
    pub title: &'static str,
    pub artist: &'static str,
    pub deezer_artist: &'static str,
    /// Heure d'ouverture (Unix).
    pub opens: f64,
    pub cover: &'static str,
    /// (titre, durée en secondes), tels qu'annoncés.
    pub tracks: &'static [(&'static str, u32)],
}

pub const SOIREES: [Soiree; 1] = [Soiree {
    code: "HRD",
    title: "hard",
    artist: "Ziak",
    deezer_artist: "7668530",
    opens: 1_801_177_200.0, // vendredi 29 janvier 2027, minuit à Paris
    cover: "https://is1-ssl.mzstatic.com/image/thumb/Music211/v4/55/b6/a4/55b6a490-4afa-cf85-494b-8bf07abfd9b5/ticket.vppoodhc.jpg/1000x1000bb.jpg",
    tracks: &[("CATWALK", 201), ("ZIAKZER", 120), ("NELLY & KELLY", 155), ("POISON", 164), ("IDF", 139), ("C ROCK", 173), ("TAUREAU", 137), ("COUPÉ", 189), ("KARTEL", 138), ("ÉMEUTE", 132), ("TROP PRÈS DE LA LUMIÈRE", 150), ("SKORPION", 131), ("AURA", 182)],
}];

pub fn soiree(code: &str) -> Option<&'static Soiree> {
    SOIREES.iter().find(|e| e.code.eq_ignore_ascii_case(code.trim()))
}

/// Heure d'ouverture, remplaçable pour une répétition en local : `SONA_SOIREE_ESSAI=<heure Unix>:<album Deezer>`.
pub fn rehearsal() -> Option<(f64, String)> {
    let raw = std::env::var("SONA_SOIREE_ESSAI").ok()?;
    let (at, album) = raw.split_once(':')?;
    Some((at.parse().ok()?, album.to_owned()))
}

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
    /// Soirée d'écoute : heure d'ouverture (0 pour une station permanente), reprise du code à chaque démarrage.
    #[serde(skip)]
    opens: f64,
    finished: bool,
    /// Soirée : notes de 1 à 5, par titre puis par personne.
    scores: HashMap<String, HashMap<i64, u8>>,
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
        self.choices = if self.is_soiree() { Vec::new() } else { self.draw(CHOICES) };
        self.version += 1;
    }

    pub fn is_soiree(&self) -> bool {
        self.opens > 0.0
    }

    /// Soirée : l'album dans l'ordre, une seule fois.
    fn tick_soiree(&mut self, t: f64) {
        if self.finished || t < self.opens || self.catalog.is_empty() {
            return;
        }
        if self.current.is_none() {
            // Album paru en retard : on commence maintenant, au premier titre, sans rien sauter.
            let at = if t - self.opens > 5.0 { t } else { self.opens };
            self.play(self.catalog[0].clone(), at);
        }
        loop {
            let current = self.current.as_ref().expect("titre");
            let end = self.started + duration(current);
            if t < end {
                return;
            }
            let after = self.catalog.iter().position(|tr| key(tr) == key(current)).map_or(self.catalog.len(), |i| i + 1);
            match self.catalog.get(after).cloned() {
                Some(next) => self.play(next, end),
                None => {
                    self.current = None;
                    self.finished = true;
                    self.version += 1;
                    return;
                }
            }
        }
    }

    /// Noter un titre déjà entendu ; 0 retire sa note.
    pub fn rate(&mut self, user_id: i64, wanted: &str, score: u8, t: f64) -> Res {
        self.require_listener(user_id, t)?;
        if !self.is_soiree() || !self.history.iter().any(|tr| key(tr) == wanted) {
            return err(409, "Ce titre n'est pas encore passé.");
        }
        if score > 5 {
            return err(422, "La note va de 1 à 5.");
        }
        let scores = self.scores.entry(wanted.to_owned()).or_default();
        if score == 0 {
            scores.remove(&user_id);
        } else {
            scores.insert(user_id, score);
        }
        self.version += 1;
        Ok(())
    }

    /// La soirée vue par `viewer` : état, compte à rebours et titres avec leurs notes.
    fn soiree_view(&self, viewer: i64, t: f64) -> Value {
        let Some(e) = soiree(&self.id) else { return Value::Null };
        let state = if self.finished { "finie" } else if self.current.is_some() { "direct" } else if t < self.opens { "avant" } else { "attente" };
        let playing = self.current.as_ref().map(key);
        // Avant le début : la liste annoncée ; ensuite : les titres réellement joués.
        let tracks: Vec<Value> = if self.current.is_none() && !self.finished {
            e.tracks.iter().map(|(title, d)| json!({"title": title, "duration_seconds": d})).collect()
        } else {
            self.catalog.iter().map(|tr| {
                let k = key(tr);
                let notes = self.scores.get(&k);
                let count = notes.map_or(0, HashMap::len);
                let sum: u32 = notes.map_or(0, |n| n.values().map(|v| u32::from(*v)).sum());
                json!({"key": k, "title": tr["title"], "duration_seconds": tr["duration_seconds"], "playing": playing.as_ref() == Some(&k),
                    "played": self.history.iter().any(|h| key(h) == k), "mine": notes.and_then(|n| n.get(&viewer)), "count": count,
                    "average": (count > 0).then(|| (f64::from(sum) / count as f64 * 10.0).round() / 10.0)})
            }).collect()
        };
        json!({"state": state, "title": e.title, "artist": e.artist, "cover": e.cover, "opens": self.opens, "starts_in": (self.opens - t).max(0.0), "tracks": tracks,
            "last": self.catalog.last()})
    }

    /// Met le programme à l'heure : ferme le vote, enchaîne, rattrape un arrêt du serveur.
    pub fn tick(&mut self, t: f64) {
        self.reactions.retain(|r| t - r.at <= REACTION_TTL);
        let before = self.listeners.len();
        self.listeners.retain(|m| t - m.last_seen <= PRESENT);
        if self.listeners.len() != before {
            self.version += 1;
        }
        if self.is_soiree() {
            return self.tick_soiree(t);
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
        if self.is_soiree() {
            return err(409, "Pendant une soirée, l'album passe dans l'ordre : pas de vote.");
        }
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
        if self.is_soiree() {
            return err(409, "Pendant une soirée, on écoute l'album en entier.");
        }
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
            "name": STATIONS.iter().find(|(id, _)| *id == self.id).map(|(_, n)| (*n).to_owned()).or_else(|| soiree(&self.id).map(|e| format!("{} · {}", e.artist, e.title))),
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
            "soiree": self.is_soiree().then(|| self.soiree_view(viewer, t)),
        })
    }
}

pub struct Stations(Mutex<Vec<Station>>);

impl Default for Stations {
    fn default() -> Self {
        let rehearsal = rehearsal();
        let permanent = STATIONS.iter().map(|(id, _)| Station { id: (*id).to_owned(), ..Default::default() });
        let events = SOIREES.iter().map(|e| Station { id: e.code.to_owned(), opens: rehearsal.as_ref().map_or(e.opens, |(at, _)| *at), ..Default::default() });
        Stations(Mutex::new(permanent.chain(events).collect()))
    }
}

impl Stations {
    pub fn exists(&self, code: &str) -> bool {
        STATIONS.iter().any(|(id, _)| id.eq_ignore_ascii_case(code.trim())) || soiree(code).is_some()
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
            s.scores.values_mut().for_each(|n| {
                n.remove(&user_id);
            });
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
                let opens = s.opens;
                *s = old;
                s.opens = opens;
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
    fn la_soiree_ouvre_a_l_heure_joue_l_album_une_fois_et_classe_les_titres() {
        let catalog: Vec<Value> = (0..3).map(|i| json!({"source": "deezer", "source_id": i.to_string(), "title": format!("t{i}"), "duration_seconds": 100})).collect();
        let mut s = Station { id: "HRD".into(), opens: 1000.0, catalog, ..Default::default() };
        s.tick(900.0);
        assert!(s.current.is_none());
        let before = s.view(1, 900.0);
        assert_eq!((before["soiree"]["state"].as_str(), before["soiree"]["starts_in"].as_f64()), (Some("avant"), Some(100.0)));
        s.tick(1003.0);
        assert_eq!(s.started, 1000.0); // à l'heure pile
        join(&mut s, &[1, 2], 1003.0);
        assert_eq!(s.vote_skip(1, 1003.0).unwrap_err().0, 409);
        assert_eq!(s.vote(1, "deezer:1", 1003.0).unwrap_err().0, 409);
        assert_eq!(s.rate(1, "deezer:2", 5, 1003.0).unwrap_err().0, 409); // pas encore passé
        s.rate(1, "deezer:0", 4, 1003.0).unwrap();
        s.rate(2, "deezer:0", 5, 1003.0).unwrap();
        assert_eq!(s.view(1, 1003.0)["soiree"]["tracks"][0]["average"].as_f64(), Some(4.5));
        s.tick(1150.0);
        assert_eq!(key(s.current.as_ref().unwrap()), "deezer:1");
        s.tick(1301.0);
        s.tick(5000.0); // ne recommence pas
        assert!(s.current.is_none() && s.finished);
        assert_eq!(s.view(1, 5000.0)["soiree"]["state"], "finie");

        let mut late = Station { id: "HRD".into(), opens: 1000.0, ..Default::default() };
        late.tick(1200.0);
        assert_eq!(late.view(1, 1200.0)["soiree"]["state"], "attente");
        late.catalog = s.catalog.clone();
        late.tick(1900.0);
        assert_eq!((key(late.current.as_ref().unwrap()), late.started), ("deezer:0".to_owned(), 1900.0));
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
