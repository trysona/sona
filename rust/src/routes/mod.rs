//! Routes portées de `app/api/routers/`. Une route ajoutée ici sort du relais Python.

mod accounts;
mod admin_youtube;
mod browse;
mod catalog;
mod connect;
mod device_login;
mod djradio;
mod exclusives;
mod exclusives_write;
mod extras;
mod friends;
mod history;
mod home;
mod instrumental;
mod internal;
mod recognize;
mod karaoke;
mod lastfm_import;
mod library;
mod local;
mod moments;
mod lyrics;
mod plays;
mod party;
mod station;
pub use station::{restore as station_restore, run as station_task};
mod playlist_import;
mod playlists;
mod prefs;
mod public;
mod resolve;
mod search;
mod share;
mod share_assets;
mod share_page;
mod stream;
mod tv;
mod uploads;
mod settings;

pub(crate) use catalog::{src as catalog_src, track_info as catalog_track};
pub(crate) use friends::TasteCache;
pub(crate) use home::MixCache;
pub(crate) use lastfm_import::LastfmImports;
pub(crate) use plays::LastfmSync;

use axum::{
    Router,
    body::Bytes,
    extract::{FromRequest, Request},
    http::StatusCode,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{app::AppState, auth::ApiError};

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(accounts::routes())
        .merge(admin_youtube::routes())
        .merge(browse::routes())
        .merge(catalog::routes())
        .merge(exclusives::routes())
        .merge(connect::routes())
        .merge(device_login::routes())
        .merge(djradio::routes())
        .merge(extras::routes())
        .merge(friends::routes())
        .merge(history::routes())
        .merge(home::routes())
        .merge(instrumental::routes())
        .merge(internal::routes())
        .merge(recognize::routes())
        .merge(karaoke::routes())
        .merge(tv::routes())
        .merge(uploads::routes())
        .merge(lastfm_import::routes())
        .merge(library::routes())
        .merge(local::routes())
        .merge(lyrics::routes())
        .merge(moments::routes())
        .merge(party::routes())
        .merge(station::routes())
        .merge(playlist_import::routes())
        .merge(playlists::routes())
        .merge(prefs::routes())
        .merge(plays::routes())
        .merge(public::routes())
        .merge(resolve::routes())
        .merge(search::routes())
        .merge(share::routes())
        .merge(share_page::routes())
        .merge(stream::routes())
        .merge(settings::routes())
}

/// `{"total": n, "items": [...]}` (listes paginées).
#[derive(Serialize)]
struct Page<T> {
    total: i64,
    items: Vec<T>,
}

/// Une entrée de 422 au format FastAPI/pydantic.
fn invalid(loc: [&str; 2], kind: &str, msg: String, input: Value, ctx: Value) -> ApiError {
    let mut e = json!({ "type": kind, "loc": loc, "msg": msg, "input": input });
    if !ctx.is_null() {
        e["ctx"] = ctx;
    }
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, json!([e]))
}

const NOT_AN_INT: &str = "Input should be a valid integer, unable to parse string as an integer";

/// Entier de la requête, borné : mêmes 422 que FastAPI (`Query(default, ge=, le=)`).
fn int_param(query: Option<&str>, name: &str, default: i64, ge: i64, le: Option<i64>) -> Result<i64, ApiError> {
    let raw = query.unwrap_or("").split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='));
    let Some(raw) = raw else { return Ok(default) };
    let n: i64 = raw.parse().map_err(|_| invalid(["query", name], "int_parsing", NOT_AN_INT.into(), json!(raw), json!(null)))?;
    if n < ge {
        return Err(invalid(["query", name], "greater_than_equal", format!("Input should be greater than or equal to {ge}"), json!(raw), json!({ "ge": ge })));
    }
    if let Some(le) = le.filter(|le| n > *le) {
        return Err(invalid(["query", name], "less_than_equal", format!("Input should be less than or equal to {le}"), json!(raw), json!({ "le": le })));
    }
    Ok(n)
}

