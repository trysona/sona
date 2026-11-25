//! Catalogue : fiches Deezer, Apple Music, Spotify (sans API), exclus, titres YouTube et SoundCloud, playlists YouTube. Le reste (artistes YouTube,
//! radios et populaires YouTube/SoundCloud, crédits et bio de ces sources) est relayé à Python.

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::get,
};

use crate::{
    app::AppState,
    versions,
    auth::{ApiError, Approved},
    models::{Album, AlbumInfo, Artist, ArtistInfo, Track, TrackInfo},
    proxy, repo,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/tracks/{source}/{source_id}", get(track))
        .route("/tracks/{source}/{source_id}/credits", get(credits))
        .route("/albums/{source}/{source_id}", get(album))
        .route("/playlists/{source}/{source_id}", get(playlist))
        .route("/artists/{source}/{source_id}", get(artist))
        .route("/artists/{source}/{source_id}/top-tracks", get(top_tracks))
        .route("/artists/{source}/{source_id}/related", get(related))
        .route("/artists/{source}/{source_id}/bio", get(bio))
        .route("/artists/{source}/{source_id}/radio", get(radio))
        .route("/artists/{source}/{source_id}/albums", get(artist_albums))
        .route("/albums/{source}/{source_id}/versions", get(album_versions))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Src {
    Deezer,
    Apple,
    Spotify,
}

/// Spotify n'est porté que sans identifiants d'API (voir `spotify.rs`) ; sinon Python.
pub(crate) fn src(s: &AppState, source: &str) -> Option<Src> {
    match source {
        "deezer" => Some(Src::Deezer),
        "apple" => Some(Src::Apple),
        "spotify" if !s.settings.spotify_configured => Some(Src::Spotify),
        _ => None,
    }
}

/// Sources que seul Python sait lire pour l'instant : Spotify avec identifiants d'API, YouTube quand yt-dlp manque.
pub(super) fn needs_python(s: &AppState, source: &str) -> bool {
    (source == "spotify" && s.settings.spotify_configured) || (source == "youtube" && s.playback.ytdlp.is_none())
}

fn unknown_source(source: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, &format!("Source inconnue : {source}"))
}

/// Fiche d'un titre, quelle que soit sa plateforme (`lookup.get_track`).
pub(super) async fn any_track(s: &AppState, source: &str, id: &str) -> Result<TrackInfo, ApiError> {
    match (source, &s.playback.ytdlp) {
        ("youtube", Some(y)) => crate::media::youtube_video_info(y, id).await.map_err(provider),
        ("soundcloud", _) => s.playback.soundcloud.track(id).await.map_err(provider),
        _ => track_info(s, src(s, source).ok_or_else(|| unknown_source(source))?, id).await,
    }
}

/// Fiche d'un album (une playlist, chez YouTube), quelle que soit sa plateforme (`lookup.get_album`).
pub(super) async fn any_album(s: &AppState, source: &str, id: &str) -> Result<AlbumInfo, ApiError> {
    match (source, &s.playback.ytdlp) {
        ("youtube", Some(y)) => crate::media::youtube_playlist_info(y, id).await.map_err(provider),
        _ => album_info(s, src(s, source).ok_or_else(|| unknown_source(source))?, id).await,
    }
}

fn spotify_unavailable() -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, crate::spotify::NOT_CONFIGURED)
}

pub(super) fn provider(e: impl std::fmt::Display) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, &e.to_string())
}

/// Servi ici, ou relayé à Python.
enum Served<T> {
    Here(Json<T>),
    Python(Response),
}

impl<T: serde::Serialize> axum::response::IntoResponse for Served<T> {
    fn into_response(self) -> Response {
        match self {
            Served::Here(j) => j.into_response(),
            Served::Python(r) => r,
        }
    }
}

/// `let Some(src) = …` ou relais : la source n'est pas portée pour cette route.
macro_rules! ported {
    ($s:expr, $source:expr, $req:expr, $($allowed:pat),+) => {
        match src(&$s, &$source) {
            Some(v) if matches!(v, $($allowed)|+) => v,
            _ => return Ok(Served::Python(proxy::fallback(State($s.clone()), $req).await)),
        }
    };
}

