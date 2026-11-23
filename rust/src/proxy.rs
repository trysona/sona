//! Repli : toute route que Rust ne sert pas encore est relayée telle quelle à
//! l'API Python (corps et réponse en flux : les requêtes `Range` de l'audio
//! passent intactes, sans rien charger en mémoire).

use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use axum::Json;
use serde_json::json;

use crate::app::AppState;

const HOP_BY_HOP: [&str; 7] = [
    "connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailers", "upgrade",
];

fn forwardable(headers: &HeaderMap) -> impl Iterator<Item = (&header::HeaderName, &header::HeaderValue)> {
    // `Host` est gardé : Python s'en sert pour fabriquer les liens de partage.
    headers.iter().filter(|(k, _)| {
        !HOP_BY_HOP.contains(&k.as_str()) && *k != header::TRANSFER_ENCODING
    })
}

pub async fn fallback(State(state): State<AppState>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let mut upstream = state
        .http
        .request(parts.method, format!("{}{}", state.settings.upstream, path))
        .body(reqwest::Body::wrap_stream(body.into_data_stream()));
    for (name, value) in forwardable(&parts.headers) {
        upstream = upstream.header(name, value);
    }

    match upstream.send().await {
        Ok(resp) => {
            let mut out = Response::builder().status(resp.status());
            for (name, value) in forwardable(resp.headers()) {
                out = out.header(name, value);
            }
            out.body(Body::from_stream(resp.bytes_stream())).unwrap_or_else(|e| {
                (StatusCode::BAD_GATEWAY, e.to_string()).into_response()
            })
        }
        Err(e) => {
            tracing::warn!("API Python injoignable : {e}");
            (StatusCode::BAD_GATEWAY, Json(json!({ "detail": "API Python injoignable." }))).into_response()
        }
    }
}
