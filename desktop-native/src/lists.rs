//! Les pages en liste : recherche, album, playlist, artiste, bibliothèque, radios, statistiques, amis. Toutes arrivent
//! sous la même forme : un en-tête, des rangées de cartes (facultatives) et une liste de titres.

use serde_json::Value;

use crate::api::{self, encode, ApiError, Track};

#[derive(Default, Debug)]
pub struct CardData {
    /// `rel:source/id` (album), `art:source/id` (artiste), `pl:id` (playlist),
    /// `rad:id` (radio), `ami:id` (ami), `q:texte` (recherche).
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
}

#[derive(Default, Debug)]
pub struct Listing {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub shelves: Vec<(String, Vec<CardData>)>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone)]
pub enum Request {
    Search(String),
    Album { source: String, id: String },
    Artist { source: String, id: String },
    Playlist(String),
    Library,
    Radios,
    Radio(String),
    /// La période, en position dans [`PERIODS`].
    Stats(usize),
    Friends,
    Friend(u64),
    /// Les titres gardés sur le PC : lus du disque, sans serveur.
    Offline,
    /// Le disque inséré : lu dans le lecteur, sans serveur.
    Cd,
}

pub const PERIODS: [(&str, &str); 4] = [("week", "Semaine"), ("month", "Mois"), ("year", "Année"), ("all", "Depuis toujours")];

impl Request {
    /// L'entrée de la barre latérale à laquelle la page appartient.
    pub fn section(&self) -> &'static str {
        match self {
            Request::Radios | Request::Radio(_) => "radio",
            Request::Stats(_) => "stats",
            Request::Friends | Request::Friend(_) => "friends",
            Request::Cd => "cd",
            _ => "",
        }
    }
}

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count > 1 { "s" } else { "" })
}

/// Un titre tel quel, ou rangé sous `track` (entrées de playlist, bibliothèque). Ce qui n'en est pas un est ignoré.
pub fn tracks_in(list: &Value) -> Vec<Track> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let item = if entry["track"].is_object() { &entry["track"] } else { entry };
            serde_json::from_value::<Track>(item.clone()).ok().filter(|t| !t.source.is_empty() && !t.source_id.is_empty())
        })
        .collect()
}

fn string(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn optional(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Des cartes à partir d'éléments `{source, source_id, …}`.
fn cards(list: &Value, prefix: &str, title: &str, cover: &str, subtitle: impl Fn(&Value) -> String) -> Vec<CardData> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let (source, id) = (optional(v, "source")?, optional(v, "source_id")?);
            Some(CardData { id: format!("{prefix}:{source}/{id}"), title: string(v, title), subtitle: subtitle(v), cover: optional(v, cover) })
        })
        .collect()
}

fn albums(list: &Value) -> Vec<CardData> {
    cards(list, "rel", "title", "cover_url", |v| {
        let year: String = string(v, "year").chars().take(4).collect();
        if year.is_empty() { string(v, "artist") } else { year }
    })
}

fn playlists(list: &Value) -> Vec<CardData> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let id = optional(p, "id")?;
            let count = p["track_count"].as_u64().unwrap_or(0) as usize;
            let cover = optional(p, "cover_url").or_else(|| p["covers"][0].as_str().map(str::to_string));
            Some(CardData { id: format!("pl:{id}"), title: string(p, "name"), subtitle: plural(count, "titre"), cover })
        })
        .collect()
}

/// Artistes ou albums classés ; sans source (import Last.fm), la carte lance une recherche.
fn ranked(list: &Value, prefix: &str) -> Vec<CardData> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = optional(v, "name")?;
            let id = match (optional(v, "source"), optional(v, "source_id")) {
                (Some(source), Some(id)) => format!("{prefix}:{source}/{id}"),
                _ => format!("q:{name}"),
            };
            let plays = plural(v["plays"].as_u64().unwrap_or(0) as usize, "écoute");
            let cover = optional(v, "picture_url").or_else(|| optional(v, "cover_url"));
            Some(CardData { id, title: name, subtitle: plays, cover })
        })
        .collect()
}

