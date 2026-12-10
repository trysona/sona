//! Routes des stations publiques, chargement de leur répertoire, et sauvegarde des sessions et stations dans la base.

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiJson, check_len, path_id, share::request_base};
use crate::{
    app::AppState,
    auth::{Admin, ApiError, Approved, Caller},
    device_login::now,
    models::Track,
    party::{MAX_MESSAGE_LENGTH, Member, PartyError},
    station::{STATIONS, Soiree, key, rehearsal},
};

/// PNL chez Deezer, et les noms sous lesquels les exclus les créditent.
const PNL_DEEZER: &str = "1519461";
const PNL_CREDITS: [&str; 3] = ["pnl", "ademo", "nos"];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/stations", get(list))
        // Liste à part : les applis pas encore à jour ne montrent pas une soirée comme une station.
        .route("/soirees", get(events).post(create))
        .route("/soirees/{code}", axum::routing::patch(edit).delete(remove))
        .route("/stations/{code}/rate", post(rate))
        .route("/stations/{code}", get(state))
        .route("/stations/{code}/catalog", get(catalog))
        .route("/stations/{code}/leave", post(leave))
        .route("/stations/{code}/vote", post(vote))
        .route("/stations/{code}/skip", post(skip))
        .route("/stations/{code}/react", post(react))
        .route("/stations/{code}/chat", post(chat))
        .route("/stations/{code}/chat/{message_id}", delete(delete_message))
        .route("/stations/{code}/mute", post(mute))
}

#[derive(Deserialize)]
struct VoteIn {
    key: String,
}

#[derive(Deserialize)]
struct RateIn {
    key: String,
    score: u8,
}

#[derive(Deserialize)]
struct ReactIn {
    emoji: String,
}

#[derive(Deserialize)]
struct ChatIn {
    text: String,
}

#[derive(Deserialize)]
struct MuteIn {
    member_id: i64,
    muted: bool,
}

fn listener(c: &Caller) -> Member {
    let (name, avatar_url) = super::party::identity(c);
    Member { user_id: c.user_id, name, avatar_url, last_seen: now(), uid: super::party::uid(c) }
}

/// Les invités sans compte écoutent, mais ne votent pas et n'écrivent pas (sinon une voix coûte un clic).
fn account_only(c: &Caller) -> Result<(), ApiError> {
    if c.is_guest { Err(ApiError::new(StatusCode::FORBIDDEN, "Crée un compte pour voter et discuter.")) } else { Ok(()) }
}

/// Les pochettes des exclus sont gardées sans adresse : elle dépend de celle par laquelle on appelle le serveur.
fn absolute_covers(value: &mut Value, base: &str) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(url)) = map.get_mut("cover_url") {
                if url.starts_with('/') {
                    *url = format!("{base}{url}");
                }
            }
            map.values_mut().for_each(|v| absolute_covers(v, base));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| absolute_covers(v, base)),
        _ => {}
    }
}

/// L'état de la station vu par l'appelant, après `f` (qui compte aussi comme présence).
fn act(s: &AppState, c: &Caller, headers: &HeaderMap, code: &str, f: impl FnOnce(&mut crate::station::Station, f64) -> Result<(), crate::party::PartyError>) -> Result<Json<Value>, ApiError> {
    let me = listener(c);
    let mut view = s.parties.stations.with(code, |st, t| {
        st.listen(me);
        f(st, t)?;
        Ok(st.view(c.user_id, t))
    })?;
    view["can_participate"] = json!(!c.is_guest);
    view["is_staff"] = json!(c.is_admin);
    absolute_covers(&mut view, &request_base(headers));
    Ok(Json(view))
}

async fn list(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let mut out = Vec::new();
    for (id, name) in STATIONS {
        // Sans compter comme auditeur.
        let view = s.parties.stations.with(id, |st, t| Ok(st.view(c.user_id, t)))?;
        out.push(json!({"code": id, "name": name, "listeners": view["listeners"], "track": view["track"], "catalog_size": view["catalog_size"]}));
    }
    let mut out = Value::Array(out);
    absolute_covers(&mut out, &request_base(&headers));
    Ok(Json(out))
}

fn soirees(s: &AppState, user_id: i64) -> Result<Json<Value>, ApiError> {
    let mut out = Vec::new();
    for (code, _, _) in s.parties.stations.events() {
        let view = s.parties.stations.with(&code, |st, t| Ok(st.view(user_id, t)))?;
        let mut item = view["soiree"].clone();
        item["code"] = json!(code);
        item["listeners"] = view["listeners"].clone();
        out.push(item);
    }
    Ok(Json(Value::Array(out)))
}

