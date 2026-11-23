//! Bon artiste, bonne photo dans les stats (`app/services/artist_photos.py`) : chaque artiste classé est vérifié
//! par son nom sur Deezer ; l'identifiant est gardé s'il correspond, sinon l'artiste est retrouvé par recherche.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use futures_util::{StreamExt, stream::FuturesUnordered};

use crate::{app::AppState, deezer::artist_key, search::rank_artists, stats::RankedItem};

/// Nom normalisé → (identifiant Deezer, photo), ou `None` si introuvable.
#[derive(Default)]
pub struct PhotoCache(Mutex<HashMap<String, Option<(String, Option<String>)>>>);

async fn identify(s: &AppState, name: &str, source: Option<&str>, source_id: Option<&str>) -> Option<Option<(String, Option<String>)>> {
    let wanted = artist_key(name);
    if let Some(hit) = s.photos.0.lock().unwrap().get(&wanted) {
        return Some(hit.clone());
    }
    let mut found = None;
    let looked: Result<(), String> = async {
        if let (Some("deezer"), Some(id)) = (source, source_id.filter(|i| !i.is_empty())) {
            let artist = s.deezer.artist(id).await.map_err(|e| e.to_string())?;
            if artist_key(&artist.name) == wanted {
                found = Some((artist.source_id, artist.picture_url));
            }
        }
        if found.is_none() {
            let candidates = rank_artists(name, s.deezer.search_artists(name, 5).await.map_err(|e| e.to_string())?);
            if let Some(exact) = candidates.into_iter().find(|a| artist_key(&a.name) == wanted) {
                found = Some((exact.source_id, exact.picture_url));
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = looked {
        tracing::info!("Photo de {name} introuvable : {e}");
        return None; // pas mis en cache : on réessaiera
    }
    s.photos.0.lock().unwrap().insert(wanted, found.clone());
    Some(found)
}

/// Corrige sur place les `limit` premiers artistes classés : identifiant Deezer vérifié et photo réelle.
/// Au bout de 8 s, ce qui n'est pas arrivé viendra au prochain affichage.
pub async fn fix(s: &AppState, items: &mut [RankedItem], limit: usize) {
    let n = items.len().min(limit);
    let mut pending: FuturesUnordered<_> = items[..n]
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let (name, source, source_id) = (it.name.clone(), it.source.clone(), it.source_id.clone());
            async move { (i, identify(s, &name, source.as_deref(), source_id.as_deref()).await) }
        })
        .collect();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while let Ok(Some((i, found))) = tokio::time::timeout_at(deadline, pending.next()).await {
        if let Some(Some((id, picture))) = found {
            items[i].source = Some("deezer".into());
            items[i].source_id = Some(id);
            items[i].picture_url = picture;
        }
    }
}
