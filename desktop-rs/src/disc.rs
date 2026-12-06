//! Ce qu'on sait d'un CD : identifiant MusicBrainz calculé depuis la table des pistes, titres et pochette.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA1_ALG_HANDLE};

use crate::cd::{self, Disc};

const AGENT: &str = concat!("Sona-Windows/", env!("CARGO_PKG_VERSION"), " ( https://www.trysona.fr )");
const TRIES: u64 = 4;

fn http() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(20)).build().unwrap_or_default()).clone()
}

fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut out = [0u8; 20];
    let status = unsafe { BCryptHash(BCRYPT_SHA1_ALG_HANDLE, None, data, &mut out) };
    debug_assert!(status.is_ok());
    out
}

/// (identifiant du disque, table « première dernière fin débuts… ») comme MusicBrainz les calcule. La piste de
/// données qui termine un CD « enhanced » n'en fait pas partie ; celle qui ouvre un CD mixte, si.
pub fn disc_id(disc: &Disc) -> Option<(String, String)> {
    let end_audio = disc.sections.iter().rposition(|s| s.audio)?;
    let kept = &disc.sections[..=end_audio];
    let (first, last) = (kept[0].number, kept[end_audio].number);
    let end = kept[end_audio].start + kept[end_audio].sectors + cd::PREGAP;
    let mut table = [0u32; 100];
    table[0] = end;
    for section in kept {
        *table.get_mut(usize::from(section.number))? = section.start + cd::PREGAP;
    }
    let text = format!("{first:02X}{last:02X}{}", table.iter().map(|o| format!("{o:08X}")).collect::<String>());
    let id = base64::engine::general_purpose::STANDARD.encode(sha1(text.as_bytes())).replace('+', ".").replace('/', "_").replace('=', "-");
    let starts = kept.iter().map(|s| (s.start + cd::PREGAP).to_string());
    let toc = [first.to_string(), last.to_string(), end.to_string()].into_iter().chain(starts).collect::<Vec<_>>().join("+");
    Some((id, toc))
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Title {
    pub title: String,
    pub artist: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub title: String,
    pub artist: String,
    /// Ce pressage-là, et non un autre disque à la table voisine.
    pub exact: bool,
    /// Adresses de pochette à essayer, dans l'ordre.
    pub covers: Vec<String>,
    pub tracks: Vec<Title>,
}

fn credit(v: &Value) -> String {
    v["artist-credit"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| format!("{}{}", c["name"].as_str().unwrap_or_default(), c["joinphrase"].as_str().unwrap_or_default()))
        .collect()
}

/// Le meilleur disque d'une réponse `/ws/2/discid` : le pressage exact d'abord, puis un avec pochette.
/// Un pressage voisin (autre table de pistes) n'est accepté que si chaque piste dure la même chose, à 3 s près :
/// le même nombre de pistes ne suffit pas à dire que c'est le même album.
pub fn pick(body: &Value, id: &str, seconds: &[u64]) -> Option<Album> {
    let count = seconds.len();
    let mut best: Option<((bool, bool), &Value, &Vec<Value>)> = None;
    for release in body["releases"].as_array().into_iter().flatten() {
        for medium in release["media"].as_array().into_iter().flatten() {
            let Some(tracks) = medium["tracks"].as_array() else { continue };
            let exact = medium["discs"].as_array().into_iter().flatten().any(|d| d["id"] == id);
            if tracks.len() != count && !(exact && tracks.len() > count) {
                continue;
            }
            let lengths_match = tracks.iter().zip(seconds).all(|(t, s)| t["length"].as_u64().is_some_and(|ms| (ms / 1000).abs_diff(*s) <= 3));
            if !exact && !lengths_match {
                continue;
            }
            let score = (exact, release["cover-art-archive"]["front"] == true);
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, release, tracks));
            }
        }
    }
    let ((exact, front), release, tracks) = best?;
    let artist = credit(release);
    let art = |kind: &str, id: Option<&str>| id.map(|id| format!("https://coverartarchive.org/{kind}/{id}/front-500"));
    let covers = [art("release", release["id"].as_str().filter(|_| front)), art("release-group", release["release-group"]["id"].as_str())];
    Some(Album {
        title: release["title"].as_str().unwrap_or("CD audio").to_string(),
        exact,
        covers: covers.into_iter().flatten().collect(),
        tracks: tracks
            .iter()
            .take(count)
            .map(|t| {
                let own = Some(credit(t)).filter(|a| !a.is_empty()).or_else(|| Some(credit(&t["recording"])).filter(|a| !a.is_empty()));
                Title { title: t["title"].as_str().unwrap_or_default().to_string(), artist: own.unwrap_or_else(|| artist.clone()) }
            })
            .collect(),
        artist,
    })
}

