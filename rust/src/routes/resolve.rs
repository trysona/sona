//! `POST /resolve` (`app/api/routers/search.py`) : un lien collé dans l'app → le titre, l'album, l'artiste
//! ou la playlist. Deezer, Apple, Spotify (sans API) et YouTube ici ; SoundCloud et les liens courts (qui
//! demandent une redirection) partent chez Python.

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};

use super::{
    catalog::{Src, album_info, artist_info, provider, src, track_info},
    decode_body,
};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    links,
    models::{Album, Artist, Track},
    proxy,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/resolve", post(resolve))
}

#[derive(Deserialize)]
struct ResolveRequest {
    text: String,
}

#[derive(Serialize)]
struct ResolvedLink {
    kind: String,
    track: Option<Track>,
    album: Option<Album>,
    artist: Option<Artist>,
}

fn resolved(kind: &str) -> ResolvedLink {
    ResolvedLink { kind: kind.to_owned(), track: None, album: None, artist: None }
}

async fn resolve(State(s): State<AppState>, _: Approved, req: Request) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.map_err(ApiError::internal)?;
    let b: ResolveRequest = decode_body(&bytes)?;
    let to_python = |s: AppState| async move { Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await) };

    let Some(url) = links::extract_first_url(&b.text) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Aucun lien reconnu dans ce texte."));
    };
    let Some(found) = links::expand(url).await else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Aucun lien reconnu dans ce texte."));
    };
    if found.source == "soundcloud" {
        return match found.kind.as_str() {
            // La référence est l'adresse de la page : SoundCloud la traduit en titre.
            "track" => {
                let track = s.playback.soundcloud.track_by_url(&found.reference).await.map_err(provider)?;
                Ok(Json(ResolvedLink { track: Some(track.into()), ..resolved("track") }).into_response())
            }
            "playlist" => Err(ApiError::new(StatusCode::BAD_REQUEST, "Type de contenu non supporté pour soundcloud.")),
            _ => Err(ApiError::new(StatusCode::BAD_REQUEST, "Lien non supporté.")),
        };
    }
    if found.source == "youtube" {
        // Vidéo ou playlist YouTube : lues avec yt-dlp, comme `lookup` côté Python.
        let Some(y) = &s.playback.ytdlp else { return to_python(s).await };
        let id = found.reference.as_str();
        let out = match found.kind.as_str() {
            "track" => ResolvedLink { track: Some(crate::media::youtube_video_info(y, id).await.map_err(provider)?.into()), ..resolved("track") },
            "playlist" => ResolvedLink { album: Some(crate::media::youtube_playlist_info(y, id).await.map_err(provider)?.into()), ..resolved("playlist") },
            _ => return to_python(s).await,
        };
        return Ok(Json(out).into_response());
    }
    let Some(v) = src(&s, found.source) else { return to_python(s).await };
    let unsupported = || ApiError::new(StatusCode::BAD_REQUEST, &format!("Type de contenu non supporté pour {}.", found.source));
    let id = found.reference.as_str();
    let out = match (found.kind.as_str(), v) {
        ("track", v) => ResolvedLink { track: Some(track_info(&s, v, id).await?.into()), ..resolved("track") },
        ("album", v) => ResolvedLink { album: Some(album_info(&s, v, id).await?.into()), ..resolved("album") },
        ("artist", v) => ResolvedLink { artist: Some(artist_info(&s, v, id).await?.into()), ..resolved("artist") },
        // Seules les playlists Deezer (et YouTube, plus haut) se résolvent ; Apple et Spotify : « non supporté ».
        ("playlist", Src::Deezer) => ResolvedLink { album: Some(s.deezer.playlist(id).await.map_err(provider)?.into()), ..resolved("playlist") },
        ("playlist", Src::Apple | Src::Spotify) => return Err(unsupported()),
        _ => return to_python(s).await,
    };
    Ok(Json(out).into_response())
}
