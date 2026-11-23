//! Message d'erreur HTTP à la manière de `httpx.Response.raise_for_status`, repris tel quel par les
//! fournisseurs : il remonte jusqu'à l'écran de l'app (502 « detail »).

/// « Client error '404 Not Found' for url '…'\nFor more information check: … ».
pub fn error_text(e: reqwest::Error) -> String {
    match (e.status(), e.url().cloned()) {
        (Some(status), Some(url)) => {
            let kind = match status.as_u16() {
                100..=199 => "Informational response",
                300..=399 => "Redirect response",
                400..=499 => "Client error",
                _ => "Server error",
            };
            format!(
                "{kind} '{} {}' for url '{url}'\nFor more information check: https://developer.mozilla.org/en-US/docs/Web/HTTP/Status/{}",
                status.as_u16(),
                status.canonical_reason().unwrap_or(""),
                status.as_u16()
            )
        }
        _ => e.without_url().to_string(),
    }
}