/// Les titres classés qu'on sait rejouer.
fn ranked_tracks(list: &Value) -> Vec<Track> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some(Track { source: optional(v, "source")?, source_id: optional(v, "source_id")?, title: string(v, "name"), artist: string(v, "subtitle"), cover_url: optional(v, "cover_url"), ..Default::default() })
        })
        .collect()
}

fn friends(list: &Value) -> Vec<CardData> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let id = f["account_id"].as_u64()?;
            let playing = &f["now_playing"]["track"];
            let subtitle = if playing.is_object() {
                format!("Écoute {}", string(playing, "title"))
            } else {
                optional(&f["last_play"], "title").map_or_else(|| "Rien d'écouté".into(), |t| format!("Dernier : {t}"))
            };
            Some(CardData { id: format!("ami:{id}"), title: friend_name(f), subtitle, cover: optional(f, "avatar_url") })
        })
        .collect()
}

fn friend_name(f: &Value) -> String {
    optional(f, "display_name").unwrap_or_else(|| string(f, "username"))
}

fn shelves(all: Vec<(&str, Vec<CardData>)>) -> Vec<(String, Vec<CardData>)> {
    all.into_iter().filter(|(_, c)| !c.is_empty()).map(|(t, c)| (t.to_string(), c)).collect()
}

/// `parts` : les réponses du serveur, dans l'ordre de [`Request::paths`].
fn read(request: &Request, parts: &[Value]) -> Listing {
    let null = Value::Null;
    let part = |i: usize| parts.get(i).unwrap_or(&null);
    let body = part(0);
    match request {
        Request::Search(q) => Listing {
            title: q.clone(),
            tracks: tracks_in(&body["tracks"]),
            shelves: shelves(vec![
                ("Artistes", cards(part(1), "art", "name", "picture_url", |_| "Artiste".into())),
                ("Albums", cards(part(2), "rel", "title", "cover_url", |v| string(v, "artist"))),
            ]),
            ..Default::default()
        },
        Request::Album { .. } => {
            let tracks = tracks_in(&body["tracks"]);
            Listing { title: string(body, "title"), subtitle: format!("{} · {}", string(body, "artist"), plural(tracks.len(), "titre")), cover: optional(body, "cover_url"), tracks, ..Default::default() }
        }
        Request::Artist { .. } => {
            let fans = body["fans"].as_u64().filter(|f| *f > 0);
            Listing {
                title: string(body, "name"),
                subtitle: fans.map_or_else(|| "Artiste".into(), |f| format!("Artiste · {}", plural(f as usize, "fan"))),
                cover: optional(body, "picture_url"),
                tracks: tracks_in(part(1)),
                shelves: shelves(vec![("Albums", albums(&part(2)["albums"])), ("Singles et EP", albums(&part(2)["singles"]))]),
            }
        }
        Request::Playlist(_) => {
            let tracks = tracks_in(&body["entries"]);
            let first = tracks.first().and_then(|t| t.cover_url.clone());
            Listing { title: string(body, "name"), subtitle: plural(tracks.len(), "titre"), cover: optional(body, "cover_url").or(first), tracks, ..Default::default() }
        }
        Request::Library => {
            let tracks = tracks_in(&body["items"]);
            let first = tracks.first().and_then(|t| t.cover_url.clone());
            Listing {
                title: "Bibliothèque".into(),
                subtitle: format!("{} aimés", plural(tracks.len(), "titre")),
                cover: first,
                tracks,
                shelves: shelves(vec![
                    ("Tes playlists", playlists(part(1))),
                    ("Albums", cards(&part(2)["items"], "rel", "title", "cover_url", |v| string(v, "subtitle"))),
                    ("Artistes", cards(&part(3)["items"], "art", "title", "cover_url", |_| "Artiste".into())),
                ]),
            }
        }
        Request::Radios => Listing {
            title: "Radio".into(),
            subtitle: "Des stations qui tirent de nouveaux titres à chaque écoute".into(),
            shelves: body
                .as_array()
                .into_iter()
                .flatten()
                .map(|group| {
                    let stations = group["radios"].as_array().into_iter().flatten();
                    let cards = stations
                        .filter_map(|r| Some(CardData { id: format!("rad:{}", optional(r, "id")?), title: string(r, "title"), subtitle: "Radio".into(), cover: optional(r, "picture_url") }))
                        .collect::<Vec<_>>();
                    (string(group, "title"), cards)
                })
                .filter(|(_, c)| !c.is_empty())
                .collect(),
            ..Default::default()
        },
        Request::Radio(_) => {
            let tracks = tracks_in(body);
            Listing { title: "Radio".into(), subtitle: plural(tracks.len(), "titre"), tracks, ..Default::default() }
        }
        Request::Stats(_) => {
            let count = |key: &str, word: &str| plural(body[key].as_u64().unwrap_or(0) as usize, word);
            Listing {
                title: "Statistiques".into(),
                subtitle: format!("{} · {} · {} · {}", string(body, "label"), count("plays", "écoute"), count("minutes", "minute"), count("artists", "artiste")),
                shelves: shelves(vec![("Tes artistes", ranked(&body["top_artists"], "art")), ("Tes albums", ranked(&body["top_albums"], "rel")), ("Découvertes", ranked(&body["discoveries"], "art"))]),
                tracks: ranked_tracks(&body["top_tracks"]),
                ..Default::default()
            }
        }
        Request::Friends => {
            let cards = friends(body);
            Listing { title: "Amis".into(), subtitle: plural(cards.len(), "ami"), shelves: shelves(vec![("Tes amis", cards)]), ..Default::default() }
        }
        Request::Offline | Request::Cd => Listing::default(),
        Request::Friend(_) => Listing {
            title: friend_name(body),
            subtitle: body["compatibility"].as_u64().map_or_else(|| "Affinité pas encore calculée".into(), |c| format!("Affinité musicale : {c} %")),
            cover: optional(body, "avatar_url"),
            shelves: shelves(vec![("Ses artistes", ranked(&body["top_artists"], "art")), ("Ses playlists", playlists(&body["playlists"]))]),
            tracks: tracks_in(&body["recent"]),
        },
    }
}

