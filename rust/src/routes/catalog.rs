//! Catalogue : fiches Deezer, Apple Music, Spotify (sans API), exclus, titres YouTube et SoundCloud, playlists YouTube. Le reste (artistes YouTube,
//! radios et populaires YouTube/SoundCloud, crédits et bio de ces sources) est relayé à Python.

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::get,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::invalid;
use crate::{
    app::AppState,
    apple_motion,
    models::release_moment,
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
        .route("/albums/{source}/{source_id}/motion", get(album_motion))
        .route("/albums/{source}/{source_id}/motion/{kind}", get(album_motion_file))
        .route("/artists/{source}/{source_id}/motion", get(artist_motion))
        .route("/artists/{source}/{source_id}/albums", get(artist_albums))
        .route("/releases/upcoming", get(upcoming_releases))
        .route("/playlists/{source}/{source_id}", get(playlist))
        .route("/artists/{source}/{source_id}", get(artist))
        .route("/artists/{source}/{source_id}/top-tracks", get(top_tracks))
        .route("/artists/{source}/{source_id}/related", get(related))
        .route("/artists/{source}/{source_id}/bio", get(bio))
        .route("/artists/{source}/{source_id}/radio", get(radio))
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

/// Fiche d'album ou d'artiste d'une source portée ; `None` : à Python (Spotify avec identifiants, YouTube sans yt-dlp).
async fn full_album(s: &AppState, source: &str, id: &str) -> Option<Result<AlbumInfo, ApiError>> {
    if needs_python(s, source) { None } else { Some(any_album(s, source, id).await) }
}

async fn artist_name(s: &AppState, source: &str, id: &str) -> Option<Result<String, ApiError>> {
    if source == "youtube" {
        return Some(youtube_artist(s, id).await.map(|page| page.name));
    }
    match src(s, source) {
        Some(v) => Some(artist_info(s, v, id).await.map(|a| a.name)),
        None => None,
    }
}

async fn album(State(s): State<AppState>, Approved(c): Approved, Path((source, id)): Path<(String, String)>, req: Request) -> Result<Served<Value>, ApiError> {
    let Some(found) = full_album(&s, &source, &id).await else { return Ok(Served::Python(proxy::fallback(State(s), req).await)) };
    let mut a = found?;
    // Pochette (et titres, pour un album annoncé) qui manquent : Apple Music.
    apple_motion::enrich_album(&mut a).await;
    repo::history_add(&s.db, c.user_id, &a.source, &a.source_id, &a.title, Some(&a.artist), a.cover_url.as_deref()).await.map_err(ApiError::internal)?;
    let mut out = serde_json::to_value(Album::from(a)).map_err(|e| ApiError::internal(e))?;
    super::exclusives::add_to_album(&s, req.headers(), &mut out).await?;
    Ok(Served::Here(Json(out)))
}

/// Pochette animée d'Apple Music (flux HLS muet) ; 404 s'il n'y en a pas.
async fn album_motion(State(s): State<AppState>, _: Approved, Path((source, id)): Path<(String, String)>, req: Request) -> Result<Served<Value>, ApiError> {
    let Some(found) = full_album(&s, &source, &id).await else { return Ok(Served::Python(proxy::fallback(State(s), req).await)) };
    let a = found?;
    let motion = apple_motion::album_motion(&a.title, &a.artist).await;
    motion.map(|m| Served::Here(Json(m))).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Pas de pochette animée pour cet album."))
}

/// La pochette animée en MP4 (3:4 ou 1:1), pour l'écran verrouillé d'iOS 26 : `tall.mp4` ou `square.mp4`.
async fn album_motion_file(State(s): State<AppState>, _: Approved, Path((source, id, file)): Path<(String, String, String)>, req: Request) -> Result<Response, ApiError> {
    let Some(kind) = file.strip_suffix(".mp4") else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Not Found")) };
    if !matches!(kind, "tall" | "square") {
        return Err(invalid(["path", "kind"], "literal_error", "Input should be 'tall' or 'square'".into(), json!(kind), json!({"expected": "'tall' or 'square'"})));
    }
    let Some(found) = full_album(&s, &source, &id).await else { return Ok(proxy::fallback(State(s), req).await) };
    let a = found?;
    let motion = apple_motion::album_motion(&a.title, &a.artist).await;
    let Some(video) = motion.as_ref().and_then(|m| m[kind].as_str()) else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Pas de pochette animée pour cet album.")) };
    let folder = s.settings.downloads_dir.parent().unwrap_or(&s.settings.downloads_dir).join("motion");
    let Some(path) = apple_motion::mp4_for(video, &folder, &s.settings.ffmpeg_path).await else {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "Conversion de la pochette animée impossible."));
    };
    super::stream::serve_file(s, req, path.to_string_lossy().into_owned(), "video/mp4".into(), false, Vec::new()).await
}

/// Portrait animé et logo d'un artiste ; 404 s'il n'y en a pas.
async fn artist_motion(State(s): State<AppState>, _: Approved, Path((source, id)): Path<(String, String)>, req: Request) -> Result<Served<Value>, ApiError> {
    let Some(name) = artist_name(&s, &source, &id).await else { return Ok(Served::Python(proxy::fallback(State(s), req).await)) };
    let motion = apple_motion::artist_motion(&name?, &s.settings.ffmpeg_path).await;
    motion.map(|m| Served::Here(Json(m))).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Ni vidéo ni logo pour cet artiste."))
}

