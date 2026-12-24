//! Exclus (`app/api/routers/exclusives.py`, `services/exclusives.py`) : lecture, identités, discographie, pochette,
//! modification des métadonnées. Restent chez Python tout ce qui touche au fichier audio : ajout, versions,
//! remplacement de pochette, suppression (sonde `mutagen` et envoi vers Discord).

use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{ApiJson, playlists::present, share::request_base};
use crate::{
    app::AppState,
    auth::{Admin, ApiError, Approved},
    discord_storage::{Chunk, DiscordStorage},
    repo::{self, Exclusive, ExclusiveVersion, Val},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/exclusives/status", get(status))
        .route("/exclusives", get(list))
        .route("/artists/{source}/{source_id}/exclusives", get(artist_exclusives))
        .route("/artists/{source}/{source_id}/personas", get(personas).put(set_personas))
        .route("/artists/{source}/{source_id}/discography", get(discography))
        .route("/exclusives/cover/{exclusive_id}", get(cover))
        .route("/exclusives/{exclusive_id}/versions", get(versions))
        .route("/exclusives/{exclusive_id}", patch(edit))
        .merge(super::exclusives_write::routes())
}

/// Un titre normal d'un album de plateforme : sans étiquette, absent des listes d'exclus.
const ALBUM_TRACK: &str = "titre";
pub(super) const KINDS: [(&str, &str); 3] = [("exclu", "Exclu"), ("inedit", "Inédit"), (ALBUM_TRACK, "")];
pub(super) const MAIN: &str = "main";

/// Artistes qui sortent leurs propres sons ici : ni tag « Exclu » ni année (`SELF_RELEASED` en Python).
fn self_released(row: &Exclusive) -> bool {
    row.artist_source.as_deref() == Some("exclusive") && row.artist_source_id.as_deref() == Some("zecki")
}

pub(super) fn internal(e: sqlx::Error) -> ApiError {
    ApiError::internal(e)
}

pub(super) fn storage(s: &AppState) -> DiscordStorage {
    DiscordStorage::new(s.settings.exclusives_webhook.as_deref()).with_key(s.settings.storage_key)
}

pub(super) fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "Exclu inconnu.")
}

// ── Versions et qualité ──────────────────────────────────────────────────────

/// Une des versions d'un exclu : l'original (`MAIN`) ou une ajoutée.
pub(super) struct Version {
    pub(super) id: String,
    mime: String,
    chunks: String,
    codec: Option<String>,
    lossless: bool,
    bitrate: Option<i64>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    filename: String,
    pub(super) size: i64,
}

impl Version {
    pub(super) fn filename(&self) -> &str {
        &self.filename
    }

    pub(super) fn chunks(&self) -> &str {
        &self.chunks
    }

    pub(super) fn mime(&self) -> &str {
        &self.mime
    }

    fn label(&self) -> String {
        // `Path(nom).suffix` : l'extension après le dernier point, ni en tête ni en queue de nom.
        let suffix = self.filename.rsplit(['/', '\\']).next().and_then(|n| n.rfind('.').filter(|i| *i > 0 && *i + 1 < n.len()).map(|i| n[i + 1..].to_uppercase()));
        let codec = self.codec.clone().filter(|c| !c.is_empty()).or(suffix).unwrap_or_else(|| "Audio".into());
        let mut parts = vec![codec];
        if self.lossless {
            if let (Some(depth), Some(rate)) = (self.bit_depth.filter(|d| *d != 0), self.sample_rate.filter(|r| *r != 0)) {
                parts.push(format!("{depth} bits / {} kHz", fmt_g(rate as f64 / 1000.0)));
            }
        } else if let Some(b) = self.bitrate.filter(|b| *b != 0) {
            parts.push(format!("{} kbps", (b as f64 / 1000.0).round_ties_even()));
        }
        parts.join(" ")
    }

    fn rank(&self) -> (i64, i64, i64, i64) {
        (i64::from(self.lossless), self.bit_depth.unwrap_or(0) * self.sample_rate.unwrap_or(0), self.bitrate.unwrap_or(0), self.size)
    }
}