impl Request {
    /// Les appels nécessaires ; le premier est indispensable, les autres complètent la page.
    fn paths(&self) -> Vec<String> {
        match self {
            Request::Search(q) => {
                let q = encode(q);
                vec![format!("/search?q={q}&limit=40"), format!("/search/artists?q={q}&limit=30"), format!("/search/albums?q={q}&limit=30")]
            }
            Request::Album { source, id } => vec![format!("/albums/{}/{}", encode(source), encode(id))],
            Request::Artist { source, id } => {
                let base = format!("/artists/{}/{}", encode(source), encode(id));
                vec![base.clone(), format!("{base}/top-tracks"), format!("{base}/albums")]
            }
            Request::Playlist(id) => vec![format!("/me/playlists/{}", encode(id))],
            Request::Library => vec!["/library/track?limit=500".into(), "/me/playlists".into(), "/library/album?limit=100".into(), "/library/artist?limit=100".into()],
            Request::Radios => vec!["/browse/radios".into()],
            Request::Radio(id) => vec![format!("/radios/{}/tracks", encode(id))],
            // shortcut: le fuseau n'est pas envoyé (défaut du serveur), à ajouter si les heures paraissent décalées.
            Request::Stats(period) => vec![format!("/stats?period={}", PERIODS[(*period).min(PERIODS.len() - 1)].0)],
            Request::Friends => vec!["/friends".into()],
            Request::Offline | Request::Cd => Vec::new(),
            Request::Friend(id) => vec![format!("/friends/{id}")],
        }
    }
}

async fn one(path: Option<&String>, token: &str) -> Result<Value, ApiError> {
    match path {
        Some(path) => api::get(path, token).await,
        None => Ok(Value::Null),
    }
}

