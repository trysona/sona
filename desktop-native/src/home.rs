//! Ce que montre l'accueil, à partir de ce que le serveur renvoie : salutation, six mixes, écoutés récemment,
//! playlists épinglées.

use crate::api::{Home, Mix, Track};

pub const MIXES: usize = 6;
pub const RECENTS: usize = 6;
pub const PINS: usize = 5;

/// (salutation, grand titre) selon l'heure : « Ce soir. » de 18 h à 5 h, « Ce matin. » de 5 h à 12 h.
pub fn greeting(hour: u32) -> (&'static str, &'static str) {
    match hour {
        5..=11 => ("Bonjour", "Ce matin."),
        12..=17 => ("Bonjour", "Cet après-midi."),
        _ => ("Bonsoir", "Ce soir."),
    }
}

pub fn greeting_line(hour: u32, name: &str) -> String {
    let hello = greeting(hour).0;
    if name.is_empty() {
        hello.to_string()
    } else {
        format!("{hello}, {name}")
    }
}

/// L'heure de l'horloge de Windows.
pub fn local_hour() -> u32 {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour as u32
}

/// Les mixes affichés : ceux qui ont des titres, six au plus.
pub fn mixes(home: &Home) -> Vec<&Mix> {
    home.mixes.iter().filter(|m| !m.tracks.is_empty()).take(MIXES).collect()
}

/// Les derniers titres écoutés, sans répétition.
pub fn recents(home: &Home) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    home.recent.iter().filter(|t| !t.source.is_empty() && seen.insert(t.key())).cloned().collect()
}

/// (identifiant, nom, pochette) des playlists épinglées dans la barre.
pub fn pins(home: &Home) -> Vec<(String, String, Option<String>)> {
    home.playlists
        .iter()
        .filter(|p| p.import_status.as_deref() != Some("importing"))
        .take(PINS)
        .map(|p| (format!("pl:{}", p.id), p.name.clone(), p.cover_url.clone().or_else(|| p.covers.as_ref().and_then(|c| c.first().cloned()))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Playlist;

    #[test]
    fn salutation_selon_l_heure() {
        assert_eq!(greeting(5).1, "Ce matin.");
        assert_eq!(greeting(11).1, "Ce matin.");
        assert_eq!(greeting(12).1, "Cet après-midi.");
        assert_eq!(greeting(17).1, "Cet après-midi.");
        for hour in [18, 23, 0, 4] {
            assert_eq!(greeting(hour), ("Bonsoir", "Ce soir."));
        }
        assert_eq!(greeting_line(20, "Léa"), "Bonsoir, Léa");
        assert_eq!(greeting_line(9, ""), "Bonjour");
    }

    #[test]
    fn six_mixes_cinq_epingles_recents_sans_doublon() {
        let track = |id: &str| Track { source: "d".into(), source_id: id.into(), ..Default::default() };
        let home = Home {
            mixes: (0..9).map(|i| Mix { id: i.to_string(), tracks: if i == 0 { vec![] } else { vec![track("a")] }, ..Default::default() }).collect(),
            recent: vec![track("1"), track("2"), track("1"), Track::default()],
            playlists: (0..8).map(|i| Playlist { id: i.to_string(), import_status: (i == 1).then(|| "importing".into()), ..Default::default() }).collect(),
            ..Default::default()
        };
        assert_eq!(mixes(&home).len(), MIXES);
        assert_eq!(mixes(&home)[0].id, "1");
        assert_eq!(recents(&home).len(), 2);
        assert_eq!(pins(&home).len(), PINS);
        assert_eq!(pins(&home)[1].0, "pl:2");
    }
}
