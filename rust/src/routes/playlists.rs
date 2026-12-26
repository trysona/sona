//! `/me/playlists` : création, lecture, modification, ajout / retrait / ordre des
//! morceaux. L'import (`playlist_import.rs`) est porté pour Deezer et les listes de l'app ;
//! les autres plateformes restent chez Python.

use std::collections::{BTreeSet, HashSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::SqlitePool;

use super::{ApiJson, check_items, check_len, exclusives::ExclusiveTrack, path_id, share::request_base};
use crate::{
    social,
    app::AppState,
    auth::{ApiError, Approved, Caller},
    models::Track,
    repo::{self, PLAYLIST_VISIBILITIES, Playlist, PlaylistEntry, PlaylistPatch, TrackIn},
};

pub(super) const KNOWN_SOURCES: [&str; 7] = ["deezer", "apple", "spotify", "youtube", "soundcloud", "upload", "exclusive"];
const DEFAULT_NAME: &str = "Nouvelle playlist";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me/playlists", get(list).post(create))
        .route("/me/playlists/{playlist_id}", get(read).patch(update).delete(delete))
        .route("/me/playlists/{playlist_id}/tracks", post(add_tracks))
        .route("/me/playlists/{playlist_id}/tracks/{entry_id}", axum::routing::delete(remove_track))
        .route("/me/playlists/{playlist_id}/order", put(reorder))
}

#[derive(Serialize)]
pub(super) struct PlaylistOut {
    id: i64,
    name: String,
    description: Option<String>,
    cover_url: Option<String>,
    covers: Vec<String>,
    origin: Option<String>,
    track_count: i64,
    duration_seconds: i64,
    import_status: String,
    import_total: Option<i64>,
    import_done: i64,
    import_missing: i64,
    import_error: Option<String>,
    updated_at: String,
    visibility: String,
    /// Faux pour une playlist d'un ami (partagée ou « à plusieurs »).
    is_owner: bool,
    owner_name: Option<String>,
    /// Peut ajouter, retirer, déplacer des titres (propriétaire, ou playlist « à plusieurs »).
    can_edit: bool,
    import_uncertain: i64,
    import_added: i64,
    synced_at: Option<String>,
    origin_url: Option<String>,
    /// L'image a été choisie par la personne (elle peut la retirer).
    custom_cover: bool,
}

impl PlaylistOut {
    pub(super) fn new(p: Playlist, viewer: i64, owner_name: Option<String>) -> Self {
        let is_owner = p.user_id == viewer;
        PlaylistOut {
            can_edit: is_owner || p.visibility == "collaborative",
            owner_name: if is_owner { None } else { owner_name },
            origin_url: if is_owner { p.origin_url } else { None },
            is_owner,
            id: p.id,
            name: p.name,
            description: p.description,
            cover_url: p.cover_url,
            covers: p.covers,
            origin: p.origin,
            track_count: p.track_count,
            duration_seconds: p.duration_seconds,
            import_status: p.import_status,
            import_total: p.import_total,
            import_done: p.import_done,
            import_missing: p.import_missing,
            import_error: p.import_error,
            updated_at: p.updated_at,
            visibility: p.visibility,
            import_uncertain: p.import_uncertain,
            import_added: p.import_added,
            synced_at: p.synced_at,
            custom_cover: p.custom_cover.is_some(),
        }
    }
}

#[derive(Serialize)]
struct PlaylistDetailOut {
    #[serde(flatten)]
    playlist: PlaylistOut,
    entries: Vec<EntryOut>,
}

#[derive(Serialize)]
struct EntryOut {
    entry_id: i64,
    track: EntryTrack,
}

/// Un exclu garde sa fiche complète (étiquette, qualité, identité, pochette du jour) ; les autres titres, ce que la playlist a noté.
#[derive(Serialize)]
#[serde(untagged)]
enum EntryTrack {
    Saved(Box<Track>),
    Exclusive(Box<ExclusiveTrack>),
}

async fn entries_out(s: &AppState, base: &str, entries: Vec<PlaylistEntry>) -> Result<Vec<EntryOut>, ApiError> {
    let ids: HashSet<String> = entries.iter().filter(|e| e.track.source == "exclusive").map(|e| e.track.source_id.clone()).collect();
    let known = super::exclusives::tracks_by_id(s, base, &ids).await?;
    Ok(entries
        .into_iter()
        .map(|e| EntryOut {
            entry_id: e.entry_id,
            track: match known.get(&e.track.source_id).filter(|_| e.track.source == "exclusive") {
                Some(t) => EntryTrack::Exclusive(Box::new(t.clone())),
                None => EntryTrack::Saved(Box::new(e.track)),
            },
        })
        .collect())
}

fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "Playlist introuvable.")
}