/// `format(x, "g")` de Python : 6 chiffres significatifs, sans zéros inutiles.
fn fmt_g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let decimals = (5 - x.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{x:.decimals$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

pub(super) fn versions_of(row: &Exclusive, extras: &[ExclusiveVersion]) -> Vec<Version> {
    let main = Version { id: MAIN.into(), mime: row.mime.clone(), chunks: row.chunks.clone(), codec: row.codec.clone(), lossless: row.lossless != 0, bitrate: row.bitrate, sample_rate: row.sample_rate, bit_depth: row.bit_depth, filename: row.filename.clone(), size: row.size };
    std::iter::once(main)
        .chain(extras.iter().map(|e| Version { id: e.id.clone(), mime: e.mime.clone(), chunks: e.chunks.clone(), codec: e.codec.clone(), lossless: e.lossless != 0, bitrate: e.bitrate, sample_rate: e.sample_rate, bit_depth: e.bit_depth, filename: e.filename.clone(), size: e.size }))
        .collect()
}

/// `max(versions, key=rank)` : à égalité, la première gagne.
fn best(versions: &[Version]) -> &Version {
    versions.iter().fold(&versions[0], |top, v| if v.rank() > top.rank() { v } else { top })
}

/// La version à lire : celle demandée, sinon selon la qualité choisie (`standard` : la plus légère ; sinon la meilleure).
pub(super) fn pick_version<'a>(versions: &'a [Version], quality: &str, wanted: Option<&str>) -> &'a Version {
    if let Some(v) = wanted.and_then(|w| versions.iter().find(|v| v.id == w)) {
        return v;
    }
    if quality == "standard" {
        let key = |v: &Version| (v.rank().0, v.size);
        return versions.iter().fold(&versions[0], |low, v| if key(v) < key(low) { v } else { low });
    }
    best(versions)
}

// ── Titre au format de l'app ─────────────────────────────────────────────────

#[derive(Clone, Serialize)]
pub(super) struct ExclusiveTrack {
    source: &'static str,
    source_id: String,
    title: String,
    artist: String,
    album: Option<String>,
    year: Option<String>,
    duration_seconds: Option<i64>,
    cover_url: String,
    artist_source: Option<String>,
    artist_source_id: Option<String>,
    tag: Option<&'static str>,
    persona: Option<String>,
    track_number: Option<i64>,
    exclusive: bool,
    artists: [(); 0],
    quality: String,
    lossless: bool,
    versions: usize,
}

/// Adresse de la pochette, versionnée (le cache de l'app est long : sans `?v=`, une pochette remplacée n'apparaîtrait que le lendemain).
fn cover_url(base: &str, row: &Exclusive) -> String {
    let version = match row.cover_chunks.as_deref().filter(|c| !c.is_empty()) {
        Some(chunks) => hex::encode(Sha1::digest(chunks.as_bytes()))[..8].to_owned(),
        None => "0".into(),
    };
    format!("{base}/exclusives/cover/{}?v={version}", row.id)
}

pub(super) fn track(base: &str, row: &Exclusive, extras: &[ExclusiveVersion]) -> ExclusiveTrack {
    let versions = versions_of(row, extras);
    let top = best(&versions);
    ExclusiveTrack {
        source: "exclusive",
        source_id: row.id.clone(),
        title: row.title.clone(),
        artist: row.artist.clone(),
        album: row.album.clone(),
        year: row.year.clone().filter(|_| !self_released(row)),
        duration_seconds: row.duration_seconds,
        cover_url: cover_url(base, row),
        artist_source: row.artist_source.clone(),
        artist_source_id: row.artist_source_id.clone(),
        tag: (!self_released(row)).then(|| KINDS.iter().find(|(k, _)| *k == row.kind).map_or(KINDS[0].1, |(_, t)| t)).filter(|t| !t.is_empty()),
        persona: row.persona.clone(),
        track_number: row.track_number,
        exclusive: true,
        artists: [],
        quality: top.label(),
        lossless: top.lossless,
        versions: versions.len(),
    }
}

