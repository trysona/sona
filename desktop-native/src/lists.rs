//! Les listes de titres : recherche, album, playlist, titres aimés. Toutes arrivent sous la même forme.

use serde_json::Value;

use crate::api::{self, encode, ApiError, Track};

#[derive(Default, Debug)]
pub struct Listing {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone)]
pub enum Request {
    Search(String),
    Album { source: String, id: String },
    Playlist(String),
    Liked,
}

impl Request {
    fn path(&self) -> String {
        match self {
            Request::Search(q) => format!("/search?q={}&limit=40", encode(q)),
            Request::Album { source, id } => format!("/albums/{}/{}", encode(source), encode(id)),
            Request::Playlist(id) => format!("/me/playlists/{}", encode(id)),
            Request::Liked => "/library/track?limit=500".into(),
        }
    }
}

fn plural(count: usize) -> String {
    format!("{count} titre{}", if count > 1 { "s" } else { "" })
}

/// Un titre tel quel, ou rangé sous `track` (entrées de playlist). Ce qui n'en est pas un est ignoré.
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

fn read(request: &Request, body: &Value) -> Listing {
    let text = |key: &str| body[key].as_str().unwrap_or_default().to_string();
    let cover = body["cover_url"].as_str().map(str::to_string);
    match request {
        Request::Search(q) => {
            let tracks = tracks_in(&body["tracks"]);
            Listing { title: q.clone(), subtitle: plural(tracks.len()), cover: None, tracks }
        }
        Request::Album { .. } => {
            let tracks = tracks_in(&body["tracks"]);
            Listing { title: text("title"), subtitle: format!("{} · {}", text("artist"), plural(tracks.len())), cover, tracks }
        }
        Request::Playlist(_) => {
            let tracks = tracks_in(&body["entries"]);
            let first = tracks.first().and_then(|t| t.cover_url.clone());
            Listing { title: text("name"), subtitle: plural(tracks.len()), cover: cover.or(first), tracks }
        }
        Request::Liked => {
            let tracks = tracks_in(&body["items"]);
            let first = tracks.first().and_then(|t| t.cover_url.clone());
            Listing { title: "Titres aimés".into(), subtitle: plural(tracks.len()), cover: first, tracks }
        }
    }
}

pub async fn fetch(request: &Request, token: &str) -> Result<Listing, ApiError> {
    let body: Value = api::get(&request.path(), token).await?;
    Ok(read(request, &body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn playlist_album_et_aimes() {
        let track = json!({ "source": "deezer", "source_id": "1", "title": "T", "cover_url": "https://c/1.jpg" });
        let list = read(&Request::Playlist("p".into()), &json!({ "name": "Mes sons", "entries": [{ "entry_id": 1, "track": track }, { "bizarre": true }] }));
        assert_eq!((list.title.as_str(), list.tracks.len(), list.subtitle.as_str()), ("Mes sons", 1, "1 titre"));
        assert_eq!(list.cover.as_deref(), Some("https://c/1.jpg"));
        let album = read(&Request::Album { source: "d".into(), id: "2".into() }, &json!({ "title": "A", "artist": "B", "tracks": [track, track] }));
        assert_eq!(album.subtitle, "B · 2 titres");
        assert_eq!(read(&Request::Liked, &json!({ "items": [track] })).tracks.len(), 1);
    }

    #[test]
    fn adresses_echappees() {
        assert_eq!(Request::Search("a&b c".into()).path(), "/search?q=a%26b%20c&limit=40");
        assert_eq!(Request::Playlist("../x".into()).path(), "/me/playlists/..%2Fx");
    }
}
