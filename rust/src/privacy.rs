//! Artistes privés : un seul passage obligé, devant toutes les routes natives (`app/api/privacy.py`, même règle et même format ;
//! changer l'un, c'est changer l'autre). Les réponses relayées ont déjà été filtrées par Python.
//!
//! * toute adresse ou corps JSON qui désigne un titre privé ou son artiste répond 404 ;
//! * ses titres sont retirés de toutes les réponses JSON (une file à plusieurs garde un « Titre privé » vide) ;
//! * ses pochettes ne sont servies qu'avec la signature donnée aux comptes autorisés.
//!
//! Le propriétaire règle qui a le droit par `PUT /exclusives/privacy/{source}/{source_id}`, servi par Python.

use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{FromRequestParts, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::{
    app::AppState,
    auth::{ApiError, Caller},
};

const SOURCE: &str = "exclusive";
const COVER: &str = "/exclusives/cover/";
/// Réponses où l'on suit une file à plusieurs : un titre retiré décalerait tout, il est remplacé.
const LIVE: [&str; 5] = ["/party", "/stations", "/soirees", "/connect", "/tv"];
const PERSON: [&str; 7] = ["user_id", "account_id", "username", "display_name", "friend", "is_me", "avatar_url"];
const KEEP: [&str; 8] = ["entry_id", "item_id", "duration_seconds", "position", "position_seconds", "votes", "voted", "exclusive"];
const MAX_BODY: usize = 4 * 1024 * 1024;

type Artist = (String, String);

#[derive(sqlx::FromRow, Clone)]
struct Track {
    id: String,
    artist: String,
    chunks: String,
    source: String,
    source_id: String,
    rev: i64,
}

impl Track {
    fn of(&self) -> Artist {
        (self.source.clone(), self.source_id.clone())
    }

    /// `chunks` (où est rangé le fichier) ne sort jamais du serveur : c'est le secret de la signature.
    fn cover_key(&self) -> String {
        hex::encode(Sha256::digest(format!("cover:{}:{}:{}", self.id, self.rev, self.chunks)))[..20].to_owned()
    }
}

/// Ce qui est privé, ou la part qu'un appelant ne doit pas voir.
#[derive(Default, Clone)]
pub struct Hidden {
    artists: HashSet<Artist>,
    tracks: HashMap<String, Track>,
    /// Noms à taire : seulement ceux d'artistes qui n'existent que dans les exclus.
    names: HashSet<String>,
}

impl Hidden {
    fn new(artists: HashSet<Artist>, tracks: HashMap<String, Track>) -> Self {
        let names = artists.iter().filter(|a| a.0 == SOURCE).map(|a| a.1.to_lowercase()).chain(tracks.values().filter(|t| t.source == SOURCE).map(|t| t.artist.to_lowercase())).collect();
        Hidden { artists, tracks, names }
    }

    pub async fn load(db: &SqlitePool) -> sqlx::Result<Self> {
        let artists: Vec<Artist> = sqlx::query_as("SELECT source, source_id FROM artist_privacy WHERE private=1").fetch_all(db).await?;
        if artists.is_empty() {
            return Ok(Self::default());
        }
        let tracks: Vec<Track> = sqlx::query_as(
            "SELECT e.id, e.artist, e.chunks, p.source, p.source_id, p.rev FROM exclusives e JOIN artist_privacy p ON p.private=1 AND (
               (e.artist_source=p.source AND e.artist_source_id=p.source_id)
               OR (e.artist_source_id IS NULL AND (e.artist=p.source_id COLLATE NOCASE OR EXISTS (
                   SELECT 1 FROM exclusives x WHERE x.artist_source=p.source AND x.artist_source_id=p.source_id AND x.artist=e.artist COLLATE NOCASE))))",
        )
        .fetch_all(db)
        .await?;
        Ok(Self::new(artists.into_iter().collect(), tracks.into_iter().map(|t| (t.id.clone(), t)).collect()))
    }

    fn only(&self, keep: impl Fn(&Artist) -> bool) -> Self {
        Self::new(self.artists.iter().filter(|a| keep(a)).cloned().collect(), self.tracks.iter().filter(|(_, t)| keep(&t.of())).map(|(k, t)| (k.clone(), t.clone())).collect())
    }

    pub fn mentions(&self, text: &str) -> bool {
        self.tracks.keys().any(|i| text.contains(i.as_str()))
    }

    /// Un titre à ne montrer sur aucune page publique, ni envoyer ailleurs (Last.fm est public).
    pub fn has(&self, source: Option<&str>, source_id: Option<&str>, artist: &str) -> bool {
        let source = source.unwrap_or("");
        (source == SOURCE && source_id.is_some_and(|i| self.tracks.contains_key(i))) || (matches!(source, "" | SOURCE) && self.names.contains(&artist.trim().to_lowercase()))
    }

    /// Les artistes privés que cette adresse désigne.
    fn targets(&self, path: &str, query: &str) -> HashSet<Artist> {
        let parts: Vec<String> = path.split('/').map(decoded).collect();
        let params: Vec<(String, String)> = query.split('&').map(|p| p.split_once('=').unwrap_or((p, ""))).map(|(k, v)| (decoded(k), decoded(&v.replace('+', " ")))).collect();
        let mut found = HashSet::new();
        for text in parts.iter().chain(params.iter().map(|(_, v)| v)) {
            found.extend(self.tracks.iter().filter(|(i, _)| text.contains(i.as_str())).map(|(_, t)| t.of()));
        }
        found.extend(parts.windows(2).map(|w| (w[0].clone(), w[1].clone())).filter(|a| self.artists.contains(a)));
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map_or("", |(_, v)| v.as_str());
        for name in [get("artist"), get("artist_name")].map(|n| n.trim().to_lowercase()) {
            if !name.is_empty() && matches!(get("source"), "" | SOURCE) && self.names.contains(&name) {
                found.extend(self.artists.iter().filter(|a| self.only(|x| x == *a).names.contains(&name)).cloned());
            }
        }
        found
    }

    fn private(&self, o: &Map<String, Value>) -> bool {
        let s = |k: &str| o.get(k).and_then(Value::as_str);
        let source = s("source").unwrap_or("");
        let artist = |id: Option<&str>| id.is_some_and(|i| self.artists.contains(&(SOURCE.to_owned(), i.to_owned())));
        if source == SOURCE && ([s("source_id"), s("id")].into_iter().flatten().any(|i| self.tracks.contains_key(i)) || artist(s("source_id"))) {
            return true;
        }
        if s("artist_source").unwrap_or(source) == SOURCE && artist(s("artist_source_id")) {
            return true;
        }
        if o.get("title").is_some_and(|t| !t.is_null()) && o.values().any(|v| v.as_str().is_some_and(|t| self.mentions(t))) {
            return true;
        }
        if !matches!(source, "" | SOURCE) {
            return false;
        }
        let said = |k: &str| s(k).is_some_and(|n| self.names.contains(&n.trim().to_lowercase()));
        said("artist")
            || said("artist_name")
            || s("subtitle").is_some_and(|t| self.names.contains(t.split(" • ").next().unwrap_or("").split(" · ").next().unwrap_or("").trim().to_lowercase().as_str()))
            || (said("name") && !PERSON.iter().any(|k| o.contains_key(*k)))
    }

    fn is_private(&self, v: &Value) -> bool {
        v.as_object().is_some_and(|o| self.private(o))
    }

    /// Une enveloppe autour d'un titre privé (entrée de playlist, « en train d'écouter »), jamais la personne qui l'écoute.
    fn carries(&self, v: &Value) -> bool {
        v.as_object().is_some_and(|o| o.get("track").is_some_and(|t| self.is_private(t)) && !PERSON.iter().any(|k| o.contains_key(*k)))
    }

    fn scrub(&self, value: &mut Value, live: bool) {
        match value {
            Value::Object(o) => {
                for v in o.values_mut() {
                    if self.is_private(v) {
                        *v = if live { placeholder(v) } else { Value::Null };
                    } else if (!live && self.carries(v)) || v.as_str().is_some_and(|t| self.mentions(t)) {
                        *v = Value::Null;
                    } else {
                        self.scrub(v, live);
                    }
                }
            }
            Value::Array(list) => {
                list.retain(|v| {
                    let named = |t: &str| self.mentions(t) || self.names.iter().any(|n| t.to_lowercase().contains(n));
                    !(!live && (self.is_private(v) || self.carries(v)) || v.as_str().is_some_and(named))
                });
                for v in list {
                    if self.is_private(v) { *v = placeholder(v) } else { self.scrub(v, live) }
                }
            }
            _ => {}
        }
    }

    /// Ajoute la signature aux pochettes privées d'une réponse destinée à un compte autorisé.
    fn sign_covers(&self, value: &mut Value) {
        match value {
            Value::Object(o) => o.values_mut().for_each(|v| self.sign_covers(v)),
            Value::Array(l) => l.iter_mut().for_each(|v| self.sign_covers(v)),
            Value::String(s) => {
                let Some((_, rest)) = s.split_once(COVER) else { return };
                let (id, query) = rest.split_once('?').unwrap_or((rest, ""));
                if let Some(t) = self.tracks.get(id) {
                    let mut kept: Vec<String> = query.split('&').filter(|p| !p.is_empty() && !p.starts_with("k=")).map(str::to_owned).collect();
                    kept.push(format!("k={}", t.cover_key()));
                    *s = format!("{}?{}", s.split('?').next().unwrap_or(""), kept.join("&"));
                }
            }
            _ => {}
        }
    }
}

