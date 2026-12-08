//! Les commandes venues d'ailleurs : Sona Connect (iPhone, autre appareil) et le plugin Stream Deck.

use serde_json::Value;

use crate::api::Track;

#[derive(Debug)]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek(f64),
    Volume(f32),
    Shuffle,
    Repeat,
    Like,
    /// Une file à jouer à partir d'un rang et d'une position (transfert, « lancer sur ce PC »).
    Load { tracks: Vec<Track>, index: usize, position: f64 },
    /// Rang dans la fenêtre envoyée à Connect.
    WindowIndex(usize),
    /// Rang dans la file (Stream Deck).
    Jump(usize),
    Remove(usize),
    PlayNow(Track),
    PlayNext(Track),
    Append(Track),
}

fn track(v: &Value) -> Option<Track> {
    serde_json::from_value::<Track>(v.clone()).ok().filter(|t| !t.source.is_empty() && !t.source_id.is_empty())
}

pub fn parse(v: &Value) -> Option<Command> {
    let number = |key: &str| v[key].as_f64().filter(|n| n.is_finite());
    let index = || v["index"].as_u64().map(|i| i as usize);
    Some(match v["action"].as_str()? {
        "play" => Command::Play,
        "pause" => Command::Pause,
        "toggle" => Command::Toggle,
        "next" => Command::Next,
        "previous" => Command::Previous,
        "seek" => Command::Seek(number("position")?.max(0.0)),
        "volume" => Command::Volume(number("volume")?.clamp(0.0, 1.0) as f32),
        "shuffle" => Command::Shuffle,
        "repeat" => Command::Repeat,
        "like" => Command::Like,
        action @ ("transfer" | "play_tracks") => {
            let tracks: Vec<Track> = v["queue"].as_array()?.iter().filter_map(track).take(500).collect();
            if tracks.is_empty() {
                return None;
            }
            let position = if action == "transfer" { number("position").unwrap_or(0.0).max(0.0) } else { 0.0 };
            Command::Load { index: index().unwrap_or(0).min(tracks.len() - 1), tracks, position }
        }
        "play_index" => Command::WindowIndex(index()?),
        "playIndex" => Command::Jump(index()?),
        "removeIndex" => Command::Remove(index()?),
        "playTrack" => Command::PlayNow(track(&v["track"])?),
        "playNext" => Command::PlayNext(track(&v["track"])?),
        "addToQueue" => Command::Append(track(&v["track"])?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commandes_connect_et_stream_deck() {
        assert!(matches!(parse(&json!({ "action": "seek", "position": 12.5 })), Some(Command::Seek(p)) if p == 12.5));
        assert!(matches!(parse(&json!({ "action": "volume", "volume": 3 })), Some(Command::Volume(v)) if v == 1.0));
        let moved = parse(&json!({ "action": "transfer", "index": 9, "position": 30, "queue": [{ "source": "d", "source_id": "1" }, { "mauvais": 1 }] }));
        assert!(matches!(moved, Some(Command::Load { index: 0, position, ref tracks }) if position == 30.0 && tracks.len() == 1));
        assert!(matches!(parse(&json!({ "action": "play_index", "index": 3 })), Some(Command::WindowIndex(3))));
        for bad in [json!({}), json!({ "action": "quit" }), json!({ "action": "seek" }), json!({ "action": "play_tracks", "queue": [] }), json!({ "action": "playTrack", "track": {} })] {
            assert!(parse(&bad).is_none(), "{bad}");
        }
    }
}
