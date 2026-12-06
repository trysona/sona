//! Paroles : celles du serveur, avec la ligne chantée.

use serde::{Deserialize, Serialize};

use crate::api::{self, encode, ApiError, Track};

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
pub struct Line {
    #[serde(default)]
    pub time: Option<f64>,
    #[serde(default)]
    pub text: String,
    /// Le reste (mots horodatés…) : transmis tel quel à la vue « En lecture ».
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
pub struct Lyrics {
    #[serde(default)]
    pub synced: bool,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default)]
    pub lines: Vec<Line>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Lyrics {
    /// Rang de la ligne chantée à `position`, ou -1.
    pub fn current(&self, position: f64) -> i32 {
        if !self.synced {
            return -1;
        }
        self.lines.iter().rposition(|l| l.time.is_some_and(|t| t <= position + 0.2)).map_or(-1, |i| i as i32)
    }

    /// Ce qu'on dit quand il n'y a pas de texte à montrer.
    pub fn status(&self) -> &'static str {
        if self.instrumental {
            "Instrumental."
        } else if self.lines.is_empty() {
            "Pas de paroles pour ce titre."
        } else {
            ""
        }
    }
}

fn path(t: &Track) -> String {
    let mut path = format!("/lyrics?title={}&artist={}", encode(&t.title), encode(&t.artist));
    if let Some(album) = t.album.as_deref().filter(|a| !a.is_empty()) {
        path.push_str(&format!("&album={}", encode(album)));
    }
    if let Some(duration) = t.duration_seconds.filter(|d| *d > 0) {
        path.push_str(&format!("&duration={duration}"));
    }
    path
}

pub async fn fetch(track: &Track, token: &str) -> Result<Lyrics, ApiError> {
    api::get(&path(track), token).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligne_chantee_et_adresse() {
        let l: Lyrics = serde_json::from_str(r#"{"synced":true,"lines":[{"time":1.0,"text":"a"},{"time":null,"text":""},{"time":4.0,"text":"b"}],"sync":"line"}"#).unwrap();
        assert_eq!((l.current(0.0), l.current(0.9), l.current(3.0), l.current(60.0)), (-1, 0, 0, 2));
        assert_eq!(l.status(), "");
        assert_eq!(Lyrics::default().current(5.0), -1);
        let t = Track { title: "A & B".into(), artist: "C".into(), duration_seconds: Some(90), ..Default::default() };
        assert_eq!(path(&t), "/lyrics?title=A%20%26%20B&artist=C&duration=90");
    }
}
