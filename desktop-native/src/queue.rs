//! La file de lecture, avec les règles de la page web : « répéter » rejoue le titre à sa fin naturelle,
//! « précédent » revient au début au-delà de 3 s, « aléatoire » mélange ce qui reste à venir.

use crate::api::Track;

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Reprendre le titre en cours au début.
    Replay,
    /// Jouer le titre à ce rang.
    Play(usize),
    Stop,
}

#[derive(Default)]
pub struct Queue {
    tracks: Vec<Track>,
    index: usize,
    /// L'ordre d'avant le mélange.
    ordered: Option<Vec<Track>>,
    pub shuffle: bool,
    pub repeat: bool,
    /// La station qui alimente la file ; toute nouvelle file l'oublie.
    pub radio: Option<String>,
}

fn same(a: &Track, b: &Track) -> bool {
    a.source == b.source && a.source_id == b.source_id
}

/// Mélange de Fisher-Yates ; `draw(n)` rend un nombre de 0 à n - 1.
fn mix(tracks: &mut [Track], mut draw: impl FnMut(usize) -> usize) {
    for i in (1..tracks.len()).rev() {
        tracks.swap(i, draw(i + 1).min(i));
    }
}

fn random(n: usize) -> usize {
    (getrandom::u64().unwrap_or(0) % n.max(1) as u64) as usize
}

impl Queue {
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn current(&self) -> Option<&Track> {
        self.tracks.get(self.index)
    }

    /// Nouvelle liste à jouer à partir de `index`.
    /// La radio à relancer quand il ne reste plus que deux titres à venir.
    pub fn refill(&self) -> Option<String> {
        self.radio.clone().filter(|_| self.index + 3 >= self.tracks.len())
    }

    /// Ajoute les titres d'un nouveau tirage qui ne sont pas déjà dans la file.
    pub fn extend_new(&mut self, tracks: Vec<Track>) {
        for track in tracks {
            if !self.tracks.iter().any(|t| same(t, &track)) {
                self.append(track);
            }
        }
    }

    pub fn set(&mut self, tracks: Vec<Track>, index: usize) {
        self.radio = None;
        self.index = index.min(tracks.len().saturating_sub(1));
        self.tracks = tracks;
        self.ordered = None;
        if self.shuffle {
            self.shuffle_upcoming();
        }
    }

    fn shuffle_upcoming(&mut self) {
        self.ordered = Some(self.tracks.clone());
        let from = (self.index + 1).min(self.tracks.len());
        mix(&mut self.tracks[from..], random);
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if on {
            self.shuffle_upcoming();
        } else if let Some(ordered) = self.ordered.take() {
            let current = self.current().cloned();
            self.tracks = ordered;
            self.index = current.and_then(|c| self.tracks.iter().position(|t| same(t, &c))).unwrap_or(0);
        }
    }

    /// Juste après le titre en cours.
    pub fn insert_next(&mut self, track: Track) {
        let at = if self.tracks.is_empty() { 0 } else { self.index + 1 };
        if let Some(ordered) = self.ordered.as_mut() {
            ordered.push(track.clone());
        }
        self.tracks.insert(at, track);
    }

    pub fn append(&mut self, track: Track) {
        if let Some(ordered) = self.ordered.as_mut() {
            ordered.push(track.clone());
        }
        self.tracks.push(track);
    }

    /// Retire un titre, jamais celui en cours.
    pub fn remove(&mut self, index: usize) {
        if index >= self.tracks.len() || index == self.index {
            return;
        }
        let gone = self.tracks.remove(index);
        if let Some(ordered) = self.ordered.as_mut() {
            if let Some(at) = ordered.iter().position(|t| same(t, &gone)) {
                ordered.remove(at);
            }
        }
        if index < self.index {
            self.index -= 1;
        }
    }

    /// Ne garde que les titres acceptés. `true` : celui en cours est parti.
    pub fn keep(&mut self, wanted: impl Fn(&Track) -> bool) -> bool {
        let lost = self.current().is_some_and(|t| !wanted(t));
        let before = self.tracks.iter().take(self.index).filter(|t| wanted(t)).count();
        self.tracks.retain(&wanted);
        if let Some(ordered) = self.ordered.as_mut() {
            ordered.retain(&wanted);
        }
        self.index = before.min(self.tracks.len().saturating_sub(1));
        lost
    }

    /// Remplace les fiches des titres présents dans `fresh` (noms d'un CD arrivés après coup).
    pub fn refresh(&mut self, fresh: &[Track]) {
        for track in self.tracks.iter_mut().chain(self.ordered.iter_mut().flatten()) {
            if let Some(new) = fresh.iter().find(|f| same(f, track)) {
                track.clone_from(new);
            }
        }
    }