/// Playlist du compte appelant (renommer, supprimer…).
pub(super) async fn owned(db: &SqlitePool, user_id: i64, id: i64) -> Result<Playlist, ApiError> {
    repo::playlist_get(db, user_id, id).await.map_err(ApiError::internal)?.ok_or_else(not_found)
}

/// Lisible (à soi, ou partagée par un ami), ou modifiable (à soi, ou « à plusieurs » d'un ami) quand `edit`.
async fn accessible(s: &AppState, c: &Caller, id: i64, edit: bool) -> Result<Playlist, ApiError> {
    let Some(p) = repo::playlist_by_id(&s.db, id).await.map_err(ApiError::internal)? else {
        // Import raté, playlist retirée : l'app qui la suivait apprend pourquoi.
        return Err(crate::import_playlist::given_up(id).map_or_else(not_found, |reason| ApiError::new(StatusCode::NOT_FOUND, &reason)));
    };
    if p.user_id == c.user_id {
        return Ok(p);
    }
    let allowed: &[&str] = if edit { &["collaborative"] } else { &["friends", "collaborative"] };
    // Même réponse qu'une playlist inexistante : rien ne fuit.
    if allowed.contains(&p.visibility.as_str()) && social::playlist_owners(s, c.account.as_ref()).await.contains(&p.user_id) {
        Ok(p)
    } else {
        Err(not_found())
    }
}

pub(super) async fn out(db: &SqlitePool, user_id: i64, p: Playlist) -> Result<PlaylistOut, ApiError> {
    let owner_name = if p.user_id == user_id {
        None
    } else {
        let owner = repo::account_by_user_id(db, p.user_id).await.map_err(ApiError::internal)?;
        owner.map(|o| o.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| o.username()))
    };
    Ok(PlaylistOut::new(p, user_id, owner_name))
}

async fn detail(s: &AppState, c: &Caller, headers: &HeaderMap, id: i64) -> Result<PlaylistDetailOut, ApiError> {
    let (db, user_id) = (&s.db, c.user_id);
    let playlist = accessible(s, c, id, false).await?;
    let entries = repo::playlist_tracks(db, id).await.map_err(ApiError::internal)?;
    let entries = entries_out(s, &request_base(headers), entries).await?;
    Ok(PlaylistDetailOut { playlist: out(db, user_id, playlist).await?, entries })
}

/// On ne met dans une playlist que SES fichiers (« Mes fichiers ») : les autres ne pourraient pas les écouter.
/// Les exclus, eux, s'écoutent par tous les comptes : il suffit qu'ils existent.
pub(super) async fn check_own_files<'a>(db: &SqlitePool, user_id: i64, tracks: impl Iterator<Item = (&'a str, &'a str)>) -> Result<(), ApiError> {
    for (source, id) in tracks {
        if source == "exclusive" && repo::exclusive_get(db, id).await.map_err(ApiError::internal)?.is_none() {
            return Err(super::exclusives::not_found());
        }
        if source != "upload" {
            continue;
        }
        let owned: Option<i64> = sqlx::query_scalar("SELECT 1 FROM uploads WHERE id=? AND user_id=?").bind(id).bind(user_id).fetch_optional(db).await.map_err(ApiError::internal)?;
        if owned.is_none() {
            return Err(ApiError::new(StatusCode::NOT_FOUND, "Fichier introuvable."));
        }
    }
    Ok(())
}

fn check_tracks(tracks: &[TrackIn]) -> Result<(), ApiError> {
    let unknown: BTreeSet<&str> =
        tracks.iter().map(|t| t.source.as_str()).filter(|s| !KNOWN_SOURCES.contains(s)).collect();
    if unknown.is_empty() {
        return Ok(());
    }
    let list: Vec<&str> = unknown.into_iter().collect();
    Err(ApiError::new(StatusCode::BAD_REQUEST, &format!("Source inconnue : {}", list.join(", "))))
}

async fn list(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Vec<PlaylistOut>>, ApiError> {
    let mut playlists = repo::playlist_list_with_collaborative(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    // « À plusieurs » : entre amis seulement.
    if playlists.iter().any(|p| p.user_id != c.user_id) {
        let friends = social::playlist_owners(&s, c.account.as_ref()).await;
        playlists.retain(|p| p.user_id == c.user_id || friends.contains(&p.user_id));
    }
    let mut result = Vec::with_capacity(playlists.len());
    for p in playlists {
        result.push(out(&s.db, c.user_id, p).await?);
    }
    Ok(Json(result))
}

#[derive(Deserialize)]
struct Create {
    name: String,
    description: Option<String>,
    #[serde(default)]
    tracks: Vec<TrackIn>,
}

async fn create(
    State(s): State<AppState>,
    Approved(c): Approved,
    headers: HeaderMap,
    ApiJson(body): ApiJson<Create>,
) -> Result<(StatusCode, Json<PlaylistDetailOut>), ApiError> {
    check_len("name", &body.name, 1, 200)?;
    if let Some(d) = &body.description {
        check_len("description", d, 0, 1000)?;
    }
    check_items("tracks", body.tracks.len(), 0, 1000)?;
    check_tracks(&body.tracks)?;
    check_own_files(&s.db, c.user_id, body.tracks.iter().map(|t| (t.source.as_str(), t.source_id.as_str()))).await?;
    let name = Some(body.name.trim()).filter(|n| !n.is_empty()).unwrap_or(DEFAULT_NAME);
    let id = repo::playlist_create(&s.db, c.user_id, name, body.description.as_deref()).await.map_err(ApiError::internal)?;
    repo::playlist_add_tracks(&s.db, id, &body.tracks).await.map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(detail(&s, &c, &headers, id).await?)))
}