/// `GET /tracks/exclusive/{id}` : la fiche de l'API (`Track`), sans les champs propres aux exclus.
pub(super) async fn api_track(s: &AppState, headers: &HeaderMap, id: &str) -> Result<crate::models::Track, ApiError> {
    let row = repo::exclusive_get(&s.db, id).await.map_err(internal)?.ok_or_else(not_found)?;
    Ok(crate::models::Track { release_date: None, released: true,
        source: "exclusive".into(),
        source_id: row.id.clone(),
        title: row.title.clone(),
        artist: row.artist.clone(),
        album: row.album.clone(),
        year: row.year.clone().filter(|_| !self_released(&row)),
        duration_seconds: row.duration_seconds,
        cover_url: Some(cover_url(&request_base(headers), &row)),
        artist_source_id: row.artist_source_id.clone(),
        album_source_id: None,
        bpm: None,
        disc_number: None,
        track_number: row.track_number,
        artists: Vec::new(),
    })
}

async fn tracks(s: &AppState, base: &str, rows: &[Exclusive]) -> Result<Vec<ExclusiveTrack>, ApiError> {
    let extras = repo::exclusive_versions(&s.db, None).await.map_err(internal)?;
    Ok(rows.iter().map(|r| track(base, r, extras.get(&r.id).map_or(&[][..], Vec::as_slice))).collect())
}

/// Les exclus demandés, au format de l'app, par identifiant (ceux qui n'existent plus manquent).
pub(super) async fn tracks_by_id(s: &AppState, base: &str, ids: &HashSet<String>) -> Result<HashMap<String, ExclusiveTrack>, ApiError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut rows = repo::exclusive_list(&s.db, None).await.map_err(internal)?;
    rows.retain(|r| ids.contains(&r.id));
    Ok(tracks(s, base, &rows).await?.into_iter().map(|t| (t.source_id.clone(), t)).collect())
}

pub(super) async fn one_track(s: &AppState, base: &str, id: &str) -> Result<ExclusiveTrack, ApiError> {
    let row = repo::exclusive_get(&s.db, id).await.map_err(internal)?.ok_or_else(not_found)?;
    let extras = repo::exclusive_versions(&s.db, Some(id)).await.map_err(internal)?;
    Ok(track(base, &row, extras.get(id).map_or(&[][..], Vec::as_slice)))
}

// ── Exclus dans un album de plateforme ───────────────────────────────────────

/// Les exclus rangés dans cet album (même fiche artiste, même nom, avec un numéro) prennent leur place.
/// Un « titre d'album » remplace celui de la plateforme s'il y est déjà ; un exclu, lui, s'efface.
pub(super) async fn add_to_album(s: &AppState, headers: &HeaderMap, album: &mut Value) -> Result<(), ApiError> {
    let text = |k: &str| album[k].as_str().map(str::to_string);
    let (Some(source), Some(artist), Some(title)) = (text("source"), text("artist_source_id"), text("title")) else { return Ok(()) };
    let present: Vec<String> = album["tracks"].as_array().into_iter().flatten().filter_map(|t| t["title"].as_str().map(fold)).collect();
    let title = fold(&title);
    let mut rows = repo::exclusive_list(&s.db, Some((&source, &artist, ""))).await.map_err(internal)?;
    rows.retain(|r| {
        r.artist_source.as_deref() == Some(source.as_str())
            && r.track_number.is_some_and(|n| n <= present.len() as i64 + 1)
            && r.persona.as_deref().unwrap_or("").is_empty()
            && r.album.as_deref().is_some_and(|a| fold(a) == title)
            && (r.kind == ALBUM_TRACK || !present.contains(&fold(&r.title)))
    });
    if rows.is_empty() {
        return Ok(());
    }
    rows.sort_by_key(|r| r.track_number);
    let mut added = Vec::new();
    for (row, t) in rows.iter().zip(tracks(s, &request_base(headers), &rows).await?) {
        let mut t = serde_json::to_value(t).map_err(|e| ApiError::internal(e))?;
        let normal = row.kind == ALBUM_TRACK;
        if normal && row.cover_chunks.as_deref().unwrap_or("").is_empty() {
            t["cover_url"] = album["cover_url"].clone();
        }
        added.push((row.track_number.unwrap_or(1), normal, t));
    }
    place(album, added);
    Ok(())
}

