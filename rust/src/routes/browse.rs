//! Radios thématiques (`app/api/routers/browse.py`). Les portraits détourés des covers (`/radios/{id}/cover`) restent à Python.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use serde::Serialize;

use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    models::Track,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/browse/radios", get(radios)).route("/radios/{radio_id}/tracks", get(radio_tracks))
}

/// Radios triées à la main : `/radio/genres` de Deezer mélange les vraies stations à des dizaines de
/// radios de test ou de partenariats. Les identifiants de station sont stables.
const CURATED_RADIOS: [(&str, &[(&str, &str)]); 9] = [
    ("Rap & Hip-Hop", &[("39021", "Rap français"), ("30991", "Hip-hop"), ("31021", "Rap US"), ("37101", "Hip-Hop Old School"), ("40622", "Grime")]),
    ("Pop & Hits", &[("37151", "Hits"), ("31061", "Pop"), ("39604", "Français & Francophones"), ("38305", "Années 80"), ("30771", "Indie"), ("44784", "Energy Boost")]),
    ("R&B, Soul & Funk", &[("30881", "R&B"), ("30811", "R&B Old School"), ("38445", "Motown"), ("30861", "Soul"), ("30831", "Funk"), ("30841", "Disco")]),
    ("Électro & Dance", &[("36891", "Deep House"), ("648", "EDM"), ("30951", "Dance"), ("30851", "Techno"), ("30621", "Electronic"), ("37635", "Electro Swing")]),
    ("Rock & Metal", &[("42182", "Rock"), ("37765", "Classiques du rock"), ("30931", "Pop Rock"), ("37031", "Hard Rock"), ("30781", "Alternative"), ("30901", "Metal")]),
    ("Humeurs", &[("38435", "Pause acoustique"), ("39051", "Mélancolie"), ("39031", "Au coin du feu"), ("38225", "Concentration"), ("42924", "Humeurs intérieures"), ("45104", "Roadtrip")]),
    ("Chanson française", &[("38405", "Nouvelle scène"), ("38395", "Chanson française"), ("42522", "Variété française")]),
    ("Monde", &[("30941", "Reggaeton"), ("36791", "Latino"), ("31091", "Reggae"), ("39101", "Bossa Nova"), ("87", "World")]),
    ("Jazz & Classique", &[("31031", "Jazz"), ("31051", "Jazz vocal"), ("30661", "Classique"), ("30701", "Musiques de films")]),
];

#[derive(Serialize)]
struct RadioStation {
    id: &'static str,
    title: &'static str,
    picture_url: String,
}

#[derive(Serialize)]
struct RadioGroup {
    title: &'static str,
    radios: Vec<RadioStation>,
}

async fn radios(_: Approved) -> Json<Vec<RadioGroup>> {
    Json(
        CURATED_RADIOS
            .iter()
            .map(|(title, stations)| RadioGroup {
                title,
                // Redirige vers l'image 1000 px du CDN Deezer : aucun appel réseau pour la liste.
                radios: stations
                    .iter()
                    .map(|(id, name)| RadioStation { id, title: name, picture_url: format!("https://api.deezer.com/radio/{id}/image?size=xl") })
                    .collect(),
            })
            .collect(),
    )
}

/// Nouveau tirage à chaque appel : l'app en redemande quand la file se vide.
async fn radio_tracks(State(s): State<AppState>, _: Approved, Path(radio_id): Path<String>) -> Result<Json<Vec<Track>>, ApiError> {
    if radio_id.is_empty() || !radio_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Identifiant de radio invalide."));
    }
    // Le réservoir bâti sur plusieurs sources ; à défaut (pas de thème, Deezer muet), la station Deezer seule.
    let tracks = match crate::radio_mix::tracks(&s, &radio_id, 25).await {
        Some(tracks) => tracks,
        None => s.deezer.radio_tracks(&radio_id).await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, &e.to_string()))?,
    };
    Ok(Json(tracks.into_iter().map(Into::into).collect()))
}