/// Segment d'adresse entier (`playlist_id: int` côté FastAPI).
fn path_id(raw: &str, name: &str) -> Result<i64, ApiError> {
    raw.parse().map_err(|_| invalid(["path", name], "int_parsing", NOT_AN_INT.into(), json!(raw), json!(null)))
}

/// `Field(min_length=, max_length=)` sur une chaîne : en caractères, comme pydantic.
fn check_len(field: &str, value: &str, min: usize, max: usize) -> Result<(), ApiError> {
    let n = value.chars().count();
    if n < min {
        let s = if min > 1 { "s" } else { "" };
        return Err(invalid(["body", field], "string_too_short", format!("String should have at least {min} character{s}"), json!(value), json!({ "min_length": min })));
    }
    if n > max {
        return Err(invalid(["body", field], "string_too_long", format!("String should have at most {max} characters"), json!(value), json!({ "max_length": max })));
    }
    Ok(())
}

/// `Field(min_length=, max_length=)` sur une liste.
fn check_items(field: &str, n: usize, min: usize, max: usize) -> Result<(), ApiError> {
    if n < min {
        return Err(invalid(["body", field], "too_short", format!("List should have at least {min} item after validation, not {n}"), json!([]), json!({ "field_type": "List", "min_length": min, "actual_length": n })));
    }
    if n > max {
        return Err(invalid(["body", field], "too_long", format!("List should have at most {max} items after validation, not {n}"), json!([]), json!({ "field_type": "List", "max_length": max, "actual_length": n })));
    }
    Ok(())
}

/// Corps JSON, avec les refus de FastAPI : corps vide → 422 « Field required » ;
/// UTF-8 invalide → 400 ; JSON illisible → 422 `json_invalid` ; JSON qui ne colle
/// pas au modèle → 422 avec le chemin du champ (une seule erreur, la première).
struct ApiJson<T>(T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        let bytes = Bytes::from_request(req, state).await.map_err(ApiError::internal)?;
        decode_body(&bytes).map(ApiJson)
    }
}

/// Décode un corps JSON (voir `ApiJson`) ; sert aussi aux routes qui relaient parfois à Python après l'avoir lu.
fn decode_body<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ApiError> {
    {
        if bytes.is_empty() {
            return Err(body_error(vec![json!("body")], "missing", "Field required".into(), json!(null), json!(null)));
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "There was an error parsing the body"));
        };
        let value: Value = serde_json::from_str(text).map_err(|e| {
            // Même position que Python (`char N`) pour un corps d'une ligne ; le texte de l'erreur est celui de serde.
            // Python compte à partir de 0 ; pour une fin de texte inattendue il pointe un caractère plus loin que serde.
            let pos = if e.is_eof() { e.column() } else { e.column().saturating_sub(1) };
            let reason = python_json_error(&e.to_string(), text);
            let reason = reason.as_str();
            body_error(vec![json!("body"), json!(pos)], "json_invalid", "JSON decode error".into(), json!({}), json!({ "error": reason }))
        })?;
        serde_path_to_error::deserialize::<_, T>(&value).map_err(|e| {
            let path: Vec<Value> = e
                .path()
                .iter()
                .map(|s| match s {
                    serde_path_to_error::Segment::Seq { index } => json!(index),
                    serde_path_to_error::Segment::Map { key } => json!(key),
                    serde_path_to_error::Segment::Enum { variant } => json!(variant),
                    serde_path_to_error::Segment::Unknown => json!("?"),
                })
                .collect();
            let at = |path: &[Value]| {
                path.iter().try_fold(&value, |v, seg| match seg {
                    Value::Number(n) => v.get(n.as_u64()? as usize),
                    Value::String(k) => v.get(k.as_str()),
                    _ => None,
                })
                .cloned()
                .unwrap_or(Value::Null)
            };
            let inner = e.inner().to_string();
            let mut loc = vec![json!("body")];
            loc.extend(path.iter().cloned());
            // serde : « missing field `name` » (chemin = l'objet qui le contient) → « Field required ».
            match inner.strip_prefix("missing field `").and_then(|m| m.split('`').next()) {
                Some(field) => {
                    loc.push(json!(field));
                    body_error(loc, "missing", "Field required".into(), at(&path), json!(null))
                }
                None if inner.ends_with("expected a sequence") => body_error(loc, "list_type", "Input should be a valid list".into(), at(&path), json!(null)),
                None if inner.ends_with("expected a string") => body_error(loc, "string_type", "Input should be a valid string".into(), at(&path), json!(null)),
                None if inner.starts_with("invalid type: string") && inner.ends_with("expected i64") => body_error(loc, "int_parsing", NOT_AN_INT.into(), at(&path), json!(null)),
                None => body_error(loc, "value_error", inner, at(&path), json!(null)),
            }
        })
    }
}