/// `%65xclusive` désigne la même adresse que `exclusive`.
fn decoded(text: &str) -> String {
    let (raw, mut out, mut i) = (text.as_bytes(), Vec::with_capacity(text.len()), 0);
    while i < raw.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (raw[i], raw.get(i + 1).copied().and_then(hex), raw.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Même forme, plus rien dedans : la file garde ses places.
fn placeholder(v: &Value) -> Value {
    let mut out = v.as_object().cloned().unwrap_or_default();
    for (k, v) in out.iter_mut() {
        if !KEEP.contains(&k.as_str()) {
            *v = if v.is_array() { json!([]) } else { Value::Null };
        }
    }
    for (k, v) in [("source", SOURCE), ("source_id", "prive"), ("title", "Titre privé"), ("artist", "Sona")] {
        out.insert(k.into(), v.into());
    }
    Value::Object(out)
}

fn refuse(status: StatusCode) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "detail": "Introuvable." }))).into_response()
}

/// Ce que cet appelant ne doit pas voir.
async fn hidden_from(s: &AppState, every: &Hidden, parts: &mut axum::http::request::Parts) -> Result<Hidden, ApiError> {
    let me = Caller::from_request_parts(parts, s).await?;
    if me.is_owner(&s.settings) {
        return Ok(Hidden::default());
    }
    let allowed: HashSet<Artist> = match me.account.as_ref().and_then(|a| a.supabase_uid.as_deref()) {
        Some(uid) => sqlx::query_as("SELECT source, source_id FROM artist_access WHERE uid=?").bind(uid.to_lowercase()).fetch_all(&s.db).await.map_err(ApiError::internal)?.into_iter().collect(),
        None => HashSet::new(),
    };
    Ok(every.only(|a| !allowed.contains(a)))
}

