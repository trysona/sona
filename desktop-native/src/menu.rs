//! Le menu « ⋯ » d'un titre.

use serde_json::Value;

use crate::api::{Playlist, Track};

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    PlayNext,
    Append,
    Like,
    Artist,
    Album,
    Remove,
    AddTo(String),
    NewPlaylist,
    Propose,
    Download,
    Forget,
    Downloading,
}

/// Au-delà, le menu ne tiendrait plus dans la fenêtre.
const PLAYLISTS: usize = 6;

/// Les lignes proposées pour ce titre, dans l'ordre. `queued` : le menu vient de la file d'attente.
pub fn entries(track: &Track, liked: bool, queued: bool, saved: Action, playlists: &[Playlist]) -> Vec<(String, Action)> {
    let offline = match saved {
        Action::Forget => "Retirer du hors ligne",
        Action::Downloading => "Téléchargement en cours…",
        _ => "Écouter hors ligne",
    };
    let mut items = vec![
        ("Lire ensuite".to_string(), Action::PlayNext),
        ("Ajouter à la file".to_string(), Action::Append),
        (if liked { "Retirer des titres aimés" } else { "J'aime" }.to_string(), Action::Like),
    ];
    if track.artist_source_id.is_some() {
        items.push(("Voir l'artiste".into(), Action::Artist));
    }
    if track.album_source_id.is_some() {
        items.push(("Voir l'album".into(), Action::Album));
    }
    if queued {
        items.push(("Retirer de la file".into(), Action::Remove));
    }
    items.push((offline.into(), saved));
    items.push(("Nouvelle playlist avec ce titre".into(), Action::NewPlaylist));
    items.extend(
        playlists
            .iter()
            .filter(|p| p.import_status.as_deref() != Some("importing"))
            .take(PLAYLISTS)
            .map(|p| (format!("Ajouter à « {} »", p.name), Action::AddTo(p.id.clone()))),
    );
    items
}

/// Une piste de CD reste sur ce PC : la file, et « j'aime » si elle est retrouvée dans le catalogue.
pub fn for_disc(items: &mut Vec<(String, Action)>, known: bool) {
    items.retain(|(_, a)| matches!(a, Action::PlayNext | Action::Append | Action::Remove) || (known && *a == Action::Like));
}

/// Le corps de l'ajout à une playlist.
pub fn add_body(track: &Track) -> Value {
    serde_json::json!({ "tracks": [track] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piste_de_cd() {
        let mut items = entries(&Track::default(), false, true, Action::Download, &[]);
        let mut known = items.clone();
        for_disc(&mut items, false);
        for_disc(&mut known, true);
        let actions = |v: Vec<(String, Action)>| v.into_iter().map(|e| e.1).collect::<Vec<_>>();
        assert_eq!(actions(items), [Action::PlayNext, Action::Append, Action::Remove]);
        assert_eq!(actions(known), [Action::PlayNext, Action::Append, Action::Like, Action::Remove]);
    }

    #[test]
    fn lignes_selon_le_titre() {
        let mut t = Track::default();
        let short: Vec<Action> = entries(&t, false, false, Action::Download, &[]).into_iter().map(|e| e.1).collect();
        assert_eq!(short, [Action::PlayNext, Action::Append, Action::Like, Action::Download, Action::NewPlaylist]);
        t.artist_source_id = Some("1".into());
        t.album_source_id = Some("2".into());
        let many: Vec<Playlist> = (0..30).map(|i| Playlist { id: i.to_string(), name: "P".into(), ..Default::default() }).collect();
        let full = entries(&t, true, true, Action::Forget, &many);
        assert_eq!(full[2].0, "Retirer des titres aimés");
        assert_eq!(full.len(), 8 + PLAYLISTS);
    }
}
