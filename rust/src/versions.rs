//! Versions d'un même album (standard, deluxe, expanded, remasterisé…), `app/services/album_versions.py` :
//! Deezer liste chaque édition comme un album à part ; on garde la plus récente en avant.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;

use crate::{deezer::artist_key, models::AlbumInfo};

const EDITION: &str = r"deluxe|luxe|edition|version|expanded|extended|bonus|remaster\w*|re-?issue|collector|anniversary|anniversaire|special|complete|platinum|gold|explicit|clean|standard|tour|digital|streaming|original|redux|\d+(?:th|st|nd|rd|e|eme)?\s*anniversary";

static EDITION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)\s*[\(\[][^)\]]*\b(?:{EDITION})\b[^)\]]*[\)\]]|\s+[-–:]\s+[^-–:]*\b(?:{EDITION})\b.*$"
    ))
    .unwrap()
});

/// « Ipséité (Édition Deluxe) » → « ipseite » : clé commune aux éditions.
fn base_title(title: &str) -> String {
    let stripped = EDITION_RE.replace_all(title, "");
    let stripped = stripped.trim();
    artist_key(if stripped.is_empty() { title } else { stripped })
}

fn date(a: &AlbumInfo) -> &str {
    a.release_date.as_deref().filter(|d| !d.is_empty()).or(a.year.as_deref().filter(|y| !y.is_empty())).unwrap_or("")
}

/// Du plus récent au plus ancien (à date égale, le plus fourni) ; tri stable : l'ordre d'origine
/// départage les égalités, comme `sorted(..., reverse=True)`.
pub fn newest_first(mut albums: Vec<AlbumInfo>) -> Vec<AlbumInfo> {
    albums.sort_by(|a, b| (date(b), b.track_count.unwrap_or(0)).cmp(&(date(a), a.track_count.unwrap_or(0))));
    albums
}

fn uid(a: &AlbumInfo) -> String {
    format!("{}:{}", a.source, a.source_id)
}

/// (albums sans doublon, du plus récent au plus ancien ; autres versions). La version gardée est
/// la plus récente.
pub fn split_versions(albums: Vec<AlbumInfo>) -> (Vec<AlbumInfo>, Vec<AlbumInfo>) {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<AlbumInfo>> = HashMap::new();
    for album in newest_first(albums) {
        let key = Some(base_title(&album.title)).filter(|k| !k.is_empty()).unwrap_or_else(|| uid(&album));
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(album);
    }
    let (mut main, mut others) = (Vec::new(), Vec::new());
    for key in order {
        let mut versions = groups.remove(&key).unwrap_or_default().into_iter();
        main.extend(versions.next());
        others.extend(versions);
    }
    (newest_first(main), newest_first(others))
}

/// Autres éditions de `album` dans le catalogue de son artiste.
pub fn siblings(album: &AlbumInfo, catalog: Vec<AlbumInfo>) -> Vec<AlbumInfo> {
    let key = base_title(&album.title);
    newest_first(catalog.into_iter().filter(|a| uid(a) != uid(album) && base_title(&a.title) == key).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str, title: &str, date: &str, tracks: i64) -> AlbumInfo {
        AlbumInfo {
            artists: Vec::new(),
            source: "deezer".into(),
            source_id: id.into(),
            title: title.into(),
            artist: "A".into(),
            artist_source_id: None,
            year: Some(date[..4].into()),
            cover_url: None,
            track_count: Some(tracks),
            duration_seconds: None,
            tracks: vec![],
            record_type: None,
            release_date: Some(date.into()),
        }
    }

    #[test]
    fn editions_regroupees_comme_python() {
        assert_eq!(base_title("Ipséité (Édition Deluxe)"), "ipseite");
        assert_eq!(base_title("Album - Remastered 2011"), "album");
        assert_eq!(base_title("Live at Home"), "liveathome");
        let (main, others) = split_versions(vec![
            album("1", "Ipséité", "2019-05-01", 12),
            album("2", "Ipséité (Deluxe)", "2020-01-01", 20),
            album("3", "Autre", "2018-01-01", 8),
            album("4", "Ipséité (Standard Edition)", "2019-05-01", 12),
        ]);
        fn ids(v: &[AlbumInfo]) -> Vec<&str> {
            v.iter().map(|a| a.source_id.as_str()).collect()
        }
        assert_eq!((ids(&main), ids(&others)), (vec!["2", "3"], vec!["1", "4"]));
    }
}