pub async fn guard(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    // `/internal/` : serveur à serveur, protégé par un secret.
    if path.starts_with("/internal/") || path == "/health" {
        return next.run(req).await;
    }
    let every = match Hidden::load(&s.db).await {
        Ok(h) if h.artists.is_empty() => return next.run(req).await,
        Ok(h) => h,
        Err(e) => return ApiError::internal(e).into_response(),
    };
    let query = req.uri().query().unwrap_or("").to_owned();
    if let Some(track) = path.strip_prefix(COVER).and_then(|i| every.tracks.get(i)) {
        if !query.split('&').any(|p| p.strip_prefix("k=") == Some(track.cover_key().as_str())) {
            return refuse(StatusCode::NOT_FOUND);
        }
        let mut resp = next.run(req).await;
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
        return resp;
    }

    // Copie sans corps, pour identifier l'appelant seulement si la question se pose.
    let (parts, mut body) = req.into_parts();
    let mut who = parts.clone();
    let mut known: Option<Hidden> = None;
    let wanted = every.targets(&path, &query);
    if !wanted.is_empty() {
        match hidden_from(&s, &every, &mut who).await {
            Ok(h) if wanted.iter().any(|a| h.artists.contains(a)) => return refuse(StatusCode::NOT_FOUND),
            Ok(h) => known = Some(h),
            Err(e) => return e.into_response(),
        }
    }
    let is_json = |h: &axum::http::HeaderMap| h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("json"));
    let size = parts.headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    if matches!(parts.method, Method::POST | Method::PUT | Method::PATCH) && is_json(&parts.headers) && size <= MAX_BODY {
        let Ok(raw) = to_bytes(body, MAX_BODY).await else { return refuse(StatusCode::PAYLOAD_TOO_LARGE) };
        // Relu puis réécrit : un identifiant en « \u0061bc » reste le même identifiant.
        let text = serde_json::from_slice::<Value>(&raw).map_or_else(|_| String::from_utf8_lossy(&raw).into_owned(), |v| v.to_string());
        if every.mentions(&text) {
            let h = match known.take() {
                Some(h) => h,
                None => hidden_from(&s, &every, &mut who).await.unwrap_or_else(|_| every.clone()),
            };
            if h.mentions(&text) {
                return refuse(StatusCode::NOT_FOUND);
            }
            known = Some(h);
        }
        body = Body::from(raw);
    }

    let resp = next.run(Request::from_parts(parts, body)).await;
    // Relayée de Python et compressée : déjà filtrée là-bas.
    if !is_json(resp.headers()) || resp.headers().contains_key(header::CONTENT_ENCODING) {
        return resp;
    }
    let (mut head, body) = resp.into_parts();
    let raw = match to_bytes(body, usize::MAX).await {
        Ok(b) => b,
        Err(e) => return ApiError::internal(e).into_response(),
    };
    let text = String::from_utf8_lossy(&raw);
    if !every.mentions(&text) && !{ let low = text.to_lowercase(); every.names.iter().any(|n| low.contains(n)) } {
        return Response::from_parts(head, Body::from(raw));
    }
    let Ok(mut value) = serde_json::from_slice::<Value>(&raw) else { return refuse(StatusCode::NOT_FOUND) };
    let h = match known {
        Some(h) => h,
        // Personne d'identifié (page publique, jeton expiré) : rien de privé.
        None => hidden_from(&s, &every, &mut who).await.unwrap_or_else(|_| every.clone()),
    };
    if !h.artists.is_empty() {
        if h.is_private(&value) {
            return refuse(StatusCode::NOT_FOUND);
        }
        h.scrub(&mut value, LIVE.iter().any(|p| path.starts_with(p)));
    }
    every.only(|a| !h.artists.contains(a)).sign_covers(&mut value);
    head.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(head, Body::from(value.to_string()))
}