async fn read(
    State(s): State<AppState>,
    Approved(c): Approved,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<PlaylistDetailOut>, ApiError> {
    Ok(Json(detail(&s, &c, &headers, path_id(&id, "playlist_id")?).await?))
}

/// Champ présent mais `null` (`Some(None)`) ≠ champ absent (`None`) : Python
/// distingue les deux (`exclude_unset`).
pub(super) fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct Update {
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    visibility: Option<Option<String>>,
}

async fn update(
    State(s): State<AppState>,
    Approved(c): Approved,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<Update>,
) -> Result<Json<PlaylistOut>, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    if let Some(Some(n)) = &body.name {
        check_len("name", n, 1, 200)?;
    }
    if let Some(Some(d)) = &body.description {
        check_len("description", d, 0, 1000)?;
    }
    owned(&s.db, c.user_id, id).await?;
    // Un nom `null` ou blanc redevient « Nouvelle playlist », comme côté Python.
    let name = body.name.map(|n| n.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(DEFAULT_NAME).to_owned());
    // Une visibilité `null` est refusée comme une inconnue.
    let visibility = match body.visibility {
        None => None,
        Some(v) => match v.filter(|v| PLAYLIST_VISIBILITIES.contains(&v.as_str())) {
            Some(v) => Some(v),
            None => {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    &format!("Visibilité inconnue (attendu : {})", PLAYLIST_VISIBILITIES.join(", ")),
                ));
            }
        },
    };
    if name.is_some() || body.description.is_some() || visibility.is_some() {
        repo::playlist_update(&s.db, id, PlaylistPatch { name, description: body.description, visibility })
            .await
            .map_err(ApiError::internal)?;
    }
    Ok(Json(out(&s.db, c.user_id, owned(&s.db, c.user_id, id).await?).await?))
}

async fn delete(State(s): State<AppState>, Approved(c): Approved, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    let playlist = owned(&s.db, c.user_id, id).await?;
    repo::playlist_delete(&s.db, c.user_id, id).await.map_err(ApiError::internal)?;
    super::uploads::erase_cover(&s, playlist.custom_cover.as_deref()).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AddTracks {
    tracks: Vec<TrackIn>,
}

async fn add_tracks(
    State(s): State<AppState>,
    Approved(c): Approved,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<AddTracks>,
) -> Result<Json<PlaylistDetailOut>, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    check_items("tracks", body.tracks.len(), 1, 1000)?;
    accessible(&s, &c, id, true).await?;
    check_tracks(&body.tracks)?;
    check_own_files(&s.db, c.user_id, body.tracks.iter().map(|t| (t.source.as_str(), t.source_id.as_str()))).await?;
    repo::playlist_add_tracks(&s.db, id, &body.tracks).await.map_err(ApiError::internal)?;
    Ok(Json(detail(&s, &c, &headers, id).await?))
}

async fn remove_track(
    State(s): State<AppState>,
    Approved(c): Approved,
    headers: HeaderMap,
    Path((id, entry_id)): Path<(String, String)>,
) -> Result<Json<PlaylistDetailOut>, ApiError> {
    let (id, entry_id) = (path_id(&id, "playlist_id")?, path_id(&entry_id, "entry_id")?);
    accessible(&s, &c, id, true).await?;
    repo::playlist_remove_entry(&s.db, id, entry_id).await.map_err(ApiError::internal)?;
    Ok(Json(detail(&s, &c, &headers, id).await?))
}

#[derive(Deserialize)]
struct Reorder {
    entry_ids: Vec<i64>,
}

async fn reorder(
    State(s): State<AppState>,
    Approved(c): Approved,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<Reorder>,
) -> Result<Json<PlaylistDetailOut>, ApiError> {
    let id = path_id(&id, "playlist_id")?;
    accessible(&s, &c, id, true).await?;
    repo::playlist_reorder(&s.db, id, &body.entry_ids).await.map_err(ApiError::internal)?;
    Ok(Json(detail(&s, &c, &headers, id).await?))
}
