//! L'écoute en cours : comptée dans l'historique (et Last.fm, via le serveur) à la moitié du titre
//! ou à 4 minutes, comme partout dans Sona.

use serde_json::{json, Value};

use crate::api::Track;

/// Au-delà, ce n'est pas de la lecture mais un déplacement dans le titre.
const JUMP: f64 = 1.5;

pub struct Listening {
    track: Track,
    started_at: String,
    listened: f64,
    position: f64,
    counted: bool,
}

/// `AAAA-MM-JJTHH:MM:SSZ` à partir des secondes depuis 1970.
pub fn utc(seconds: u64) -> String {
    let (days, rest) = ((seconds / 86_400) as i64, seconds % 86_400);
    // Calendrier grégorien à partir du nombre de jours (algorithme « civil_from_days »).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

fn now() -> String {
    utc(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

/// La fiche d'un titre telle que le serveur l'attend.
fn fields(t: &Track) -> Value {
    json!({
        "title": t.title, "artist": t.artist, "album": t.album, "source": t.source, "source_id": t.source_id,
        "cover_url": t.cover_url, "artist_source_id": t.artist_source_id, "album_source_id": t.album_source_id,
    })
}

impl Listening {
    pub fn new(track: Track) -> Listening {
        Listening { track, started_at: now(), listened: 0.0, position: 0.0, counted: false }
    }

    /// « En train d'écouter » (amis, Last.fm) : corps de `/plays/now`.
    pub fn now_playing(&self) -> Value {
        let mut body = fields(&self.track);
        body["duration_seconds"] = self.track.duration_seconds.into();
        body["position_seconds"] = self.position.into();
        body
    }

    /// À chaque relevé de lecture. Rend le corps de `/plays` quand l'écoute est à compter.
    pub fn tick(&mut self, position: f64, duration: f64, playing: bool) -> Option<Value> {
        let delta = position - self.position;
        self.position = position;
        // Rejoué depuis le début : une nouvelle écoute.
        if self.counted && delta < -JUMP && position < 1.0 {
            (self.listened, self.counted, self.started_at) = (0.0, false, now());
        }
        if playing && delta > 0.0 && delta < JUMP {
            self.listened += delta;
        }
        if self.counted || duration <= 30.0 || self.listened < (duration / 2.0).min(240.0) {
            return None;
        }
        self.counted = true;
        let mut play = fields(&self.track);
        play["duration_seconds"] = (duration.round() as i64).into();
        play["listened_seconds"] = (self.listened.round() as i64).into();
        play["played_at"] = self.started_at.clone().into();
        Some(json!({ "plays": [play] }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(utc(1_796_480_000), "2026-12-05T14:13:20Z");
    }

    #[test]
    fn comptee_une_fois_a_la_moitie_sans_les_sauts() {
        let mut l = Listening::new(Track { source: "d".into(), source_id: "1".into(), title: "T".into(), ..Default::default() });
        // Un saut à 90 s ne compte pas comme de l'écoute.
        assert!(l.tick(90.0, 100.0, true).is_none());
        let mut found = Vec::new();
        for i in 0..200 {
            found.extend(l.tick(i as f64 * 0.5, 100.0, true));
        }
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["plays"][0]["listened_seconds"], 50);
        // En pause : rien ne s'ajoute.
        let mut p = Listening::new(Track::default());
        assert!((0..300).all(|i| p.tick(i as f64 * 0.5, 100.0, false).is_none()));
    }
}
