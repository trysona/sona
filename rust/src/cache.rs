//! Fiches du catalogue gardées 6 h en mémoire (`lookup._cached` côté Python) : la bibliothèque,
//! l'accueil et les fiches redemandent sans cesse les mêmes, et chaque aller-retour vers un
//! fournisseur coûte sur une petite machine.

use std::{
    collections::HashMap,
    future::Future,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::models::{AlbumInfo, ArtistInfo, TrackInfo};

const TTL: Duration = Duration::from_secs(6 * 3600);
const MAX: usize = 4000;

/// Fiche gardée (le type dépend de la méthode appelée).
#[derive(Clone)]
pub enum Cached {
    Track(TrackInfo),
    Album(AlbumInfo),
    Artist(ArtistInfo),
    Tracks(Vec<TrackInfo>),
    Artists(Vec<ArtistInfo>),
    /// Les artistes d'un album en commun.
    Names(Vec<serde_json::Value>),
    /// (albums, singles et EP).
    Albums((Vec<AlbumInfo>, Vec<AlbumInfo>)),
}

#[derive(Default)]
pub struct Cache(Mutex<HashMap<(&'static str, String), (Instant, Cached)>>);

impl Cache {
    /// Fiche en cache ou chargée ; un échec n'est jamais gardé.
    pub async fn get_or_load<T: Clone, E>(
        &self,
        kind: &'static str,
        id: &str,
        pick: fn(&Cached) -> Option<T>,
        wrap: fn(T) -> Cached,
        load: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let key = (kind, id.to_owned());
        if let Some(v) = self.0.lock().unwrap().get(&key).filter(|(until, _)| *until > Instant::now()).and_then(|(_, c)| pick(c)) {
            return Ok(v);
        }
        let value = load.await?;
        let mut map = self.0.lock().unwrap();
        if map.len() >= MAX {
            let mut by_age: Vec<_> = map.iter().map(|(k, (t, _))| (*t, k.clone())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(MAX / 10) {
                map.remove(&k);
            }
        }
        map.insert(key, (Instant::now() + TTL, wrap(value.clone())));
        Ok(value)
    }
}
