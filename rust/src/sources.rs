//! Sources audio acceptables d'un morceau, de la plus probable à la moins probable (`resolver.iter_audio_sources`).
//!
//! L'appelant télécharge chaque source, la compare à l'extrait officiel et s'arrête au bout de quelques essais :
//! l'ordre compte. Viennent donc 1. le meilleur titre publié par l'artiste sur YouTube Music ; 2. les publications
//! de l'artiste sur SoundCloud ; 3. les autres résultats YouTube Music (reposts), puis SoundCloud ; 4. la recherche
//! YouTube de yt-dlp, en dernier recours. Chaque recherche n'est lancée qu'une fois les précédentes épuisées.

#![allow(dead_code)] // branché par le groupe lecture (étape 3b-3)

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use async_stream::stream;
use futures_util::Stream;
use serde_json::Value;

use crate::{
    models::TrackInfo,
    resolver::{Candidate, is_by_artist, known_source, query_variants, rank_owned, score_candidate},
    ytdlp::Ytdlp,
    ytmusic::YtMusic,
};

#[derive(Debug)]
pub struct ResolutionError(pub &'static str);

/// Les trois moteurs de recherche (injectables : les tests n'appellent pas YouTube).
pub trait Searcher: Send + Sync {
    fn ytmusic(&self, query: &str) -> impl std::future::Future<Output = Vec<Candidate>> + Send;
    fn soundcloud(&self, query: &str) -> impl std::future::Future<Output = Vec<Candidate>> + Send;
    fn youtube(&self, query: &str) -> impl std::future::Future<Output = Vec<Candidate>> + Send;
}

/// Les vrais moteurs.
pub struct Engines {
    pub ytmusic: Arc<YtMusic>,
    pub ytdlp: Arc<Ytdlp>,
    pub cookies: Option<PathBuf>,
}

/// Résultat de recherche SoundCloud → candidat (`_candidate_from_soundcloud`) ; le `round` de Python arrondit à l'entier pair.
pub fn candidate_from_soundcloud(entry: &Value) -> Option<Candidate> {
    let id = match entry.get("id")? {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Number(n) if n.as_f64() != Some(0.0) => n.to_string(),
        _ => return None,
    };
    let url = ["webpage_url", "url"].iter().find_map(|k| entry.get(k).and_then(Value::as_str).filter(|u| !u.is_empty()))?;
    let s = |k: &str| entry.get(k).and_then(Value::as_str).filter(|v| !v.is_empty());
    Some(Candidate {
        video_id: format!("soundcloud:{id}"),
        title: s("title").unwrap_or("").to_owned(),
        artist: s("uploader").unwrap_or("").to_owned(),
        album: None,
        duration_seconds: entry.get("duration").and_then(Value::as_f64).filter(|d| *d != 0.0).map(|d| d.round_ties_even() as i64),
        cover_url: entry.get("thumbnails").and_then(Value::as_array).and_then(|t| t.last()).and_then(|t| t.get("url")).and_then(Value::as_str).map(str::to_owned),
        is_song: false,
        video_type: None,
        artist_id: None,
        platform: "soundcloud".into(),
        url: Some(url.to_owned()),
    })
}

impl Searcher for Engines {
    async fn ytmusic(&self, query: &str) -> Vec<Candidate> {
        self.ytmusic.search_candidates(&[query.to_owned()]).await
    }

    async fn soundcloud(&self, query: &str) -> Vec<Candidate> {
        self.ytdlp.search("scsearch", query, None).await.iter().filter_map(candidate_from_soundcloud).collect()
    }

    async fn youtube(&self, query: &str) -> Vec<Candidate> {
        self.ytdlp.search_youtube(query, self.cookies.as_deref()).await
    }
}

fn log_choice(track: &TrackInfo, best: &Candidate) {
    tracing::info!(
        "Source {} pour {} — {} ({:?}s) : {} « {} » par {} ({:?}s, score {:.2})",
        best.platform, track.artist, track.title, track.duration_seconds, best.video_id, best.title, best.artist, best.duration_seconds,
        score_candidate(track, best)
    );
}

/// Tous les résultats de recherche (retenus ou non), pour le diagnostic d'un titre qui ne se lance pas.
pub type Found = Arc<Mutex<Vec<Candidate>>>;

/// `excluded` : sources signalées « Mauvaise version ? », jamais reproposées. `preferred` : source déjà retenue
/// pour ce morceau, proposée d'emblée sans aucune recherche (le plus lent). Termine par `Err` si aucun moteur n'a répondu.
pub fn iter_audio_sources<'a, S: Searcher + 'a>(
    searcher: &'a S,
    track: TrackInfo,
    excluded: HashSet<String>,
    preferred: Option<String>,
    found: Found,
) -> impl Stream<Item = Result<Candidate, ResolutionError>> + 'a {
    stream! {
        if track.source == "soundcloud" {
            // Titre SoundCloud (importé tel quel) : son audio à lui, rien à chercher.
            yield Ok(known_source(&track, &format!("soundcloud:{}", track.source_id)));
            return;
        }
        if track.source == "youtube" {
            yield Ok(Candidate {
                video_id: track.source_id.clone(), title: track.title.clone(), artist: track.artist.clone(), album: track.album.clone(),
                duration_seconds: track.duration_seconds, cover_url: track.cover_url.clone(), is_song: false, video_type: None,
                artist_id: None, platform: "youtube".into(), url: None,
            });
            return;
        }
        let mut offered: HashSet<String> = excluded;
        if let Some(p) = preferred.filter(|p| !offered.contains(p)) {
            offered.insert(p.clone());
            yield Ok(known_source(&track, &p));
        }

        // Dès qu'un titre publié par l'artiste convient, on s'arrête : inutile de lancer les autres formulations.
        let queries = query_variants(&track);
        let mut youtube_music: Vec<Candidate> = Vec::new();
        // La première est la bonne neuf fois sur dix ; sinon les autres partent ensemble (leurs réponses sont lues dans l'ordre).
        let mut answers: std::collections::VecDeque<Vec<Candidate>> = Default::default();
        for (i, query) in queries.iter().enumerate() {
            if i == 1 {
                answers = futures_util::future::join_all(queries[1..].iter().map(|q| searcher.ytmusic(q))).await.into();
            }
            let fresh = if i == 0 { searcher.ytmusic(query).await } else { answers.pop_front().unwrap_or_default() };
            let snapshot = {
                let mut all = found.lock().unwrap();
                let known: HashSet<String> = all.iter().map(|c| c.video_id.clone()).collect();
                all.extend(fresh.into_iter().filter(|c| !known.contains(&c.video_id)));
                all.clone()
            };
            youtube_music = rank_owned(&track, &snapshot);
            if youtube_music.iter().any(|c| is_by_artist(&track, c) && !offered.contains(&c.video_id)) {
                break;
            }
        }

        // Premier titre publié par l'artiste lui-même.
        if let Some(c) = youtube_music.iter().find(|c| is_by_artist(&track, c)).cloned() {
            if offered.insert(c.video_id.clone()) {
                log_choice(&track, &c);
                yield Ok(c);
            }
        }

        let sc_results = match queries.first() { Some(q) => searcher.soundcloud(q).await, None => Vec::new() };
        found.lock().unwrap().extend(sc_results.iter().cloned());
        let soundcloud = rank_owned(&track, &sc_results);
        for c in soundcloud.iter().filter(|c| is_by_artist(&track, c)) {
            if offered.insert(c.video_id.clone()) {
                log_choice(&track, c);
                yield Ok(c.clone());
            }
        }
        for c in youtube_music.iter().chain(&soundcloud) {
            if offered.insert(c.video_id.clone()) {
                log_choice(&track, c);
                yield Ok(c.clone());
            }
        }

        tracing::info!("Plus de source YouTube Music ni SoundCloud pour {:?} — repli sur la recherche yt-dlp", queries.first());
        for query in queries.iter().take(2) {
            let fallback = searcher.youtube(query).await;
            found.lock().unwrap().extend(fallback.iter().cloned());
            for c in rank_owned(&track, &fallback) {
                if offered.insert(c.video_id.clone()) {
                    log_choice(&track, &c);
                    yield Ok(c);
                }
            }
        }

        if found.lock().unwrap().is_empty() {
            yield Err(ResolutionError("Recherche de la source impossible."));
        } else if offered.is_empty() {
            tracing::info!("Aucun des résultats ne convient pour {} — {}", track.artist, track.title);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    struct Fake {
        variants: Vec<String>,
        ytmusic: Vec<Vec<Candidate>>,
        soundcloud: Vec<Candidate>,
        ytdlp: Vec<Candidate>,
    }

    impl Searcher for Fake {
        async fn ytmusic(&self, query: &str) -> Vec<Candidate> {
            let i = self.variants.iter().position(|v| v == query).unwrap();
            self.ytmusic.get(i).cloned().unwrap_or_default()
        }

        async fn soundcloud(&self, _: &str) -> Vec<Candidate> {
            self.soundcloud.clone()
        }

        async fn youtube(&self, _: &str) -> Vec<Candidate> {
            self.ytdlp.clone()
        }
    }

    fn candidate(v: &Value) -> Candidate {
        let s = |k: &str| v[k].as_str().map(str::to_owned);
        Candidate {
            video_id: s("id").unwrap(),
            title: s("title").unwrap(),
            artist: s("artist").unwrap(),
            album: None,
            duration_seconds: v["duration"].as_i64(),
            cover_url: None,
            is_song: v["is_song"].as_bool().unwrap(),
            video_type: s("video_type"),
            artist_id: None,
            platform: s("platform").unwrap(),
            url: s("url"),
        }
    }

    fn track(v: &Value) -> TrackInfo {
        let s = |k: &str| v[k].as_str().map(str::to_owned);
        serde_json::from_value(serde_json::json!({
            "source": s("source"), "source_id": s("source_id"), "title": s("title"), "artist": s("artist"), "album": s("album"), "year": null,
            "duration_seconds": v["duration"], "cover_url": null, "artist_source_id": null, "album_source_id": null, "preview_url": null,
            "isrc": null, "bpm": null, "disc_number": null, "track_number": null,
        }))
        .unwrap()
    }

    /// Rejoue 105 scénarios : mêmes moteurs factices que le Python, même suite d'identifiants proposés (ou la même erreur).
    #[tokio::test]
    async fn meme_ordre_que_python() {
        let corpus: Value = serde_json::from_str(include_str!("../tests/fixtures/sources_cases.json")).unwrap();
        let (mut longest, mut errors) = (0, 0);
        for case in corpus["cases"].as_array().unwrap() {
            let engines = &case["engines"];
            let list = |v: &Value| -> Vec<Candidate> { v.as_array().unwrap().iter().map(candidate).collect() };
            let fake = Fake {
                variants: case["variants"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect(),
                ytmusic: engines["ytmusic"].as_array().unwrap().iter().map(list).collect(),
                soundcloud: list(&engines["soundcloud"]),
                ytdlp: list(&engines["ytdlp"]),
            };
            let t = track(&case["track"]);
            let excluded = case["excluded"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
            let found: Found = Arc::default();
            let stream = iter_audio_sources(&fake, t, excluded, case["preferred"].as_str().map(str::to_owned), found);
            futures_util::pin_mut!(stream);
            let mut offered: Vec<String> = Vec::new();
            while let Some(item) = stream.next().await {
                offered.push(match item {
                    Ok(c) => c.video_id,
                    Err(_) => "ERREUR".into(),
                });
            }
            let want: Vec<&str> = case["offered"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(offered, want, "{} | {} | {}", case["track"]["title"], case["config"], case["scenario"]);
            longest = longest.max(offered.len());
            errors += offered.iter().any(|o| o == "ERREUR") as usize;
        }
        assert!(longest >= 5 && errors >= 3, "le corpus doit exercer de longues suites et les erreurs ({longest}, {errors})");
    }

    #[test]
    fn soundcloud_arrondi_pair() {
        // `round` de Python : 2,5 → 2 ; 3,5 → 4.
        let e = |d: f64| candidate_from_soundcloud(&serde_json::json!({"id": 9, "url": "https://sc/x", "duration": d})).unwrap().duration_seconds;
        assert_eq!((e(2.5), e(3.5), e(200.4)), (Some(2), Some(4), Some(200)));
        assert!(candidate_from_soundcloud(&serde_json::json!({"id": 9})).is_none());
    }
}