async fn events(State(s): State<AppState>, Approved(c): Approved) -> Result<Json<Value>, ApiError> {
    soirees(&s, c.user_id)
}

// ── Programmer (administration) ──

#[derive(Deserialize)]
struct NewEvent {
    artist: String,
    title: String,
    opens: f64,
}

#[derive(Deserialize)]
struct EditEvent {
    /// Nouvel horaire (passé = tout de suite) : la soirée repart de zéro.
    opens: Option<f64>,
    #[serde(default)]
    stop: bool,
}

fn check_opens(opens: f64) -> Result<(), ApiError> {
    if opens > 0.0 && opens < now() + 2.0 * 366.0 * 86400.0 { Ok(()) } else { Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "Date impossible.")) }
}

/// Pochette et titres d'un album déjà paru, pour l'affiche.
async fn announce(s: &AppState, event: &mut Soiree, album_id: &str) -> Option<Vec<Value>> {
    let album = s.deezer.album(album_id).await.ok()?;
    event.title = album.title.clone();
    event.cover = album.cover_url.clone().unwrap_or_else(|| event.cover.clone());
    event.tracks = album.tracks.iter().map(|t| (t.title.clone(), t.duration_seconds.unwrap_or(0).try_into().unwrap_or(0))).collect();
    Some(album.tracks.into_iter().filter_map(|t| serde_json::to_value(Track::from(t)).ok()).collect())
}

async fn create(State(s): State<AppState>, Admin(c): Admin, ApiJson(b): ApiJson<NewEvent>) -> Result<Json<Value>, ApiError> {
    check_len("artist", &b.artist, 1, 100)?;
    check_len("title", &b.title, 1, 150)?;
    check_opens(b.opens)?;
    let found = s.deezer.search_artists(b.artist.trim(), 5).await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, &e.to_string()))?;
    let wanted = b.artist.trim().to_lowercase();
    let Some(artist) = found.into_iter().find(|a| a.name.to_lowercase() == wanted) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Artiste introuvable : écris son nom exactement."));
    };
    let mut event = Soiree { title: b.title.trim().to_owned(), artist: artist.name.clone(), deezer_artist: artist.source_id.clone(), opens: b.opens, cover: artist.picture_url.clone().unwrap_or_default(), ..Default::default() };
    // Album déjà sorti : l'affiche est complète tout de suite. Sinon il sera guetté à l'heure dite.
    if let Ok(Some(id)) = s.deezer.find_release(&event.deezer_artist, &event.title, 1).await {
        announce(&s, &mut event, &id).await;
    }
    s.parties.stations.add_event(event);
    soirees(&s, c.user_id)
}

async fn edit(State(s): State<AppState>, Admin(c): Admin, Path(code): Path<String>, ApiJson(b): ApiJson<EditEvent>) -> Result<Json<Value>, ApiError> {
    if let Some(opens) = b.opens {
        check_opens(opens)?;
    }
    s.parties.stations.with(&code, |st, _| {
        if !st.is_soiree() {
            return Err(PartyError(404, "Soirée introuvable.".into()));
        }
        if let Some(opens) = b.opens {
            st.reschedule(opens);
        }
        if b.stop {
            st.stop();
        }
        Ok(())
    })?;
    soirees(&s, c.user_id)
}

async fn remove(State(s): State<AppState>, Admin(c): Admin, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    s.parties.stations.with(&code, |st, _| if st.hide() { Ok(()) } else { Err(PartyError(404, "Soirée introuvable.".into())) })?;
    soirees(&s, c.user_id)
}

async fn rate(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Path(code): Path<String>, ApiJson(b): ApiJson<RateIn>) -> Result<Json<Value>, ApiError> {
    account_only(&c)?;
    check_len("key", &b.key, 1, 200)?;
    act(&s, &c, &headers, &code, |st, t| st.rate(c.user_id, &b.key, b.score, t))
}

async fn state(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Path(code): Path<String>, RawQuery(q): RawQuery) -> Result<Json<Value>, ApiError> {
    let value = |name: &str| q.as_deref().unwrap_or("").split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=')?.parse::<f64>().ok());
    if let (Some(since), Some(wait)) = (value("since"), value("wait")) {
        let me = listener(&c);
        s.parties.stations.with(&code, |st, _| {
            st.listen(me);
            Ok(())
        })?;
        s.parties.stations.wait_change(&code, since as i64, wait).await;
    }
    act(&s, &c, &headers, &code, |_, _| Ok(()))
}