fn place(album: &mut Value, added: Vec<(i64, bool, Value)>) {
    let Some(list) = album["tracks"].as_array_mut() else { return };
    for (number, normal, mut t) in added {
        let same = |o: &Value| fold(o["title"].as_str().unwrap_or("")) == fold(t["title"].as_str().unwrap_or(""));
        if let Some(at) = list.iter().position(same).filter(|_| normal) {
            for key in ["artists", "disc_number", "track_number"] {
                if let Some(v) = list[at].get(key) {
                    t[key] = v.clone();
                }
            }
            list[at] = t;
            continue;
        }
        list.insert((number.max(1) as usize - 1).min(list.len()), t);
    }
    // shortcut: la numérotation n'est refaite que sur un disque ; gérer les doubles albums quand il y en aura un.
    if list.iter().all(|t| t["disc_number"].as_i64().unwrap_or(1) == 1) {
        for (i, t) in list.iter_mut().enumerate() {
            t["track_number"] = json!(i + 1);
        }
    }
    let count = list.len();
    let seconds: i64 = list.iter().filter_map(|t| t["duration_seconds"].as_i64()).sum();
    album["track_count"] = json!(count);
    album["duration_seconds"] = json!(seconds);
}

#[cfg(test)]
mod album_tests {
    use super::*;

    #[test]
    fn personas_found_on_tracks_complete_the_list() {
        let row = |id: &str, persona: Option<&str>, order: i64| Exclusive {
            id: id.into(), title: id.into(), artist: "FEMTOGO".into(), artist_source: None, artist_source_id: None, year: None,
            kind: "exclu".into(), duration_seconds: None, mime: String::new(), filename: String::new(), size: 0, chunks: String::new(),
            codec: None, lossless: 0, bitrate: None, sample_rate: None, bit_depth: None, cover_chunks: None, cover_mime: None,
            persona: persona.map(Into::into), album: None, album_kind: None, track_number: None, release_order: Some(order),
        };
        let rows = [row("a", Some("baby hayabusa"), 5), row("b", Some("FEMTOGO"), 3), row("c", None, 1), row("d", Some("femtogo"), 9)];
        assert_eq!(known_personas(vec![], &rows), ["FEMTOGO", "baby hayabusa"]);
        assert_eq!(known_personas(vec!["Baby Hayabusa".into()], &rows), ["Baby Hayabusa", "FEMTOGO"]);
        assert!(known_personas(vec![], &rows[2..3]).is_empty());
    }

    #[test]
    fn an_exclusive_takes_its_number_in_the_album() {
        let mut album = json!({"tracks": [{"title": "Un", "duration_seconds": 10}, {"title": "Trois", "duration_seconds": 30}]});
        place(&mut album, vec![(2, false, json!({"title": "Deux", "duration_seconds": 20}))]);
        let got: Vec<_> = album["tracks"].as_array().unwrap().iter().map(|t| (t["title"].as_str().unwrap(), t["track_number"].as_i64().unwrap())).collect();
        assert_eq!(got, [("Un", 1), ("Deux", 2), ("Trois", 3)]);
        assert_eq!((album["track_count"].as_i64(), album["duration_seconds"].as_i64()), (Some(3), Some(60)));
    }

    #[test]
    fn an_album_track_replaces_the_one_of_the_platform() {
        let mut album = json!({"tracks": [{"title": "Un", "duration_seconds": 10}, {"title": "J’ai deux", "source": "deezer", "artists": ["a"], "duration_seconds": 30}]});
        place(&mut album, vec![(1, true, json!({"title": "J'ai Deux", "source": "exclusive", "artists": [], "duration_seconds": 20}))]);
        let list = album["tracks"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[1]["source"].as_str(), list[1]["track_number"].as_i64(), &list[1]["artists"]), (Some("exclusive"), Some(2), &json!(["a"])));
        assert_eq!(album["duration_seconds"].as_i64(), Some(30));
    }
}