#[derive(Serialize)]
struct ArtistAlbums {
    upcoming: Vec<Album>,
    albums: Vec<Album>,
    singles: Vec<Album>,
    other_versions: Vec<Album>,
}

/// YouTube Music n'a pas d'albums exploitables : on prend alors la discographie de l'homonyme exact chez Deezer.
async fn youtube_discography(s: &AppState, id: &str) -> (Vec<AlbumInfo>, Vec<AlbumInfo>) {
    let found = async {
        let name = youtube_artist(s, id).await.ok()?.name;
        let ranked = crate::search::rank_artists(&name, s.deezer.search_artists(&name, 5).await.ok()?);
        let twin = ranked.first().filter(|a| crate::deezer::artist_key(&a.name) == crate::deezer::artist_key(&name))?;
        s.deezer.artist_albums(&twin.source_id, None).await.ok()
    };
    found.await.unwrap_or_default()
}

/// À venir, du plus proche au plus lointain.
fn ahead_of(albums: &[AlbumInfo]) -> Vec<usize> {
    let mut at: Vec<usize> = (0..albums.len()).filter(|i| apple_motion::is_upcoming(albums[*i].release_date.as_deref())).collect();
    at.sort_by_key(|i| (release_moment(albums[*i].release_date.as_deref()), albums[*i].title.clone()));
    at
}

/// Albums et singles, du plus récent au plus ancien, une seule édition de chaque ; les autres dans `other_versions`. Les sorties
/// annoncées restent dans ces listes (une ancienne app les perdrait) et sont en plus rappelées dans `upcoming`.
async fn artist_albums(State(s): State<AppState>, _: Approved, Path((source, id)): Path<(String, String)>, req: Request) -> Result<Served<ArtistAlbums>, ApiError> {
    let (mut albums, singles) = if source == "youtube" {
        youtube_discography(&s, &id).await
    } else {
        albums_of(&s, ported!(s, source, req, Src::Deezer, Src::Apple, Src::Spotify), &id).await?
    };
    let split = albums.len();
    albums.extend(singles);
    // Pochettes manquantes (annoncé, ou jamais fournie) : Apple Music en secours.
    let ahead = ahead_of(&albums);
    let mut bare = 0;
    let mut wanted: Vec<&mut AlbumInfo> = Vec::new();
    for (i, a) in albums.iter_mut().enumerate() {
        if ahead.contains(&i) {
            wanted.push(a);
        } else if a.cover_url.as_deref().is_none_or(str::is_empty) && bare < apple_motion::MAX_COVER_LOOKUPS {
            bare += 1;
            wanted.push(a);
        }
    }
    apple_motion::enrich_albums(wanted).await;
    let upcoming: Vec<Album> = ahead_of(&albums).into_iter().map(|i| albums[i].clone().into()).collect();
    let singles = albums.split_off(split);
    let (main_albums, mut others) = versions::split_versions(albums);
    let (main_singles, other_singles) = versions::split_versions(singles);
    others.extend(other_singles);
    Ok(Served::Here(Json(ArtistAlbums {
        upcoming,
        albums: main_albums.into_iter().map(Into::into).collect(),
        singles: main_singles.into_iter().map(Into::into).collect(),
        other_versions: versions::newest_first(others).into_iter().map(Into::into).collect(),
    })))
}

/// Sorties annoncées chez tes artistes les plus écoutés, la plus proche d'abord.
async fn upcoming_releases(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<Album>>, ApiError> {
    let artists = super::extras::favourite_artists(&s, c.user_id).await?;
    let found: Vec<(Vec<AlbumInfo>, Vec<AlbumInfo>)> = futures_util::StreamExt::collect(futures_util::StreamExt::buffered(
        futures_util::stream::iter(artists.into_iter().map(|(name, id)| {
            let s = s.clone();
            async move {
                s.deezer.artist_albums(&id, Some(&name)).await.unwrap_or_else(|e| {
                    tracing::info!("Sorties annoncées de {name} indisponibles : {e}");
                    Default::default()
                })
            }
        })),
        4,
    ))
    .await;
    let mut unique: Vec<AlbumInfo> = Vec::new();
    for a in found.into_iter().flat_map(|(albums, singles)| albums.into_iter().chain(singles)).filter(|a| apple_motion::is_upcoming(a.release_date.as_deref())) {
        match unique.iter_mut().find(|u| u.source == a.source && u.source_id == a.source_id) {
            Some(same) => *same = a,
            None => unique.push(a),
        }
    }
    let mut ahead: Vec<AlbumInfo> = ahead_of(&unique).into_iter().take(12).map(|i| unique[i].clone()).collect();
    apple_motion::enrich_albums(ahead.iter_mut().collect()).await;
    Ok(Json(ahead.into_iter().map(Into::into).collect()))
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

/// Albums et singles, du plus récent au plus ancien, une seule édition de chaque ; les éditions
/// écartées (deluxe, remasterisé…) vont dans `other_versions`.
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
