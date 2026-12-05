//! Les pages qui montrent des titres : recherche, album, playlist, artiste, bibliothèque. Toutes arrivent
//! sous la même forme : un en-tête, des rangées de cartes (facultatives) et une liste de titres.

use serde_json::Value;

use crate::api::{self, encode, ApiError, Track};

#[derive(Default, Debug)]
pub struct CardData {
    /// `rel:source/id` (album), `art:source/id` (artiste), `pl:id` (playlist).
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
}

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count > 1 { "s" } else { "" })
}

/// Un titre tel quel, ou rangé sous `track` (entrées de playlist, bibliothèque). Ce qui n'en est pas un est ignoré.
fn tracks_in(list: &Value) -> Vec<Track> {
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
    }
}

impl Request {
    /// Les appels nécessaires ; le premier est indispensable, les autres complètent la page.
    fn paths(&self) -> Vec<String> {
        match self {
            Request::Search(q) => {
                let q = encode(q);
                vec![format!("/search?q={q}&limit=40"), format!("/search/artists?q={q}&limit=12"), format!("/search/albums?q={q}&limit=12")]
            }
            Request::Album { source, id } => vec![format!("/albums/{}/{}", encode(source), encode(id))],
            Request::Artist { source, id } => {
                let base = format!("/artists/{}/{}", encode(source), encode(id));
                vec![base.clone(), format!("{base}/top-tracks"), format!("{base}/albums")]
            }
            Request::Playlist(id) => vec![format!("/me/playlists/{}", encode(id))],
            Request::Library => vec!["/library/track?limit=500".into(), "/me/playlists".into(), "/library/album?limit=100".into(), "/library/artist?limit=100".into()],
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
    fn adresses_echappees() {
        assert_eq!(Request::Search("a&b c".into()).paths()[0], "/search?q=a%26b%20c&limit=40");
        assert_eq!(Request::Playlist("../x".into()).paths()[0], "/me/playlists/..%2Fx");
    }
}