fn body_error(loc: Vec<Value>, kind: &str, msg: String, input: Value, ctx: Value) -> ApiError {
    let mut e = json!({ "type": kind, "loc": loc, "msg": msg, "input": input });
    if !ctx.is_null() {
        e["ctx"] = ctx;
    }
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, json!([e]))
}

/// Encodage de pourcentage de Python (`quote(s, safe="")`), qu'httpx applique aux
/// paramètres : tout sauf lettres, chiffres et `_ . - ~`.
pub(crate) fn url_encode(s: &str) -> String {
    s.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

/// Message de `json.JSONDecodeError` de Python pour l'erreur serde équivalente (les cas courants).
fn python_json_error(serde: &str, text: &str) -> String {
    let reason = serde.rsplit_once(" at line ").map_or(serde, |(r, _)| r);
    let python = if reason.starts_with("key must be a string") {
        "Expecting property name enclosed in double quotes"
    } else if reason.starts_with("EOF while parsing an object") || reason.starts_with("EOF while parsing a list") {
        // Texte coupé : le message dépend de ce qui était attendu après le dernier caractère.
        match text.trim_end().chars().last() {
            Some('{') | Some(',') if reason.contains("object") => "Expecting property name enclosed in double quotes",
            Some('[') | Some(',') | Some(':') => "Expecting value",
            _ => "Expecting ',' delimiter",
        }
    } else if reason.starts_with("expected `,` or `}`") || reason.starts_with("expected `,` or `]`") {
        "Expecting ',' delimiter"
    } else if reason.starts_with("expected `:`") {
        "Expecting ':' delimiter"
    } else if reason.starts_with("trailing characters") {
        "Extra data"
    } else if reason.starts_with("expected value") || reason.starts_with("EOF while parsing a value") {
        "Expecting value"
    } else if reason.starts_with("EOF while parsing a string") {
        "Unterminated string starting at"
    } else {
        reason
    };
    python.to_owned()
}

/// `bool` de pydantic (mode souple) pour une valeur de requête.
fn parse_bool(raw: &str) -> Option<bool> {
    match raw.to_lowercase().as_str() {
        "1" | "true" | "t" | "yes" | "y" | "on" => Some(true),
        "0" | "false" | "f" | "no" | "n" | "off" => Some(false),
        _ => None,
    }
}

/// Rassemble d'avance le fichier d'un exclu, dans la qualité qui sera lue.
pub async fn exclusive_ahead(s: &AppState, id: &str, quality: &str) -> bool {
    exclusives_write::exclusive_file(s, id, quality, None).await.is_ok()
}

/// Le fichier d'un exclu (rapatrié au besoin), pour le karaoké.
pub async fn exclusive_audio(s: &AppState, id: &str) -> Result<std::path::PathBuf, String> {
    exclusives_write::exclusive_file(s, id, "best", None).await.map(|f| f.0).map_err(|e| e.1.as_str().unwrap_or("Exclu introuvable.").to_owned())
}
