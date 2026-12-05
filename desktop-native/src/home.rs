//! Ce que montre l'accueil, à partir de ce que le serveur renvoie : salutation, six mixes, écoutés récemment,
//! playlists épinglées.

use crate::api::{Home, Mix, Track};

/// Mixes et écoutes au plus, « Voir plus » déplié (replié : 8 mixes et 6 écoutes, voir `home.slint`).
pub const MIXES_MAX: usize = 16;
pub const RECENTS_MAX: usize = 36;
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

/// Les mixes affichés : ceux qui ont des titres.
pub fn mixes(home: &Home) -> Vec<&Mix> {
    home.mixes.iter().filter(|m| !m.tracks.is_empty()).take(MIXES_MAX).collect()
}

/// Un artiste dont on peut faire un mix.
#[derive(Debug)]
pub struct Seed {
    pub source: String,
    pub artist_id: String,
    pub name: String,
    pub cover: Option<String>,
}

/// Les artistes les plus présents dans les dernières écoutes (à égalité, le plus récent d'abord).
pub fn mix_seeds(recent: &[Track], limit: usize) -> Vec<Seed> {
    let mut seen: Vec<(usize, Seed)> = Vec::new();
    for t in recent {
        let Some(artist_id) = t.artist_source_id.clone().filter(|id| !id.is_empty() && !t.source.is_empty()) else { continue };
        let name = t.artist.split(',').next().unwrap_or_default().trim().to_string();
        if name.is_empty() {
            continue;
        }
        match seen.iter_mut().find(|(_, s)| s.name.to_lowercase() == name.to_lowercase()) {
            Some(found) => found.0 += 1,
            None => seen.push((1, Seed { source: t.source.clone(), artist_id, name, cover: t.cover_url.clone() })),
        }
    }
    seen.sort_by_key(|(plays, _)| std::cmp::Reverse(*plays));
    seen.into_iter().take(limit).map(|(_, seed)| seed).collect()
}

/// Le mix d'un artiste à partir de sa radio ; rien si elle est vide.
pub fn artist_mix(seed: Seed, tracks: Vec<Track>) -> Option<Mix> {
    if tracks.is_empty() {
        return None;
    }
    let mut names: Vec<&str> = Vec::new();
    for t in &tracks {
        let name = t.artist.split(',').next().unwrap_or_default().trim();
        if !name.is_empty() && name != seed.name && !names.contains(&name) {
            names.push(name);
        }
    }
    let subtitle = if names.is_empty() { "Sa radio".to_string() } else { format!("{} et plus", names.iter().take(3).copied().collect::<Vec<_>>().join(", ")) };
    let covers = seed.cover.or_else(|| tracks[0].cover_url.clone()).into_iter().collect();
    Some(Mix { id: format!("artiste-{}-{}", seed.source, seed.artist_id), title: seed.name, subtitle: Some(subtitle), covers, tracks })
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
    fn mixes_d_artistes() {
        let play = |artist: &str, id: &str| Track { source: "deezer".into(), source_id: "t".into(), artist: artist.into(), artist_source_id: (!id.is_empty()).then(|| id.into()), ..Default::default() };
        let seeds = mix_seeds(&[play("A", "1"), play("B, C", "2"), play("b", "2"), play("Sans", "")], 5);
        assert_eq!(seeds.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["B", "A"]);
        let radio = vec![play("B", ""), play("X", ""), play("Y", ""), play("X", "")];
        let mix = artist_mix(seeds.into_iter().next().unwrap(), radio).unwrap();
        assert_eq!((mix.title.as_str(), mix.subtitle.as_deref()), ("B", Some("X, Y et plus")));
        assert!(artist_mix(Seed { source: "d".into(), artist_id: "1".into(), name: "A".into(), cover: None }, vec![]).is_none());
    }

    #[test]
    fn mixes_cinq_epingles_recents_sans_doublon() {
        let track = |id: &str| Track { source: "d".into(), source_id: id.into(), ..Default::default() };
        let home = Home {
            mixes: (0..20).map(|i| Mix { id: i.to_string(), tracks: if i == 0 { vec![] } else { vec![track("a")] }, ..Default::default() }).collect(),
            recent: vec![track("1"), track("2"), track("1"), Track::default()],
            playlists: (0..8).map(|i| Playlist { id: i.to_string(), import_status: (i == 1).then(|| "importing".into()), ..Default::default() }).collect(),
            ..Default::default()
        };
        assert_eq!(mixes(&home).len(), MIXES_MAX);
        assert_eq!(mixes(&home)[0].id, "1");
        assert_eq!(recents(&home).len(), 2);
        assert_eq!(pins(&home).len(), PINS);
        assert_eq!(pins(&home)[1].0, "pl:2");
    }
}