    pub fn jump(&mut self, index: usize) -> bool {
        let ok = index < self.tracks.len();
        if ok {
            self.index = index;
        }
        ok
    }

    /// `natural` : le titre s'est fini tout seul.
    pub fn next(&self, natural: bool) -> Step {
        if self.repeat && natural {
            Step::Replay
        } else if self.index + 1 < self.tracks.len() {
            Step::Play(self.index + 1)
        } else {
            Step::Stop
        }
    }

    pub fn previous(&self, position: f64) -> Step {
        if position > 3.0 || self.index == 0 {
            Step::Replay
        } else {
            Step::Play(self.index - 1)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn titres_retires_et_renommes() {
        let t = |id: &str| crate::api::Track { source: "d".into(), source_id: id.into(), ..Default::default() };
        let mut q = super::Queue::default();
        q.set(vec![t("1"), t("2"), t("3"), t("4")], 2);
        assert!(!q.keep(|t| t.source_id != "1"));
        assert_eq!((q.index(), q.current().unwrap().source_id.as_str()), (1, "3"));
        let mut named = t("3");
        named.title = "Nom".into();
        q.refresh(&[named]);
        assert_eq!(q.current().unwrap().title, "Nom");
        assert!(q.keep(|t| t.source_id != "3"));
        assert_eq!(q.tracks().len(), 2);
        assert!(q.keep(|_| false));
        assert!(q.current().is_none());
    }

    #[test]
    fn radio_sans_fin() {
        let t = |id: &str| crate::api::Track { source: "d".into(), source_id: id.into(), ..Default::default() };
        let mut q = super::Queue::default();
        q.set(vec![t("1"), t("2"), t("3"), t("4")], 0);
        q.radio = Some("7".into());
        assert_eq!(q.refill(), None);
        q.jump(1);
        assert_eq!(q.refill().as_deref(), Some("7"));
        q.extend_new(vec![t("4"), t("5")]);
        assert_eq!(q.tracks().len(), 5);
        q.set(vec![t("9")], 0);
        assert_eq!(q.refill(), None);
    }

    use super::*;

    fn tracks(n: usize) -> Vec<Track> {
        (0..n).map(|i| Track { source: "d".into(), source_id: i.to_string(), ..Default::default() }).collect()
    }

    #[test]
    fn suivant_precedent_repeter() {
        let mut q = Queue::default();
        q.set(tracks(3), 1);
        assert_eq!(q.next(true), Step::Play(2));
        assert_eq!(q.previous(1.0), Step::Play(0));
        assert_eq!(q.previous(10.0), Step::Replay);
        q.repeat = true;
        assert_eq!(q.next(true), Step::Replay);
        assert_eq!(q.next(false), Step::Play(2));
        assert!(q.jump(2) && !q.jump(3));
        assert_eq!(q.next(false), Step::Stop);
    }

    #[test]
    fn ajouter_et_retirer() {
        let mut q = Queue::default();
        q.append(tracks(1)[0].clone());
        q.set(tracks(3), 1);
        q.insert_next(Track { source_id: "x".into(), ..Default::default() });
        q.append(Track { source_id: "y".into(), ..Default::default() });
        assert_eq!(q.tracks().iter().map(|t| t.source_id.as_str()).collect::<Vec<_>>(), ["0", "1", "x", "2", "y"]);
        q.remove(0);
        q.remove(0); // celui en cours reste
        assert_eq!((q.index(), q.current().unwrap().source_id.as_str(), q.tracks().len()), (0, "1", 4));
    }

    #[test]
    fn aleatoire_garde_le_titre_en_cours_et_se_defait() {
        let mut q = Queue::default();
        q.set(tracks(40), 2);
        q.set_shuffle(true);
        assert_eq!(q.current().unwrap().source_id, "2");
        assert_eq!(q.tracks()[..3].iter().map(|t| t.source_id.as_str()).collect::<Vec<_>>(), ["0", "1", "2"]);
        let mut ids: Vec<usize> = q.tracks().iter().map(|t| t.source_id.parse().unwrap()).collect();
        assert_ne!(ids, (0..40).collect::<Vec<_>>());
        ids.sort_unstable();
        assert_eq!(ids, (0..40).collect::<Vec<_>>());
        q.jump(10);
        let playing = q.current().unwrap().source_id.clone();
        q.set_shuffle(false);
        assert_eq!(q.current().unwrap().source_id, playing);
        assert_eq!(q.index().to_string(), playing);
    }
}
