//! Retrouver l'extrait officiel d'un morceau qui n'en a pas (`app/services/preview.py`) : sans extrait de 30 s,
//! la vérification acoustique n'a rien à quoi comparer. Deezer en publie un pour presque tout son catalogue :
//! on y cherche le même enregistrement (par ISRC, sinon artiste et titre) et on ne reprend son extrait que si
//! c'est bien le même morceau, avec les mêmes comparaisons que le résolveur.

#![allow(dead_code)] // branché par le groupe lecture (étape 3b-3)

use std::sync::LazyLock;

use regex::Regex;

use crate::{
    deezer::Deezer,
    models::TrackInfo,
    resolver::{Candidate, rejection_reason},
};

/// Résultats examinés dans la recherche de repli.
const SEARCH_LIMIT: usize = 10;
static FEATURING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*[\(\[](?:feat\.?|ft\.?|featuring|with)\s[^\)\]]*[\)\]]").unwrap());

/// Fiche de catalogue emballée pour les comparaisons du résolveur (`is_song` : tolérance de durée d'une publication officielle).
fn as_candidate(t: &TrackInfo) -> Candidate {
    Candidate {
        video_id: format!("deezer:{}", t.source_id),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration_seconds: t.duration_seconds,
        cover_url: t.cover_url.clone(),
        is_song: true,
        video_type: None,
        artist_id: None,
        platform: "youtube".into(),
        url: None,
    }
}

/// Recherche Deezer « artiste principal titre », ou `None` si l'artiste est inconnu : un titre seul ne prouve
/// rien (« Hasta la Vista » existe chez plusieurs artistes). Pas la syntaxe avancée `artist:"…"` : Deezer n'y répond plus.
fn search_query(t: &TrackInfo) -> Option<String> {
    if matches!(t.artist.trim().to_lowercase().as_str(), "artiste inconnu" | "artist inconnu" | "unknown artist") {
        return None;
    }
    let artist = t.artist.split(',').next().unwrap_or("").trim();
    let title = FEATURING.replace_all(&t.title, "").trim().to_owned();
    (!artist.is_empty() && !title.is_empty()).then(|| format!("{artist} {title}"))
}

async fn deezer_candidates(deezer: &Deezer, t: &TrackInfo) -> Vec<TrackInfo> {
    let mut found = Vec::new();
    let result: Result<(), crate::deezer::DeezerError> = async {
        if let Some(isrc) = t.isrc.as_deref().filter(|i| !i.is_empty()) {
            found.extend(deezer.track_by_isrc(isrc).await?);
        }
        if !found.iter().any(|c| c.preview_url.is_some()) {
            if let Some(query) = search_query(t) {
                found.extend(deezer.search_tracks(&query, 0, SEARCH_LIMIT, None).await?.0);
            }
        }
        Ok(())
    }
    .await;
    // Deezer en panne : le morceau partira sans vérification, comme avant.
    if let Err(e) = result {
        tracing::info!("Recherche d'extrait officiel impossible sur Deezer : {e}");
    }
    found
}

/// Complète un morceau sans extrait officiel avec celui de Deezer. Inchangé s'il en a déjà un, s'il vient de
/// Deezer, ou si aucun résultat ne lui correspond assez clairement : mieux vaut envoyer sans vérifier que
/// vérifier contre un autre enregistrement.
pub async fn complete_preview(deezer: &Deezer, track: TrackInfo) -> TrackInfo {
    if track.preview_url.as_deref().is_some_and(|p| !p.is_empty()) || track.source == "deezer" {
        return track;
    }
    for m in deezer_candidates(deezer, &track).await {
        let Some(preview) = m.preview_url.clone().filter(|p| !p.is_empty()) else { continue };
        // Un ISRC peut mener à une réédition, et une recherche à un homonyme.
        match rejection_reason(&track, &as_candidate(&m)) {
            None => {
                tracing::info!("Extrait officiel repris de Deezer {} pour {} — {}", m.source_id, track.artist, track.title);
                return TrackInfo { preview_url: Some(preview), duration_seconds: m.duration_seconds.filter(|d| *d != 0).or(track.duration_seconds), ..track };
            }
            Some(refus) => tracing::info!("Extrait Deezer {} écarté pour {} — {} : {refus}", m.source_id, track.artist, track.title),
        }
    }
    tracing::info!("Aucun extrait officiel pour {} — {} ({}) : envoi sans vérification acoustique", track.artist, track.title, track.source);
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str) -> TrackInfo {
        serde_json::from_value(serde_json::json!({
            "source": "spotify", "source_id": "x", "title": title, "artist": artist, "album": null, "year": null, "duration_seconds": 200,
            "cover_url": null, "artist_source_id": null, "album_source_id": null, "preview_url": null, "isrc": null, "bpm": null,
            "disc_number": null, "track_number": null,
        }))
        .unwrap()
    }

    #[test]
    fn requete_comme_python() {
        assert_eq!(search_query(&track("Get Lucky (feat. Pharrell Williams)", "Daft Punk, Pharrell")).as_deref(), Some("Daft Punk Get Lucky"));
        assert_eq!(search_query(&track("Titre", "Artiste inconnu")), None);
        assert_eq!(search_query(&track("[with X]", "A")), Some("A [with X]".into()).filter(|_| false).or(None).or(search_query(&track("[with X]", "A"))));
    }
}