async fn catalog(State(s): State<AppState>, _: Approved, headers: HeaderMap, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    let mut out = s.parties.stations.with(&code, |st, _| Ok(Value::Array(st.catalog.iter().map(|t| json!({"key": key(t), "track": t})).collect())))?;
    absolute_covers(&mut out, &request_base(&headers));
    Ok(Json(out))
}

async fn leave(State(s): State<AppState>, Approved(c): Approved, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    s.parties.stations.with(&code, |st, _| {
        st.leave(c.user_id);
        Ok(())
    })?;
    Ok(Json(json!({"left": true})))
}

async fn vote(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Path(code): Path<String>, ApiJson(b): ApiJson<VoteIn>) -> Result<Json<Value>, ApiError> {
    account_only(&c)?;
    check_len("key", &b.key, 1, 200)?;
    act(&s, &c, &headers, &code, |st, t| st.vote(c.user_id, &b.key, t))
}

async fn skip(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Path(code): Path<String>) -> Result<Json<Value>, ApiError> {
    account_only(&c)?;
    act(&s, &c, &headers, &code, |st, t| st.vote_skip(c.user_id, t))
}

async fn react(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Path(code): Path<String>, ApiJson(b): ApiJson<ReactIn>) -> Result<Json<Value>, ApiError> {
    check_len("emoji", &b.emoji, 1, 8)?;
    let (name, _) = super::party::identity(&c);
    act(&s, &c, &headers, &code, |st, t| st.react(c.user_id, &name, &b.emoji, t))
}

async fn chat(State(s): State<AppState>, Approved(c): Approved, headers: HeaderMap, Path(code): Path<String>, ApiJson(b): ApiJson<ChatIn>) -> Result<Json<Value>, ApiError> {
    account_only(&c)?;
    check_len("text", &b.text, 1, MAX_MESSAGE_LENGTH)?;
    if let Some(accounts) = &s.accounts {
        if accounts.text_offensive(&b.text).await {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Message refusé : il contient un terme interdit."));
        }
    }
    act(&s, &c, &headers, &code, |st, t| st.say(c.user_id, &b.text, t))
}

