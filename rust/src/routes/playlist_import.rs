//! Import de playlists (`app/api/routers/playlists.py`) : lancer un import, suivre son rapport, corriger un titre,
//! resynchroniser. Rust lit les playlists Deezer, Apple Music, YouTube, SoundCloud (playlists et likes), Spotify sans API (les 100 premiers titres) et celles envoyées
//! par l'app (`/import-tracks`) ; seul Spotify avec API part chez Python (les liens courts sont suivis ici).

use std::collections::HashMap;

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Path, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    body_error, check_items, check_len, decode_body, path_id,
    playlists::{KNOWN_SOURCES, PlaylistOut, check_own_files, out, owned},
};
use crate::{
    app::AppState,
    limits,
    auth::{ApiError, Approved},
    import_playlist::{self, ExternalPlaylist, FirstRead},
    models::{Track, TrackInfo},
    proxy,
    routes::admin_youtube::source_from_url,
    repo::{self, ImportItem, Val},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me/playlists/import", post(import))
        .route("/me/playlists/import-tracks", post(import_tracks))
        .route("/me/playlists/{playlist_id}/reimport", post(reimport))
        .route("/me/playlists/{playlist_id}/sync", post(reimport))
        .route("/me/playlists/{playlist_id}/import", get(report))
        .route("/me/playlists/{playlist_id}/import/{item_id}", post(fix))
}


fn bad(msg: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

fn internal(e: sqlx::Error) -> ApiError {
    ApiError::internal(e)
}

async fn read_body(req: Request) -> Result<(axum::http::request::Parts, axum::body::Bytes), ApiError> {
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 8 * 1024 * 1024).await.map_err(ApiError::internal)?;
    Ok((parts, bytes))
}

fn accepted(p: PlaylistOut) -> Response {
    (StatusCode::ACCEPTED, Json(p)).into_response()
}

// ── Lancer un import ─────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ImportReq {
    url: String,
}