// ── Lecture ──────────────────────────────────────────────────────────────────

async fn status(State(s): State<AppState>, Approved(c): Approved) -> Json<Value> {
    let enabled = storage(&s).enabled();
    Json(json!({ "enabled": enabled, "can_add": c.is_admin && enabled }))
}

async fn list(State(s): State<AppState>, _: Approved, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    listed(&s, &headers, repo::exclusive_list(&s.db, None).await.map_err(internal)?).await
}

/// `album_tracks` : les titres normaux rangés dans un album. Pas des exclus (ni recherche, ni accueil), mais leur artiste a
/// sa place sur la page des exclus.
async fn listed(s: &AppState, headers: &HeaderMap, rows: Vec<Exclusive>) -> Result<Json<Value>, ApiError> {
    let (albums, rows): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.kind == ALBUM_TRACK);
    let base = request_base(headers);
    Ok(Json(json!({ "tracks": tracks(s, &base, &rows).await?, "album_tracks": tracks(s, &base, &albums).await? })))
}

async fn artist_exclusives(
    State(s): State<AppState>,
    _: Approved,
    headers: HeaderMap,
    Path((source, source_id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let name = q.get("name").map_or("", String::as_str);
    let rows = repo::exclusive_list(&s.db, Some((&source, &source_id, name))).await.map_err(internal)?;
    listed(&s, &headers, rows).await
}

async fn personas(State(s): State<AppState>, _: Approved, Path((source, source_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let listed = repo::persona_list(&s.db, &source, &source_id).await.map_err(internal)?;
    let rows = repo::exclusive_list(&s.db, Some((&source, &source_id, ""))).await.map_err(internal)?;
    Ok(Json(json!({ "personas": known_personas(listed, &rows) })))
}

#[derive(Deserialize)]
struct PersonasBody {
    names: Vec<String>,
}

async fn set_personas(State(s): State<AppState>, _: Admin, Path((source, source_id)): Path<(String, String)>, ApiJson(body): ApiJson<PersonasBody>) -> Result<Json<Value>, ApiError> {
    let (mut names, mut seen) = (Vec::new(), HashSet::new());
    for raw in body.names {
        let name = raw.trim();
        if !name.is_empty() && seen.insert(name.to_lowercase()) {
            names.push(name.chars().take(100).collect::<String>());
        }
    }
    repo::persona_set(&s.db, &source, &source_id, &names).await.map_err(internal)?;
    Ok(Json(json!({ "personas": names })))
}

async fn versions(State(s): State<AppState>, _: Approved, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let row = repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    let extras = repo::exclusive_versions(&s.db, Some(&id)).await.map_err(internal)?;
    let list: Vec<Value> = versions_of(&row, extras.get(&id).map_or(&[][..], Vec::as_slice))
        .iter()
        .map(|v| json!({ "id": v.id, "label": v.label(), "lossless": v.lossless, "size": v.size, "main": v.id == MAIN }))
        .collect();
    Ok(Json(json!({ "versions": list })))
}

// ── Discographie d'un artiste à identités ────────────────────────────────────

/// Minuscules, sans accents ni ponctuation (comparaison de noms).
fn fold(text: &str) -> String {
    text.to_lowercase().nfkd().filter(|c| c.is_alphanumeric() && !is_combining_mark(*c)).collect()
}

/// Les identités de la page : celles rangées par l'admin, puis celles que seuls des titres portent (dans l'ordre des
/// sorties). Sans ça, un artiste dont la liste est vide ou incomplète n'avait pas sa page, ou des titres y manquaient.
fn known_personas(mut listed: Vec<String>, rows: &[Exclusive]) -> Vec<String> {
    let mut seen: HashSet<String> = listed.iter().map(|n| fold(n)).collect();
    let mut extra: Vec<(i64, &String)> = rows.iter().filter_map(|r| Some((r.release_order.unwrap_or(0), r.persona.as_ref().filter(|p| !p.trim().is_empty())?))).collect();
    extra.sort();
    for (_, name) in extra {
        if seen.insert(fold(name)) {
            listed.push(name.clone());
        }
    }
    listed
}

/// Range les titres par identité et par sortie. Un titre sans identité va à celle qui porte le nom de son artiste, à
/// défaut à la première ; un titre sans album est un single à son nom, après les autres sorties.
fn build_releases(personas: &[String], tracks: Vec<ExclusiveTrack>, rows: &[Exclusive]) -> Vec<Value> {
    let order: HashMap<String, usize> = personas.iter().enumerate().map(|(i, n)| (fold(n), i)).collect();
    let by_id: HashMap<&str, &Exclusive> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut groups: HashMap<(String, String), Vec<ExclusiveTrack>> = HashMap::new();
    for t in tracks {
        let Some(row) = by_id.get(t.source_id.as_str()) else { continue };
        let named = |name: &str| order.get(&fold(name)).map(|i| personas[*i].clone());
        let persona = match row.persona.as_deref().filter(|p| !p.is_empty()) {
            // Le nom tel qu'il est dans la liste : « Femtogo » et « FEMTOGO » sont la même identité.
            Some(p) => named(p).unwrap_or_else(|| p.to_owned()),
            None => match named(&row.artist).or_else(|| personas.first().cloned()) {
                Some(p) => p,
                None => continue,
            },
        };
        let key = (persona, row.album.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| row.title.clone()));
        if !groups.contains_key(&key) {
            keys.push(key.clone());
        }
        groups.entry(key).or_default().push(t);
    }
    let mut releases: Vec<(usize, i64, String, Value)> = Vec::new();
    for key in keys {
        let mut items = groups.remove(&key).unwrap_or_default();
        items.sort_by_key(|t| (t.track_number.filter(|n| *n != 0).unwrap_or(10_000), fold(&t.title)));
        let mut seen = HashSet::new();
        let unique: Vec<ExclusiveTrack> = items.into_iter().filter(|t| seen.insert(fold(&t.title))).collect();
        let first = by_id[unique[0].source_id.as_str()];
        let cover = unique.iter().find(|t| by_id.get(t.source_id.as_str()).is_some_and(|r| r.cover_chunks.as_deref().is_some_and(|c| !c.is_empty()))).unwrap_or(&unique[0]).cover_url.clone();
        let kind = first.album_kind.clone().filter(|k| !k.is_empty()).unwrap_or_else(|| if unique.len() == 1 { "single" } else { "album" }.into());
        let release_order = first.release_order.unwrap_or(0);
        let last = if first.album.as_deref().unwrap_or_default().is_empty() { i64::MAX } else { release_order };
        let year = unique.iter().find_map(|t| t.year.clone().filter(|y| !y.is_empty()));
        let duration: i64 = unique.iter().map(|t| t.duration_seconds.unwrap_or(0)).sum();
        let count = unique.len();
        let (persona, album) = key;
        let rank = order.get(&fold(&persona)).copied().unwrap_or(999);
        let folded_album = fold(&album);
        releases.push((rank, last, folded_album, json!({
            "persona": persona, "album": album, "kind": kind, "order": release_order, "year": year,
            "track_count": count, "duration_seconds": duration, "cover_url": cover, "tracks": unique,
        })));
    }
    releases.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    releases.into_iter().map(|r| r.3).collect()
}

async fn discography(State(s): State<AppState>, _: Approved, headers: HeaderMap, Path((source, source_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let listed = repo::persona_list(&s.db, &source, &source_id).await.map_err(internal)?;
    let rows = repo::exclusive_list(&s.db, Some((&source, &source_id, ""))).await.map_err(internal)?;
    let personas = known_personas(listed, &rows);
    let tracks = tracks(&s, &request_base(&headers), &rows).await?;
    Ok(Json(json!({ "personas": personas, "releases": build_releases(&personas, tracks, &rows) })))
}

// ── Pochette ─────────────────────────────────────────────────────────────────

/// Sans jeton (une balise <img> n'en envoie pas) ; l'identifiant est aléatoire. Sans pochette, une vignette neutre.
async fn cover(State(s): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let row = repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    let store = storage(&s);
    if store.enabled() {
        if let Some(raw) = row.cover_chunks.as_deref().filter(|c| !c.is_empty()) {
            if let Some(data) = read_all(&store, raw).await {
                let mime = row.cover_mime.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| "image/jpeg".into());
                return Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "public, max-age=86400".into())], data).into_response());
            }
        }
    }
    let initial = row.title.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_else(|| "?".into()).replace(['&', '<'], "");
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 300 300\"><rect width=\"300\" height=\"300\" fill=\"#16141c\"/>\
         <text x=\"150\" y=\"190\" font-family=\"sans-serif\" font-size=\"140\" font-weight=\"700\" text-anchor=\"middle\" fill=\"#7c6cf0\">{initial}</text></svg>"
    );
    Ok(([(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "public, max-age=3600")], svg).into_response())
}