pub(crate) async fn track_info(s: &AppState, src: Src, id: &str) -> Result<TrackInfo, ApiError> {
    match src {
        Src::Deezer => s.deezer.track(id).await.map_err(provider),
        Src::Apple => s.apple.track(id).await.map_err(provider),
        Src::Spotify => s.spotify.track(id).await.map_err(provider),
    }
}

async fn track(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Track>, ApiError> {
    if source == "exclusive" {
        return Ok(Served::Here(Json(super::exclusives::api_track(&s, req.headers(), &id).await?)));
    }
    let t = if source == "soundcloud" || (source == "youtube" && s.playback.ytdlp.is_some()) {
        // Titres d'une plateforme de vidéo / de sons : lus ici comme côté Python (`lookup._get_track`).
        match (source.as_str(), &s.playback.ytdlp) {
            ("youtube", Some(y)) => crate::media::youtube_video_info(y, &id).await.map_err(provider)?,
            _ => s.playback.soundcloud.track(&id).await.map_err(provider)?,
        }
    } else {
        let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
        track_info(&s, v, &id).await?
    };
    let subtitle = match &t.album {
        Some(a) => format!("{} • {a}", t.artist),
        None => t.artist.clone(),
    };
    repo::history_add(&s.db, c.user_id, &t.source, &t.source_id, &t.title, Some(&subtitle), t.cover_url.as_deref())
        .await
        .map_err(ApiError::internal)?;
    repo::library_fill_track(&s.db, c.user_id, &t).await.map_err(ApiError::internal)?;
    Ok(Served::Here(Json(t.into())))
}

async fn album(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Album>, ApiError> {
    let a: AlbumInfo = match (source.as_str(), &s.playback.ytdlp) {
        ("youtube", Some(y)) => crate::media::youtube_playlist_info(y, &id).await.map_err(provider)?,
        _ => match ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify) {
            Src::Deezer => s.deezer.album(&id).await.map_err(provider)?,
            Src::Apple => s.apple.album(&id).await.map_err(provider)?,
            Src::Spotify => return Err(spotify_unavailable()),
        },
    };
    repo::history_add(&s.db, c.user_id, &a.source, &a.source_id, &a.title, Some(&a.artist), a.cover_url.as_deref())
        .await
        .map_err(ApiError::internal)?;
    Ok(Served::Here(Json(a.into())))
}

async fn playlist(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Album>, ApiError> {
    if let (true, Some(y)) = (source == "youtube", &s.playback.ytdlp) {
        return Ok(Served::Here(Json(crate::media::youtube_playlist_info(y, &id).await.map_err(provider)?.into())));
    }
    ported!(s, source, req, Src::Deezer);
    Ok(Served::Here(Json(s.deezer.playlist(&id).await.map_err(provider)?.into())))
}

async fn artist(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Artist>, ApiError> {
    if source == "youtube" {
        let page = youtube_artist(&s, &id).await?;
        return Ok(Served::Here(Json(ArtistInfo { source: "youtube".into(), source_id: id, name: page.name, picture_url: page.picture_url, fans: None }.into())));
    }
    let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
    let a: ArtistInfo = match v {
        Src::Deezer => s.deezer.artist(&id).await.map_err(provider)?,
        Src::Apple => s.apple.artist(&id).await.map_err(provider)?,
        Src::Spotify => return Err(spotify_unavailable()),
    };
    Ok(Served::Here(Json(a.into())))
}

async fn top_tracks(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Vec<Track>>, ApiError> {
    if source == "youtube" {
        return Ok(Served::Here(Json(youtube_artist(&s, &id).await?.songs.into_iter().map(Into::into).collect())));
    }
    let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
    let tracks = match v {
        Src::Deezer => s.deezer.artist_top_tracks(&id).await.map_err(provider)?,
        Src::Apple => s.apple.artist_top_tracks(&id).await.map_err(provider)?,
        Src::Spotify => return Err(spotify_unavailable()),
    };
    Ok(Served::Here(Json(tracks.into_iter().map(Into::into).collect())))
}

/// Seul Deezer expose des artistes proches ; Apple renvoie une liste vide (section masquée côté app).
async fn related(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Vec<Artist>>, ApiError> {
    if source == "youtube" {
        // Seul Deezer expose des artistes proches : liste vide ailleurs (section masquée côté app).
        return Ok(Served::Here(Json(Vec::new())));
    }
    let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
    if v != Src::Deezer {
        return Ok(Served::Here(Json(Vec::new())));
    }
    let artists = s.deezer.related_artists(&id).await.map_err(provider)?;
    Ok(Served::Here(Json(artists.into_iter().map(Into::into).collect())))
}

async fn radio(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Vec<Track>>, ApiError> {
    if source == "youtube" {
        // Pas de « mix » chez YouTube Music : les titres populaires, mélangés.
        let mut songs = youtube_artist(&s, &id).await?.songs;
        rand::seq::SliceRandom::shuffle(songs.as_mut_slice(), &mut rand::rng());
        return Ok(Served::Here(Json(songs.into_iter().map(Into::into).collect())));
    }
    let v = ported!(s, source, req, Src::Deezer, Src::Spotify);
    if v == Src::Spotify {
        // Mélange des populaires, qui échouent sans identifiants.
        return Err(spotify_unavailable());
    }
    let tracks = s.deezer.artist_radio(&id).await.map_err(provider)?;
    Ok(Served::Here(Json(tracks.into_iter().map(Into::into).collect())))
}

async fn youtube_artist(s: &AppState, channel_id: &str) -> Result<crate::ytmusic::ArtistPage, ApiError> {
    s.playback.ytmusic.artist(channel_id).await.map_err(|e| {
        tracing::info!("Artiste YouTube Music {channel_id} : {e}");
        ApiError::new(StatusCode::BAD_GATEWAY, "Artiste YouTube Music introuvable.")
    })
}

async fn albums_of(s: &AppState, v: Src, artist_id: &str) -> Result<(Vec<AlbumInfo>, Vec<AlbumInfo>), ApiError> {
    match v {
        Src::Deezer => s.deezer.artist_albums(artist_id, None).await.map_err(provider),
        Src::Apple => s.apple.artist_albums(artist_id).await.map_err(provider),
        Src::Spotify => Err(spotify_unavailable()),
    }
}

#[derive(serde::Serialize)]
struct ArtistAlbums {
    albums: Vec<Album>,
    singles: Vec<Album>,
    other_versions: Vec<Album>,
}

/// Albums et singles, du plus récent au plus ancien, une seule édition de chaque ; les éditions
/// écartées (deluxe, remasterisé…) vont dans `other_versions`.
async fn artist_albums(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<ArtistAlbums>, ApiError> {
    // YouTube Music n'expose pas d'albums exploitables ici : une fiche d'artiste sans albums reste plus honnête que des vignettes qui cassent.
    let (albums, singles) = if source == "youtube" {
        (Vec::new(), Vec::new())
    } else {
        albums_of(&s, ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify), &id).await?
    };
    let (main_albums, mut others) = versions::split_versions(albums);
    let (main_singles, other_singles) = versions::split_versions(singles);
    others.extend(other_singles);
    Ok(Served::Here(Json(ArtistAlbums {
        albums: main_albums.into_iter().map(Into::into).collect(),
        singles: main_singles.into_iter().map(Into::into).collect(),
        other_versions: versions::newest_first(others).into_iter().map(Into::into).collect(),
    })))
}

/// Autres éditions d'un album (« Autres versions » en bas de sa page) ; ne touche pas à l'historique.
async fn album_versions(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<Vec<Album>>, ApiError> {
    let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
    let album: AlbumInfo = match v {
        Src::Deezer => s.deezer.album(&id).await.map_err(provider)?,
        Src::Apple => s.apple.album(&id).await.map_err(provider)?,
        Src::Spotify => return Err(spotify_unavailable()),
    };
    let Some(artist_id) = album.artist_source_id.clone() else { return Ok(Served::Here(Json(Vec::new()))) };
    let (albums, singles) = albums_of(&s, v, &artist_id).await?;
    let catalog = albums.into_iter().chain(singles).collect();
    Ok(Served::Here(Json(versions::siblings(&album, catalog).into_iter().map(Into::into).collect())))
}

/// Fiche album (sans toucher à l'historique).
pub(super) async fn album_info(s: &AppState, v: Src, id: &str) -> Result<AlbumInfo, ApiError> {
    match v {
        Src::Deezer => s.deezer.album(id).await.map_err(provider),
        Src::Apple => s.apple.album(id).await.map_err(provider),
        Src::Spotify => Err(spotify_unavailable()),
    }
}

#[derive(serde::Serialize)]
struct CreditsOut {
    artists: Vec<serde_json::Value>,
    credits: Vec<crate::musicbrainz::Credit>,
    album: Option<String>,
    label: Option<String>,
    release_date: Option<String>,
    genres: Vec<String>,
    isrc: Option<String>,
    disc_number: Option<i64>,
    track_number: Option<i64>,
    duration_seconds: Option<i64>,
}

/// Crédits d'un titre (artistes, label, compositeurs…). Contrairement à `/tracks/...`, ne touche pas
/// à l'historique : l'app l'appelle à chaque changement de titre. `details=false` : artistes seulement.
async fn credits(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
    req: Request,
) -> Result<Served<CreditsOut>, ApiError> {
    let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
    let details = match q.get("details") {
        None => true,
        Some(raw) => super::parse_bool(raw).ok_or_else(|| {
            super::invalid(["query", "details"], "bool_parsing", "Input should be a valid boolean, unable to interpret input".into(), serde_json::json!(raw), serde_json::Value::Null)
        })?,
    };
    let track = track_info(&s, v, &id).await?;
    let (mut label, mut release_date, mut genres, mut written) = (None, None, Vec::new(), Vec::new());
    if details {
        let meta = async {
            match (&track.album_source_id, v) {
                (Some(album), Src::Deezer) if !album.is_empty() => s.deezer.album_meta(album).await.ok(),
                _ => None,
            }
        };
        let mb = async {
            match track.isrc.as_deref().filter(|i| !i.is_empty()) {
                Some(isrc) => s.musicbrainz.credits_by_isrc(isrc).await.unwrap_or_else(|e| {
                    tracing::debug!("MusicBrainz indisponible : {}", e.0);
                    Vec::new()
                }),
                None => Vec::new(),
            }
        };
        let (meta, credits) = tokio::join!(meta, mb);
        if let Some(m) = meta {
            (label, release_date, genres) = (m.label, m.release_date, m.genres);
        }
        written = credits;
    }
    let artists = if track.artists.is_empty() {
        vec![serde_json::json!({"name": track.artist, "source_id": track.artist_source_id, "role": "main"})]
    } else {
        track.artists.clone()
    };
    Ok(Served::Here(Json(CreditsOut {
        artists,
        credits: written,
        album: track.album.clone(),
        label,
        release_date: release_date.or(track.year.clone()),
        genres,
        isrc: track.isrc.clone(),
        disc_number: track.disc_number,
        track_number: track.track_number,
        duration_seconds: track.duration_seconds,
    })))
}

/// Fiche artiste (sans cache supplémentaire).
pub(super) async fn artist_info(s: &AppState, v: Src, id: &str) -> Result<ArtistInfo, ApiError> {
    match v {
        Src::Deezer => s.deezer.artist(id).await.map_err(provider),
        Src::Apple => s.apple.artist(id).await.map_err(provider),
        Src::Spotify => Err(spotify_unavailable()),
    }
}

/// Biographie Wikipédia ; 404 quand aucune page de musicien n'est trouvée.
async fn bio(
    State(s): State<AppState>,
    _: Approved,
    Path((source, id)): Path<(String, String)>,
    req: Request,
) -> Result<Served<serde_json::Value>, ApiError> {
    let v = ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify);
    let artist = artist_info(&s, v, &id).await?;
    match crate::artist_bio::get_bio(&artist.name).await {
        Some(b) => Ok(Served::Here(Json(b))),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "Pas de biographie pour cet artiste.")),
    }
}