async fn import(State(s): State<AppState>, Approved(c): Approved, req: Request) -> Result<Response, ApiError> {
    limits::heavy(&c, "import", 6)?;
    let (parts, bytes) = read_body(req).await?;
    let mut body: ImportReq = decode_body(&bytes)?;
    // Large : liens de titres Spotify collés d'un coup, ou fichier Exportify, lus chez Python.
    check_len("url", &body.url, 1, 3_000_000)?;
    if body.url.contains("spotify") && body.url.matches("/track/").count() + body.url.matches("spotify:track:").count() >= 2 {
        return Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await);
    }
    body.url = crate::links::spotify_uris_to_links(&body.url).into_owned();
    let Some(link) = import_playlist::detect_link(&body.url, !s.settings.spotify_configured).await else {
        let Some(url) = crate::links::extract_first_url(&body.url) else {
            return Err(bad("Colle le lien de partage d'une playlist Deezer, Spotify, Apple Music, YouTube ou SoundCloud."));
        };
        // Spotify avec identifiants d'API (et ses liens courts) : chez Python.
        if s.settings.spotify_configured && url.contains("spotify") {
            return Ok(proxy::fallback(State(s), Request::from_parts(parts, Body::from(bytes))).await);
        }
        return Err(bad(match crate::links::expand(url.trim_end_matches([')', '.', ',', ';', '»', '"', '\''])).await {
            Some(_) => "Ce lien n'est pas celui d'une playlist.",
            None => "Lien non reconnu : seules les playlists Deezer, Spotify, Apple Music, YouTube (Music) et SoundCloud (playlists et likes) s'importent.",
        }));
    };
    // Lue d'abord, créée ensuite : un lien illisible répond par sa raison, sans playlist vide.
    let id = match import_playlist::read_first(&s, link).await {
        FirstRead::Failed(reason) => return Err(bad(&reason)),
        FirstRead::Ready(link, playlist) => {
            let name: String = playlist.name.chars().take(200).collect();
            let id = repo::playlist_create_import(&s.db, c.user_id, &name, link.source, Some(&link.url)).await.map_err(internal)?;
            import_playlist::spawn_import(s.clone(), id, Some(link), false, Some(playlist));
            id
        }
        FirstRead::Slow(link, reading) => {
            let id = repo::playlist_create_import(&s.db, c.user_id, "Import en cours…", link.source, Some(&link.url)).await.map_err(internal)?;
            import_playlist::spawn_slow_import(s.clone(), id, link, reading);
            id
        }
    };
    Ok(accepted(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

#[derive(Deserialize)]
struct DeviceTrack {
    title: String,
    artist: String,
    album: Option<String>,
    duration_seconds: Option<i64>,
    apple_id: Option<String>,
}

#[derive(Deserialize)]
struct ImportTracksReq {
    name: String,
    tracks: Vec<DeviceTrack>,
    /// Resynchroniser cette playlist au lieu d'en créer une.
    playlist_id: Option<i64>,
    /// Identifiant public Apple Music (`pl.…`), pour la pochette.
    apple_playlist_id: Option<String>,
}

async fn mark_importing(s: &AppState, id: i64) -> Result<(), ApiError> {
    repo::playlist_update_fields(
        &s.db,
        id,
        vec![("import_status", Val::Text(Some("importing".into()))), ("import_total", Val::Int(None)), ("import_done", Val::Int(Some(0))), ("import_error", Val::Text(None))],
    )
    .await
    .map_err(internal)
}

/// Playlist lue par l'app dans la bibliothèque Musique de l'iPhone : la liste complète, là où la page publique d'Apple s'arrête à 300.
async fn import_tracks(State(s): State<AppState>, Approved(c): Approved, req: Request) -> Result<Response, ApiError> {
    limits::heavy(&c, "import", 6)?;
    let (_, bytes) = read_body(req).await?;
    let body: ImportTracksReq = decode_body(&bytes)?;
    check_len("name", &body.name, 1, 200)?;
    check_items("tracks", body.tracks.len(), 1, 3000)?;
    for (i, t) in body.tracks.iter().enumerate() {
        for (field, value) in [("title", &t.title), ("artist", &t.artist)] {
            if value.is_empty() {
                return Err(body_error(vec![json!("body"), json!("tracks"), json!(i), json!(field)], "string_too_short", "String should have at least 1 character".into(), json!(value), json!({ "min_length": 1 })));
            }
        }
    }
    let tracks: Vec<TrackInfo> = body
        .tracks
        .into_iter()
        .map(|t| {
            let apple_id = t.apple_id.as_deref().map(str::trim).filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).unwrap_or("").to_owned();
            TrackInfo { release_date: None, popularity: None, source: "apple".into(), source_id: apple_id, title: t.title, artist: t.artist, album: t.album, year: None, duration_seconds: t.duration_seconds, cover_url: None, artist_source_id: None, album_source_id: None, preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: Vec::new() }
        })
        .collect();
    let name = body.name.trim().to_owned();
    let replace = body.playlist_id.is_some();
    let id = match body.playlist_id {
        Some(id) => {
            let target = repo::playlist_by_id(&s.db, id).await.map_err(internal)?;
            let Some(target) = target.filter(|p| p.user_id == c.user_id && p.origin.as_deref() == Some("apple") && p.origin_url.as_deref().is_none_or(str::is_empty)) else {
                return Err(bad("Cette playlist ne vient pas de la bibliothèque de l'iPhone."));
            };
            if target.import_status == "importing" {
                return Err(bad("Import déjà en cours."));
            }
            mark_importing(&s, id).await?;
            id
        }
        None => repo::playlist_create_import(&s.db, c.user_id, &name.chars().take(200).collect::<String>(), "apple", None).await.map_err(internal)?,
    };
    let apple_id = body.apple_playlist_id.filter(|i| i.len() <= 103 && i.starts_with("pl.") && i.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
    let background = s.clone();
    tokio::spawn(async move {
        let cover_url = match apple_id {
            Some(apple_id) => crate::apple_playlist::playlist_cover(&background.apple, &apple_id).await,
            None => None,
        };
        let playlist = ExternalPlaylist { name, description: None, cover_url, tracks, note: None };
        import_playlist::run_import_now(background, id, None, replace, Some(playlist)).await;
    });
    Ok(accepted(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

/// Resynchronise une playlist importée : relit la playlist d'origine et ajoute les titres apparus depuis.
async fn reimport(State(s): State<AppState>, Approved(c): Approved, Path(id): Path<String>, req: Request) -> Result<Response, ApiError> {
    limits::heavy(&c, "import", 6)?;
    let id = path_id(&id, "playlist_id")?;
    let playlist = owned(&s.db, c.user_id, id).await?;
    let Some(origin_url) = playlist.origin_url.clone().filter(|u| !u.is_empty()) else {
        return Err(bad("Cette playlist n'a pas été importée : rien à mettre à jour."));
    };
    if playlist.import_status == "importing" {
        return Err(bad("Import déjà en cours."));
    }
    let Some(link) = import_playlist::detect_link(&origin_url, !s.settings.spotify_configured).await else {
        return Ok(proxy::fallback(State(s), req).await);
    };
    mark_importing(&s, id).await?;
    import_playlist::spawn_import(s.clone(), id, Some(link), true, None);
    Ok(accepted(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

// ── Rapport et corrections ───────────────────────────────────────────────────

#[derive(Serialize)]
struct ItemOut {
    id: Option<i64>,
    position: i64,
    status: String,
    reason: Option<String>,
    original: Track,
    matched: Option<Track>,
    entry_id: Option<i64>,
    fixed: bool,
}

impl From<ImportItem> for ItemOut {
    fn from(i: ImportItem) -> Self {
        ItemOut { id: i.id, position: i.position, status: i.status, reason: i.reason, original: i.original.into(), matched: i.matched.map(Into::into), entry_id: i.entry_id, fixed: i.fixed }
    }
}

async fn report(State(s): State<AppState>, Approved(c): Approved, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    let playlist = owned(&s.db, c.user_id, id).await?;
    let counts = repo::import_counts(&s.db, id).await.map_err(internal)?;
    let items = repo::import_items(&s.db, id, q.get("status").map(String::as_str)).await.map_err(internal)?;
    let count = |k: &str| counts.get(k).copied().unwrap_or(0);
    let items: Vec<ItemOut> = items.into_iter().map(Into::into).collect();
    Ok(Json(json!({
        "playlist": out(&s.db, c.user_id, playlist).await?,
        "counts": { "found": count("found"), "uncertain": count("uncertain"), "missing": count("missing") },
        "items": items,
    })))
}

#[derive(Deserialize)]
struct FixReq {
    action: String,
    track: Option<Track>,
    url: Option<String>,
}

fn track_to_info(t: Track) -> TrackInfo {
    TrackInfo { release_date: None, popularity: None, source: t.source, source_id: t.source_id, title: t.title, artist: t.artist, album: t.album, year: t.year, duration_seconds: t.duration_seconds, cover_url: t.cover_url, artist_source_id: t.artist_source_id, album_source_id: t.album_source_id, preview_url: None, isrc: None, bpm: None, disc_number: t.disc_number, track_number: t.track_number, artists: t.artists }
}

/// Lien YouTube / SoundCloud collé pour un titre importé. Pour un admin, sur un titre du catalogue : le lien devient la source audio
/// du titre (comme « Choisir la source » du diagnostic), pour tout le monde — la fiche, les paroles et la radio restent. Sinon : le titre
/// du lien prend sa place dans la playlist.
async fn fix_with_link(s: &AppState, is_admin: bool, playlist_id: i64, item_id: i64, url: &str) -> Result<ImportItem, ApiError> {
    let item = repo::import_item(&s.db, playlist_id, item_id).await.map_err(ApiError::internal)?.ok_or_else(|| bad("Ce titre n'est pas dans le rapport d'import."))?;
    let catalogue = item.matched.as_ref().filter(|m| is_admin && !matches!(m.source.as_str(), "youtube" | "soundcloud"));
    let found = source_from_url(s, url).await.map_err(|m| bad(&m))?;
    let fixed = if let Some(m) = catalogue {
        repo::unreject_source(&s.db, &m.source, &m.source_id, &found).await.map_err(ApiError::internal)?;
        repo::stream_source_set(&s.db, &m.source, &m.source_id, &found).await.map_err(ApiError::internal)?;
        s.playback.allow_source(&m.source, &m.source_id, &found);
        tracing::info!("Source {found} choisie à l'import pour {}:{}", m.source, m.source_id);
        import_playlist::fix_item(s, playlist_id, item_id, "accept", None).await
    } else {
        // Il se lira depuis cet audio-là.
        let mut track = match (found.strip_prefix("soundcloud:"), &s.playback.ytdlp) {
            (Some(id), _) => s.playback.soundcloud.track(id).await.map_err(|e| bad(&e.0))?,
            (None, Some(y)) => crate::media::youtube_video_info(y, &found).await.map_err(|e| bad(&e.0))?,
            (None, None) => return Err(bad("Vidéo YouTube indisponible.")),
        };
        (track.title, track.artist) = crate::media::split_video_title(&track.title, &track.artist);
        import_playlist::fix_item(s, playlist_id, item_id, "replace", Some(track)).await
    };
    fixed.map_err(|e| bad(&e.0))
}

/// Corrige un titre importé : le valider, le retirer, en choisir un autre dans la recherche, ou coller un lien YouTube / SoundCloud.
async fn fix(State(s): State<AppState>, Approved(c): Approved, Path((id, item)): Path<(String, String)>, req: Request) -> Result<Response, ApiError> {
    let (id, item) = (path_id(&id, "playlist_id")?, path_id(&item, "item_id")?);
    let (_, bytes) = read_body(req).await?;
    let body: FixReq = decode_body(&bytes)?;
    if let Some(u) = &body.url {
        check_len("url", u, 0, 500)?;
    }
    owned(&s.db, c.user_id, id).await?;
    if body.action == "link" {
        let fixed = fix_with_link(&s, c.is_owner(&s.settings), id, item, body.url.as_deref().unwrap_or("").trim()).await?;
        return Ok(Json(ItemOut::from(fixed)).into_response());
    }
    let fixed = match body.action.as_str() {
        "replace" => {
            let track = body.track.ok_or_else(|| bad("Choisis le titre à mettre à la place."))?;
            if !KNOWN_SOURCES.contains(&track.source.as_str()) {
                return Err(bad(&format!("Source inconnue : {}", track.source)));
            }
            check_own_files(&s.db, c.user_id, std::iter::once((track.source.as_str(), track.source_id.as_str()))).await?;
            import_playlist::fix_item(&s, id, item, "replace", Some(track_to_info(track))).await
        }
        "accept" | "remove" => import_playlist::fix_item(&s, id, item, &body.action, None).await,
        _ => return Err(bad("Correction inconnue (accept, remove, replace ou link).")),
    };
    let fixed = fixed.map_err(|e| bad(&e.0))?;
    Ok(Json(ItemOut::from(fixed)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Playlist de l'iPhone importée avant le rapport titre par titre : la resynchronisation ne vide rien.
    #[tokio::test]
    async fn iphone_sans_rapport_rien_n_est_vide() {
        use crate::import_playlist::{ExternalPlaylist, run_import_now};
        let s = crate::app::tests::state("http://127.0.0.1:1").await;
        sqlx::query("INSERT INTO playlists (id, user_id, name, origin, cover_url, created_at, updated_at) VALUES (52, 100, 'P', 'apple', 'https://p', 'x', 'x')").execute(&s.db).await.unwrap();
        sqlx::query("INSERT INTO playlist_tracks (id, playlist_id, position, source, source_id, title, artist, added_at) VALUES (7, 52, 0, 'apple', '111', 'T', 'A', 'x')").execute(&s.db).await.unwrap();
        let track = |id: &str, title: &str| TrackInfo { release_date: None, popularity: None, source: "apple".into(), source_id: id.into(), title: title.into(), artist: "A".into(), album: None, year: None, duration_seconds: None, cover_url: None, artist_source_id: None, album_source_id: None, preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: Vec::new() };
        let playlist = ExternalPlaylist { name: "P".into(), description: None, cover_url: None, tracks: vec![track("111", "T"), track("222", "Autre")], note: None };
        run_import_now(s.clone(), 52, None, true, Some(playlist)).await;
        let entries: Vec<(i64, String)> = sqlx::query_as("SELECT id, title FROM playlist_tracks WHERE playlist_id=52 ORDER BY position, id").fetch_all(&s.db).await.unwrap();
        assert_eq!((entries.len(), entries[0].0, entries[1].1.as_str()), (2, 7, "Autre"));
        let (cover, status): (Option<String>, String) = sqlx::query_as("SELECT cover_url, import_status FROM playlists WHERE id=52").fetch_one(&s.db).await.unwrap();
        assert_eq!((cover.as_deref(), status.as_str()), (Some("https://p"), "done"));
    }

    /// Import raté : une playlist neuve et vide disparaît, l'app apprend pourquoi ; une playlist remplie garde ses titres.
    #[tokio::test]
    async fn import_rate_sans_playlist_vide() {
        use crate::import_playlist::{ExternalPlaylist, run_import_now};
        let s = crate::app::tests::state("http://127.0.0.1:1").await;
        for id in [61, 62] {
            sqlx::query("INSERT INTO playlists (id, user_id, name, origin, import_status, created_at, updated_at) VALUES (?, 80, 'Import en cours…', 'spotify', 'importing', 'x', 'x')").bind(id).execute(&s.db).await.unwrap();
        }
        sqlx::query("INSERT INTO playlist_tracks (playlist_id, position, source, source_id, title, artist, added_at) VALUES (62, 0, 'apple', '1', 'T', 'A', 'x')").execute(&s.db).await.unwrap();
        for id in [61, 62] {
            run_import_now(s.clone(), id, None, false, Some(ExternalPlaylist { name: "P".into(), description: None, cover_url: None, tracks: Vec::new(), note: None })).await;
        }
        let left: Vec<(i64, String)> = sqlx::query_as("SELECT id, import_status FROM playlists WHERE id IN (61, 62)").fetch_all(&s.db).await.unwrap();
        assert_eq!(left, [(62, "failed".to_owned())]);
        let app = crate::app::router(s.clone());
        let (status, body) = crate::app::tests::call(&app, "GET", "tok-ok", "/me/playlists/61", None).await;
        assert_eq!((status.as_u16(), body.contains("Cette playlist est vide.")), (404, true));
    }

    /// Admin, titre du catalogue : le lien collé devient la source audio du titre, sans le remplacer.
    #[tokio::test]
    async fn lien_colle_par_un_admin() {
        let s = crate::app::tests::state("http://127.0.0.1:1").await;
        let matched = r#"{"source":"deezer","source_id":"5","title":"Layla","artist":"PNL","album":null,"year":null,"duration_seconds":null,"cover_url":null}"#;
        sqlx::query("INSERT INTO playlists (id, user_id, name, created_at, updated_at) VALUES (1, 1, 'P', 'x', 'x')").execute(&s.db).await.unwrap();
        sqlx::query("INSERT INTO playlist_import_items (id, playlist_id, position, origin_key, original, status, matched, updated_at) VALUES (9, 1, 0, 'k', ?, 'uncertain', ?, 'x')")
            .bind(matched)
            .bind(matched)
            .execute(&s.db)
            .await
            .unwrap();
        let item = fix_with_link(&s, true, 1, 9, "https://youtu.be/abcdefghijk").await.unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!((item.status.as_str(), item.matched.unwrap().source.as_str()), ("found", "deezer"));
        let source: String = sqlx::query_scalar("SELECT video_id FROM stream_sources WHERE source='deezer' AND source_id='5'").fetch_one(&s.db).await.unwrap();
        assert_eq!(source, "abcdefghijk");
        assert!(fix_with_link(&s, true, 1, 9, "https://example.com/x").await.is_err());
    }

    /// Une image choisie survit à la resynchronisation, est annoncée à l'appli et part avec la playlist.
    #[tokio::test]
    async fn image_choisie_gardee_puis_effacee() {
        use crate::import_playlist::{ExternalPlaylist, run_import_now};
        let s = crate::app::tests::state("http://127.0.0.1:1").await;
        let record = r#"{"token":"jeton-essai-rust","chunks":"[]"}"#;
        sqlx::query("INSERT INTO playlists (id, user_id, name, cover_url, custom_cover, created_at, updated_at) VALUES (41, 80, 'P', 'moi', ?, 'x', 'x')").bind(record).execute(&s.db).await.unwrap();
        sqlx::query("INSERT INTO playlist_import_items (playlist_id, position, origin_key, original, status, updated_at) VALUES (41, 0, 'spotify:x', ?, 'missing', 'x')")
            .bind(r#"{"source":"spotify","source_id":"x","title":"T","artist":"A"}"#)
            .execute(&s.db)
            .await
            .unwrap();
        // Un seul titre, déjà connu : la resynchronisation va au bout sans rien chercher en ligne.
        let known = serde_json::from_str(r#"{"source":"spotify","source_id":"x","title":"T","artist":"A"}"#).unwrap();
        let source = ExternalPlaylist { name: "P".into(), description: None, cover_url: Some("origine".into()), tracks: vec![known], note: None };
        run_import_now(s.clone(), 41, None, true, Some(source)).await;
        let (cover, state): (String, String) = sqlx::query_as("SELECT cover_url, import_status FROM playlists WHERE id=41").fetch_one(&s.db).await.unwrap();
        assert_eq!((cover.as_str(), state.as_str()), ("moi", "done"));

        let cache = s.settings.uploads_dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let copy = cache.join("pochette-jeton-essai-rust.jpg");
        std::fs::write(&copy, b"x").unwrap();
        let app = crate::app::router(s.clone());
        let (_, listed) = crate::app::tests::call(&app, "GET", "tok-ok", "/me/playlists", None).await;
        assert!(listed.contains(r#""custom_cover":true"#), "{listed}");
        let (status, _) = crate::app::tests::call(&app, "DELETE", "tok-ok", "/me/playlists/41", None).await;
        assert_eq!(status.as_u16(), 204);
        assert!(!copy.exists());
    }
}