async fn read_all(store: &DiscordStorage, raw: &str) -> Option<Vec<u8>> {
    let mut chunks: Vec<Chunk> = serde_json::from_str(raw).ok()?;
    let mut out = Vec::new();
    for c in &mut chunks {
        out.extend(store.read(c).await.ok()?);
    }
    Some(out)
}

// ── Modification des métadonnées ─────────────────────────────────────────────

#[derive(Deserialize)]
struct Patch {
    #[serde(default, deserialize_with = "present")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    artist: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    artist_source: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    artist_source_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    year: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    kind: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    persona: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    album: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    album_kind: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    track_number: Option<Option<i64>>,
    #[serde(default, deserialize_with = "present")]
    release_order: Option<Option<i64>>,
}

async fn edit(State(s): State<AppState>, _: Admin, headers: HeaderMap, Path(id): Path<String>, ApiJson(body): ApiJson<Patch>) -> Result<Json<ExclusiveTrack>, ApiError> {
    repo::exclusive_get(&s.db, &id).await.map_err(internal)?.ok_or_else(not_found)?;
    if let Some(Some(k)) = &body.kind {
        if !KINDS.iter().any(|(known, _)| known == k) {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Type inconnu (exclu, inedit ou titre)."));
        }
    }
    for v in [&body.title, &body.artist].into_iter().flatten() {
        if v.as_deref().unwrap_or("").trim().is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Titre et artiste ne peuvent pas être vides."));
        }
    }
    // Titre, artiste et type ne s'effacent pas ; la fiche artiste, l'année, l'identité, l'album et le rang, si.
    let mut fields: Vec<(&'static str, Val)> = Vec::new();
    for (name, v) in [("title", body.title), ("artist", body.artist), ("kind", body.kind)] {
        if let Some(Some(v)) = v {
            fields.push((name, Val::Text(Some(v))));
        }
    }
    for (name, v) in [("artist_source", body.artist_source), ("artist_source_id", body.artist_source_id), ("persona", body.persona), ("album", body.album), ("album_kind", body.album_kind)] {
        if let Some(v) = v {
            fields.push((name, Val::Text(v)));
        }
    }
    if let Some(y) = body.year {
        fields.push(("year", Val::Text(y.map(|y| y.trim().to_owned()).filter(|y| y.chars().count() == 4 && y.chars().all(|c| c.is_ascii_digit())))));
    }
    for (name, v) in [("track_number", body.track_number), ("release_order", body.release_order)] {
        if let Some(v) = v {
            fields.push((name, Val::Int(v)));
        }
    }
    repo::exclusive_update(&s.db, &id, fields).await.map_err(|e| {
        if e.as_database_error().is_some_and(|d| d.is_unique_violation()) {
            ApiError::new(StatusCode::CONFLICT, "Ce titre existe déjà dans cette sortie.")
        } else {
            internal(e)
        }
    })?;
    Ok(Json(one_track(&s, &request_base(&headers), &id).await?))
}