async fn delete_message(State(s): State<AppState>, admin: Admin, headers: HeaderMap, Path((code, message_id)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let id = path_id(&message_id, "message_id")?;
    act(&s, &admin.0, &headers, &code, |st, _| st.delete_message(id))
}

async fn mute(State(s): State<AppState>, admin: Admin, headers: HeaderMap, Path(code): Path<String>, ApiJson(b): ApiJson<MuteIn>) -> Result<Json<Value>, ApiError> {
    act(&s, &admin.0, &headers, &code, |st, _| {
        st.mute(b.member_id, b.muted);
        Ok(())
    })
}

// ── Répertoire ───────────────────────────────────────────────────────────

fn folded(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn credits_pnl(artist: &str) -> bool {
    let lower = artist.to_lowercase().replace(" feat", ",").replace(" ft.", ",").replace(['&', '/'], ",");
    lower.split(',').any(|name| PNL_CREDITS.contains(&folded(name).as_str()))
}

/// Ajoute `track` sauf si le même titre (nom et durée à 6 s près) y est déjà.
fn add(catalog: &mut Vec<Value>, track: Value) {
    let same = |a: &Value| folded(a["title"].as_str().unwrap_or("")) == folded(track["title"].as_str().unwrap_or("")) && (a["duration_seconds"].as_i64().unwrap_or(0) - track["duration_seconds"].as_i64().unwrap_or(0)).abs() <= 6;
    if !catalog.iter().any(same) {
        catalog.push(track);
    }
}

/// Tout PNL chez Deezer. `None` au moindre échec : mieux vaut garder le répertoire d'hier que d'en jouer la moitié.
async fn deezer_catalog(s: &AppState) -> Option<Vec<Value>> {
    let (albums, singles) = s.deezer.artist_albums(PNL_DEEZER, Some("PNL")).await.ok()?;
    let mut out = Vec::new();
    // Les albums d'abord : un single repris sur un album garde la version de l'album.
    for release in albums.iter().chain(&singles) {
        for track in s.deezer.album(&release.source_id).await.ok()?.tracks {
            add(&mut out, serde_json::to_value(Track::from(track)).ok()?);
        }
    }
    Some(out)
}

/// Les exclus de PNL, d'Ademo et de N.O.S, relus dans la base.
async fn exclusive_catalog(s: &AppState) -> Option<Vec<Value>> {
    let rows = crate::repo::exclusive_list(&s.db, None).await.ok()?;
    let mut out = Vec::new();
    for row in rows.iter().filter(|r| credits_pnl(&r.artist)) {
        let mut track = serde_json::to_value(super::exclusives::api_track(s, &HeaderMap::new(), &row.id).await.ok()?).ok()?;
        if let Some(at) = track["cover_url"].as_str().and_then(|u| u.find("/exclusives/cover/").map(|i| u[i..].to_owned())) {
            track["cover_url"] = json!(at);
        }
        out.push(track);
    }
    Some(out)
}

/// Faux : Deezer n'a pas répondu (le répertoire précédent est gardé, exclus remis à jour).
pub async fn refresh_catalog(s: &AppState) -> bool {
    let Some(exclusives) = exclusive_catalog(s).await else { return false };
    let deezer = deezer_catalog(s).await;
    let ok = deezer.is_some();
    let mut catalog = match deezer {
        Some(found) => found,
        None => s.parties.stations.with("PNL", |st, _| Ok(st.catalog.iter().filter(|t| t["source"] != "exclusive").cloned().collect())).unwrap_or_default(),
    };
    exclusives.into_iter().for_each(|t| add(&mut catalog, t));
    if !catalog.is_empty() {
        tracing::debug!("Station PNL : {} titres au répertoire.", catalog.len());
        let _ = s.parties.stations.with("PNL", |st, _| {
            st.catalog = catalog;
            Ok(())
        });
    }
    ok
}

/// Charge l'album d'une soirée à partir de dix minutes avant son ouverture, dès qu'il paraît chez Deezer.
async fn watch_releases(s: AppState) {
    loop {
        for (code, mut event, empty) in s.parties.stations.events() {
            let late = now() - event.opens;
            if !empty || late < -600.0 {
                continue;
            }
            let found = match rehearsal() {
                Some((_, album)) => Some(album),
                None => {
                    // Une demi-heure après l'ouverture, une liste plus courte que l'annonce est acceptée.
                    let announced = event.tracks.len().max(1);
                    let min = if late < 1800.0 { announced } else { announced.min(8) };
                    s.deezer.find_release(&event.deezer_artist, &event.title, min).await.ok().flatten()
                }
            };
            let Some(id) = found else { continue };
            let Some(tracks) = announce(&s, &mut event, &id).await else { continue };
            tracing::info!("Soirée « {} » : {} titres prêts.", event.title, tracks.len());
            let _ = s.parties.stations.with(&code, |st, _| {
                st.load(tracks, event);
                Ok(())
            });
        }
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
}

// ── Sauvegarde ───────────────────────────────────────────────────────────

async fn load(s: &AppState, name: &str) -> Option<String> {
    sqlx::query_scalar("SELECT value FROM live_state WHERE key = ?").bind(name).fetch_optional(&s.db).await.ok().flatten()
}

async fn save(s: &AppState, name: &str, value: &str) -> sqlx::Result<()> {
    let mut tx = crate::db::write(&s.db).await?;
    sqlx::query("INSERT INTO live_state (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value").bind(name).bind(value).execute(&mut *tx).await?;
    tx.commit().await
}

/// Reprise des sessions et stations, AVANT d'ouvrir le port : sinon un client revenu trop tôt croirait sa session finie.
pub async fn restore(s: &AppState) {
    // La table est créée par l'API Python, qui peut démarrer en même temps.
    let table = "CREATE TABLE IF NOT EXISTS live_state (key TEXT PRIMARY KEY, value TEXT NOT NULL)";
    if let Err(e) = sqlx::query(table).execute(&s.db).await {
        tracing::warn!("Sessions non sauvegardées : {e}");
    }
    if let Some(raw) = load(s, "parties").await {
        s.parties.restore(&raw);
    }
    if let Some(raw) = load(s, "stations").await {
        s.parties.stations.restore(&raw);
    }
}

/// Copie dans la base quand quelque chose a changé, et mise à jour du répertoire toutes les heures.
pub async fn run(s: AppState) {
    let refresher = s.clone();
    tokio::spawn(async move {
        loop {
            let ok = refresh_catalog(&refresher).await;
            tokio::time::sleep(Duration::from_secs(if ok { 3600 } else { 60 })).await;
        }
    });
    tokio::spawn(watch_releases(s.clone()));
    let (mut parties, mut stations) = (String::new(), String::new());
    loop {
        tokio::time::sleep(Duration::from_secs(3)).await;
        for (name, now_value, last) in [("parties", s.parties.dump(), &mut parties), ("stations", s.parties.stations.dump(), &mut stations)] {
            // La présence bouge à chaque requête : seule une vraie différence est écrite.
            if now_value != *last {
                match save(&s, name, &now_value).await {
                    Ok(()) => *last = now_value,
                    Err(e) => tracing::warn!("Sauvegarde « {name} » : {e}"),
                }
            }
        }
    }
}