pub async fn fetch(request: &Request, token: &str) -> Result<Listing, ApiError> {
    let paths = request.paths();
    let (first, second, third, fourth) = tokio::join!(one(paths.first(), token), one(paths.get(1), token), one(paths.get(2), token), one(paths.get(3), token));
    let parts = [first?, second.unwrap_or_default(), third.unwrap_or_default(), fourth.unwrap_or_default()];
    Ok(read(request, &parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track() -> Value {
        json!({ "source": "deezer", "source_id": "1", "title": "T", "cover_url": "https://c/1.jpg" })
    }

    #[test]
    fn playlist_et_album() {
        let list = read(&Request::Playlist("p".into()), &[json!({ "name": "Mes sons", "entries": [{ "entry_id": 1, "track": track() }, { "bizarre": true }] })]);
        assert_eq!((list.title.as_str(), list.tracks.len(), list.subtitle.as_str()), ("Mes sons", 1, "1 titre"));
        assert_eq!(list.cover.as_deref(), Some("https://c/1.jpg"));
        let album = read(&Request::Album { source: "d".into(), id: "2".into() }, &[json!({ "title": "A", "artist": "B", "tracks": [track(), track()] })]);
        assert_eq!(album.subtitle, "B · 2 titres");
    }

    #[test]
    fn artiste_recherche_bibliotheque() {
        let albums = json!({ "albums": [{ "source": "d", "source_id": "9", "title": "Disque", "year": "2024-05-01" }], "singles": [] });
        let artist = read(&Request::Artist { source: "d".into(), id: "5".into() }, &[json!({ "name": "N", "fans": 2 }), json!([track()]), albums]);
        assert_eq!((artist.subtitle.as_str(), artist.tracks.len(), artist.shelves.len()), ("Artiste · 2 fans", 1, 1));
        assert_eq!((artist.shelves[0].1[0].id.as_str(), artist.shelves[0].1[0].subtitle.as_str()), ("rel:d/9", "2024"));
        let search = read(&Request::Search("x".into()), &[json!({ "tracks": [track()] }), json!([{ "source": "d", "source_id": "5", "name": "N" }]), json!([])]);
        assert_eq!((search.shelves.len(), search.shelves[0].1[0].id.as_str()), (1, "art:d/5"));
        let library = read(&Request::Library, &[json!({ "items": [{ "source": "d", "source_id": "1", "track": track() }] }), json!([{ "id": "p1", "name": "P", "track_count": 3 }])]);
        assert_eq!((library.tracks.len(), library.shelves[0].1[0].id.as_str(), library.shelves[0].1[0].subtitle.as_str()), (1, "pl:p1", "3 titres"));
    }

    #[test]
    fn radios_statistiques_amis() {
        let radios = read(&Request::Radios, &[json!([{ "title": "Pop", "radios": [{ "id": "7", "title": "Hits", "picture_url": null }] }])]);
        assert_eq!((radios.shelves[0].0.as_str(), radios.shelves[0].1[0].id.as_str()), ("Pop", "rad:7"));
        let stats = read(&Request::Stats(0), &[json!({ "label": "Cette semaine", "plays": 2, "top_artists": [{ "name": "A", "plays": 2, "source": null }], "top_tracks": [{ "name": "T", "subtitle": "A", "source": "d", "source_id": "1" }, { "name": "sans source" }] })]);
        assert_eq!((stats.shelves[0].1[0].id.as_str(), stats.tracks.len(), stats.tracks[0].artist.as_str()), ("q:A", 1, "A"));
        let friends = read(&Request::Friends, &[json!([{ "account_id": 3, "username": "bob", "display_name": null, "now_playing": { "track": { "title": "T" } } }])]);
        let card = &friends.shelves[0].1[0];
        assert_eq!((card.id.as_str(), card.title.as_str(), card.subtitle.as_str()), ("ami:3", "bob", "Écoute T"));
        assert_eq!(Request::Stats(99).paths()[0], "/stats?period=all");
    }

    #[test]
    fn adresses_echappees() {
        assert_eq!(Request::Search("a&b c".into()).paths()[0], "/search?q=a%26b%20c&limit=40");
        assert_eq!(Request::Playlist("../x".into()).paths()[0], "/me/playlists/..%2Fx");
    }
}