/// La pochette de cette édition-là dans une recherche Deezer : même titre, même artiste, même nombre de pistes.
fn same_edition(body: &Value, album: &Album) -> Option<String> {
    body["data"].as_array()?.iter().find_map(|found| {
        let same = |a: &Value, b: &str| a.as_str().is_some_and(|a| plain(a) == plain(b));
        let matches = same(&found["title"], &album.title) && same(&found["artist"]["name"], &album.artist) && found["nb_tracks"].as_u64() == Some(album.tracks.len() as u64);
        found["cover_big"].as_str().filter(|_| matches).map(str::to_string)
    })
}

fn kept_file(dir: &Path, id: &str) -> PathBuf {
    dir.join("cd-v2").join(format!("{id}.json"))
}

/// Ce qui est déjà gardé sur le disque, sans rien demander.
pub fn kept(dir: &Path, disc: &Disc) -> Option<Album> {
    let (id, _) = disc_id(disc)?;
    std::fs::read(kept_file(dir, &id)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// Les titres du disque. `Ok(None)` : MusicBrainz ne le connaît pas. Seules les réussites sont gardées.
pub async fn lookup(dir: &Path, disc: &Disc) -> Result<Option<Album>, String> {
    let (id, toc) = disc_id(disc).ok_or("Table des pistes illisible.")?;
    let file = kept_file(dir, &id);
    if let Some(album) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Album>(&b).ok()) {
        return Ok(Some(album));
    }
    let url = format!("https://musicbrainz.org/ws/2/discid/{id}?toc={toc}&inc=artist-credits+recordings+release-groups&fmt=json");
    let mut attempt = 1;
    let body: Value = loop {
        let response = http().get(&url).header(reqwest::header::USER_AGENT, AGENT).send().await.map_err(|_| "MusicBrainz injoignable.".to_string())?;
        match response.status().as_u16() {
            404 => return Ok(None),
            // Souvent débordé : on patiente un peu avant d'insister.
            503 if attempt < TRIES => {
                tokio::time::sleep(Duration::from_secs(2 * attempt)).await;
                attempt += 1;
            }
            503 => return Err("MusicBrainz est débordé.".into()),
            _ => break response.error_for_status().map_err(|e| format!("MusicBrainz : {e}"))?.json().await.map_err(|_| "Réponse de MusicBrainz illisible.".to_string())?,
        }
    };
    let seconds: Vec<u64> = disc.audio().map(|s| u64::from(s.sectors / cd::PER_SECOND)).collect();
    let mut album = pick(&body, &id, &seconds);
    if let Some(album) = &mut album {
        // Ce pressage n'a pas d'image : celle de la même édition chez Deezer vaut mieux que celle d'une autre.
        if !album.covers.first().is_some_and(|c| c.contains("/release/")) {
            let url = format!("https://api.deezer.com/search/album?q={}&limit=25", encode(&format!("{} {}", album.artist, album.title)));
            if let Ok(found) = http().get(url).send().await {
                if let Some(cover) = found.json::<Value>().await.ok().and_then(|v| same_edition(&v, album)) {
                    album.covers.insert(0, cover);
                }
            }
        }
        let _ = std::fs::create_dir_all(dir.join("cd-v2"));
        if let Ok(text) = serde_json::to_vec(album) {
            let _ = std::fs::write(file, text);
        }
    }
    Ok(album)
}

fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::cd::Section;
    use serde_json::json;

    /// Offsets MusicBrainz (150 compris) → disque.
    fn disc(offsets: &[u32], end: u32) -> Disc {
        let sections = offsets
            .iter()
            .enumerate()
            .map(|(i, o)| Section { number: i as u8 + 1, start: o - 150, sectors: offsets.get(i + 1).copied().unwrap_or(end) - o, audio: true })
            .collect();
        Disc { drive: 'E', sections }
    }

    const OFFSETS: [u32; 6] = [150, 15363, 32314, 46592, 63414, 80489];

    #[test]
    fn identifiant_de_l_exemple_musicbrainz() {
        let (id, toc) = disc_id(&disc(&OFFSETS, 95462)).unwrap();
        assert_eq!(id, "49HHV7Eb8UKF3aQiNmu1GR8vKTY-");
        assert_eq!(toc, "1+6+95462+150+15363+32314+46592+63414+80489");
        // Une piste de données ajoutée en fin (CD « enhanced ») ne change rien.
        let mut enhanced = disc(&OFFSETS, 95462);
        enhanced.sections.push(Section { number: 7, start: 95462 - 150 + 11_400, sectors: 5000, audio: false });
        assert_eq!(disc_id(&enhanced).unwrap().0, id);
    }

    #[test]
    fn pressage_exact_prefere() {
        let release = |id: &str, front: bool, disc_id: &str| {
            json!({ "id": id, "title": id, "artist-credit": [{ "name": "A", "joinphrase": " & " }, { "name": "B" }],
                "cover-art-archive": { "front": front }, "release-group": { "id": "g" },
                "media": [{ "discs": [{ "id": disc_id }], "tracks": [{ "title": "Un", "length": 10_000 }, { "title": "Deux", "length": 20_000, "artist-credit": [{ "name": "C" }] }] }] })
        };
        let body = json!({ "releases": [release("voisin", true, "autre"), release("exact", false, "moi")] });
        let album = pick(&body, "moi", &[10, 20]).unwrap();
        assert_eq!((album.title.as_str(), album.exact, album.artist.as_str()), ("exact", true, "A & B"));
        assert_eq!(album.covers, ["https://coverartarchive.org/release-group/g/front-500"]);
        assert_eq!((album.tracks[0].artist.as_str(), album.tracks[1].artist.as_str()), ("A & B", "C"));
        assert_eq!(pick(&body, "inconnu", &[10, 20]).unwrap().covers[0], "https://coverartarchive.org/release/voisin/front-500");
        assert!(pick(&body, "inconnu", &[10, 21, 30]).is_none());
        // Même nombre de pistes mais d'autres durées : un autre album.
        assert!(pick(&body, "inconnu", &[100, 200]).is_none());
        assert!(pick(&json!({}), "moi", &[10, 20]).is_none());
    }

    #[test]
    fn pochette_de_la_meme_edition() {
        let album = Album { title: "M.I.L.S 4 (Deluxe Edition)".into(), artist: "Ninho".into(), tracks: vec![Title::default(); 25], ..Default::default() };
        let found = |title: &str, tracks: u32| json!({ "title": title, "artist": { "name": "Ninho" }, "nb_tracks": tracks, "cover_big": title });
        let body = json!({ "data": [found("M.I.L.S 4", 16), found("M.I.L.S 4 (Deluxe Edition)", 19), found("M.I.L.S 4 (Deluxe edition)", 25)] });
        assert_eq!(same_edition(&body, &album).as_deref(), Some("M.I.L.S 4 (Deluxe edition)"));
        assert_eq!(same_edition(&json!({ "data": [found("M.I.L.S 4", 25)] }), &album), None);
    }
}
