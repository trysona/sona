//! « En train d'écouter » de chaque compte, pour l'onglet Amis (`app/services/presence.py`).
//! En mémoire seulement : un état de l'instant. Une entrée s'efface une fois le titre fini
//! (sa durée, plus une marge) ou quand l'app signale une pause.

use std::{collections::HashMap, sync::Mutex};

use chrono::{DateTime, Duration, Utc};

use crate::models::TrackInfo;

/// Durée retenue quand l'app n'envoie pas celle du titre.
const DEFAULT_DURATION: i64 = 300;
const GRACE_SECONDS: i64 = 30;

#[derive(Clone)]
pub struct NowPlaying {
    pub track: TrackInfo,
    pub started_at: DateTime<Utc>,
}

#[derive(Default)]
pub struct Presence {
    current: Mutex<HashMap<i64, NowPlaying>>,
}

impl Presence {
    /// Titre lancé (ou repris à `position_seconds`).
    pub fn set_playing(&self, user_id: i64, track: TrackInfo, position_seconds: f64) {
        let started_at = Utc::now() - Duration::milliseconds((position_seconds.max(0.0) * 1000.0) as i64);
        self.current.lock().unwrap().insert(user_id, NowPlaying { track, started_at });
    }

    pub fn clear(&self, user_id: i64) {
        self.current.lock().unwrap().remove(&user_id);
    }

    pub fn get(&self, user_id: i64) -> Option<NowPlaying> {
        self.get_at(user_id, Utc::now())
    }

    pub fn get_at(&self, user_id: i64, now: DateTime<Utc>) -> Option<NowPlaying> {
        let mut all = self.current.lock().unwrap();
        let entry = all.get(&user_id)?;
        let expires = entry.started_at + Duration::seconds(entry.track.duration_seconds.filter(|d| *d != 0).unwrap_or(DEFAULT_DURATION) + GRACE_SECONDS);
        if now > expires {
            all.remove(&user_id);
            return None;
        }
        Some(entry.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efface_apres_la_duree_plus_la_marge() {
        let p = Presence::default();
        let mut t = crate::models::TrackInfo { release_date: None, popularity: None, source: "x".into(), source_id: "1".into(), title: "T".into(), artist: "A".into(), album: None, year: None, duration_seconds: Some(100), cover_url: None, artist_source_id: None, album_source_id: None, preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: vec![] };
        p.set_playing(1, t.clone(), 0.0);
        assert!(p.get_at(1, Utc::now() + Duration::seconds(129)).is_some());
        assert!(p.get_at(1, Utc::now() + Duration::seconds(131)).is_none());
        assert!(p.get(1).is_none(), "l'entrée expirée est oubliée");
        t.duration_seconds = None; // 300 s par défaut
        p.set_playing(2, t, 60.0);
        assert!(p.get_at(2, Utc::now() + Duration::seconds(268)).is_some() && p.get_at(2, Utc::now() + Duration::seconds(272)).is_none());
    }
}
