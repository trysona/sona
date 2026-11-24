//! Paroles d'un morceau, de la meilleure source disponible (`app/services/lyrics.py`) : LRCLIB, NetEase, Musixmatch et Genius interrogés
//! en parallèle ; chaque réponse est vérifiée (titre, artiste, album, durée) ; on garde la plus précise (mot, ligne, texte brut) puis la
//! mieux appariée. Le résultat est gardé en base (`lyrics_cache`), absences comprises ; des paroles à la ligne ou brutes restent affichées
//! pendant qu'on en cherche de meilleures en arrière-plan.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{FutureExt, StreamExt, future::BoxFuture, stream::FuturesUnordered};
use sqlx::SqlitePool;
use tokio::{
    sync::{Semaphore, watch},
    time::Instant,
};

use super::{
    genius::Genius,
    lrclib::Lrclib,
    model::{self, Lyrics, TTL_MISSING, TTL_MISSING_AFTER_ERROR, cache_key, clean_title, main_artist},
    musixmatch::Musixmatch,
    netease::Netease,
};
use crate::repo;

/// Temps laissé à chaque source avant de passer sans elle.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);
/// Dès qu'une source a répondu avec des paroles synchronisées, les autres ont ce délai pour faire mieux (mot par mot).
const FAST_GRACE: Duration = Duration::from_millis(250);
/// Quand seul du texte brut (ou une synchro approximative) est arrivé : délai plus court encore pour les sources lentes.
const PLAIN_GRACE: Duration = Duration::from_millis(900);
/// Préchauffage (titres suivants de la file) : au plus ce nombre de recherches à la fois.
const WARM_CONCURRENCY: usize = 3;

#[derive(Clone, Debug)]
pub struct LyricsResult {
    pub lyrics: Lyrics,
    pub source: String,
    pub language: Option<String>,
}

impl LyricsResult {
    pub fn sync(&self) -> &'static str {
        model::sync_level(&self.lyrics)
    }
}

struct Candidate {
    lyrics: Lyrics,
    source: &'static str,
    score: f64,
    language: Option<String>,
}

type JobOutcome = Result<Option<Candidate>, String>;
type Job = BoxFuture<'static, (&'static str, JobOutcome)>;
type Shared = watch::Receiver<Option<Result<Option<LyricsResult>, String>>>;

/// À précision et correspondance égales : LRCLIB (base ouverte, relue par des humains), puis Musixmatch, NetEase, Genius.
fn source_priority(source: &str) -> i32 {
    match source {
        "lrclib" => 4,
        "musixmatch" => 3,
        "netease" => 2,
        "genius" => 1,
        _ => 0,
    }
}

pub struct LyricsService {
    db: SqlitePool,
    lrclib: Arc<Lrclib>,
    netease: Option<Arc<Netease>>,
    musixmatch: Option<Arc<Musixmatch>>,
    genius: Option<Arc<Genius>>,
    /// Deux appareils qui demandent le même titre en même temps : une seule recherche.
    pending: Mutex<HashMap<String, Shared>>,
    /// Recherches de meilleures paroles en arrière-plan (une par titre).
    upgrades: Mutex<HashSet<String>>,
}

impl LyricsService {
    pub fn new(db: SqlitePool, lrclib: Arc<Lrclib>, netease: Option<Arc<Netease>>, musixmatch: Option<Arc<Musixmatch>>, genius: Option<Arc<Genius>>) -> Self {
        LyricsService { db, lrclib, netease, musixmatch, genius, pending: Mutex::default(), upgrades: Mutex::default() }
    }

    /// `Err` : aucune source n'a répondu (ou LRCLIB, la principale, est en panne) — l'app réessaie d'elle-même.
    pub async fn get(self: &Arc<Self>, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, refresh: bool) -> Result<Option<LyricsResult>, String> {
        let key = cache_key(title, artist, duration);
        if !refresh {
            if let Some(cached) = repo::lyrics_cache_peek(&self.db, &key).await.map_err(|e| e.to_string())? {
                if let Some(payload) = cached.payload.as_ref().filter(|p| p.as_object().is_some_and(|o| !o.is_empty())) {
                    if let Some(lyrics) = model::from_dict(payload) {
                        let known = LyricsResult { lyrics, source: cached.source.clone().unwrap_or_default(), language: cached.language.clone() };
                        if cached.expired {
                            // Paroles connues tout de suite ; de meilleures, peut-être, au prochain affichage.
                            self.upgrade_later(&key, title, artist, album, duration, known.clone());
                        }
                        return Ok(Some(known));
                    }
                } else if !cached.expired {
                    return Ok(None);
                }
                // Absence périmée : on cherche de nouveau, tout de suite.
            }
        }
        let mut rx = {
            let mut pending = self.pending.lock().unwrap();
            match pending.get(&key) {
                Some(rx) => rx.clone(),
                None => {
                    let (tx, rx) = watch::channel(None);
                    pending.insert(key.clone(), rx.clone());
                    let me = self.clone();
                    let (k, t, a, al) = (key.clone(), title.to_owned(), artist.to_owned(), album.map(str::to_owned));
                    // Dans sa propre tâche : un appelant qui abandonne n'interrompt pas la recherche des autres.
                    tokio::spawn(async move {
                        let result = me.lookup(&k, &t, &a, al.as_deref(), duration).await;
                        me.pending.lock().unwrap().remove(&k);
                        let _ = tx.send(Some(result));
                    });
                    rx
                }
            }
        };
        let done = rx.wait_for(|v| v.is_some()).await.map_err(|_| "recherche de paroles interrompue".to_owned())?;
        done.clone().unwrap_or(Ok(None))
    }

    /// Préchauffe le cache pour des titres qui vont passer (suite de la file) ; renvoie le nombre de titres pris en compte (8 au plus).
    pub fn warm(self: &Arc<Self>, items: Vec<(String, String, Option<String>, Option<i64>)>) -> usize {
        let gate = Arc::new(Semaphore::new(WARM_CONCURRENCY));
        let mut count = 0;
        for (title, artist, album, duration) in items.into_iter().take(8) {
            if title.is_empty() || artist.is_empty() {
                continue;
            }
            let (me, gate) = (self.clone(), gate.clone());
            tokio::spawn(async move {
                let _permit = gate.acquire().await;
                // Du préchauffage ne doit jamais rien casser : l'affichage réessaiera de lui-même.
                let _ = me.get(&title, &artist, album.as_deref(), duration, false).await;
            });
            count += 1;
        }
        count
    }

    fn upgrade_later(self: &Arc<Self>, key: &str, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, known: LyricsResult) {
        if self.pending.lock().unwrap().contains_key(key) || !self.upgrades.lock().unwrap().insert(key.to_owned()) {
            return;
        }
        let (me, k, t, a, al) = (self.clone(), key.to_owned(), title.to_owned(), artist.to_owned(), album.map(str::to_owned));
        tokio::spawn(async move {
            me.upgrade(&k, &t, &a, al.as_deref(), duration, known).await;
            me.upgrades.lock().unwrap().remove(&k);
        });
    }

    /// Paroles périmées : on cherche de nouveau, et on ne garde le nouveau résultat que s'il est au moins aussi précis.
    async fn upgrade(self: &Arc<Self>, key: &str, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, known: LyricsResult) {
        let (found, errors) = match self.search(title, artist, album, duration, None).await {
            Ok(r) => r,
            Err(_) => (None, vec!["toutes les sources".to_owned()]),
        };
        if let Some(found) = found {
            if model::tier(&found.lyrics) >= model::tier(&known.lyrics) {
                self.store(key, &found, &errors).await;
                if model::tier(&found.lyrics) > model::tier(&known.lyrics) {
                    tracing::info!("Paroles améliorées pour {artist} - {title} : {} ({})", found.source, found.sync());
                }
                return;
            }
        }
        let ttl = if errors.is_empty() { model::ttl(&known.lyrics) } else { TTL_MISSING };
        let _ = repo::lyrics_cache_set(&self.db, key, Some(&model::to_dict(&known.lyrics)), Some(&known.source), known.language.as_deref(), ttl).await;
    }

    async fn lookup(self: &Arc<Self>, key: &str, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> Result<Option<LyricsResult>, String> {
        let (result, errors) = self.search(title, artist, album, duration, Some(key)).await?;
        let Some(result) = result else {
            if errors.iter().any(|e| e.starts_with("lrclib ")) {
                // LRCLIB, la source principale, n'a pas répondu : ce n'est pas « pas de paroles ». Rien en cache, et une erreur que l'app réessaie.
                return Err(errors.join(" ; "));
            }
            let ttl = if errors.is_empty() { TTL_MISSING } else { TTL_MISSING_AFTER_ERROR };
            let _ = repo::lyrics_cache_set(&self.db, key, None, None, None, ttl).await;
            return Ok(None);
        };
        self.store(key, &result, &errors).await;
        Ok(Some(result))
    }

    async fn store(&self, key: &str, result: &LyricsResult, errors: &[String]) {
        let mut ttl = model::ttl(&result.lyrics);
        // Une source muette par erreur aurait peut-être eu mieux : on retentera plus tôt.
        if !errors.is_empty() {
            ttl = ttl.min(TTL_MISSING);
        }
        let _ = repo::lyrics_cache_set(&self.db, key, Some(&model::to_dict(&result.lyrics)), Some(&result.source), result.language.as_deref(), ttl).await;
    }

    /// Meilleures paroles de toutes les sources (et les sources en erreur). Rien trouvé : seconde passe avec le titre sans ses mentions.
    /// `Err` si aucune source n'a répondu.
    async fn search(self: &Arc<Self>, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, late_key: Option<&str>) -> Result<(Option<LyricsResult>, Vec<String>), String> {
        let (mut result, mut errors) = self.search_once(title, artist, album, duration, late_key).await?;
        let relaxed = model::base_title(title);
        // LRCLIB sans réponse : sa recherche continue, l'app redemandera ; inutile d'en lancer une seconde maintenant.
        let lrclib_down = errors.iter().any(|e| e.starts_with("lrclib "));
        if result.is_none() && relaxed != clean_title(title) && !lrclib_down {
            let (again, more) = self.search_once(&relaxed, artist, album, duration, None).await?;
            result = again;
            errors.extend(more);
        }
        Ok((result, errors))
    }

    fn jobs(self: &Arc<Self>, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> Vec<Job> {
        fn wrap(name: &'static str, fut: impl std::future::Future<Output = JobOutcome> + Send + 'static) -> Job {
            async move { (name, tokio::time::timeout(SOURCE_TIMEOUT, fut).await.unwrap_or_else(|_| Err("TimeoutError".into()))) }.boxed()
        }
        let (t, a, al) = (title.to_owned(), artist.to_owned(), album.map(str::to_owned));
        let mut jobs = vec![wrap("lrclib", {
            let lrclib = self.lrclib.clone();
            let (t, a, al) = (t.clone(), a.clone(), al.clone());
            async move {
                // LRCLIB fait déjà sa propre correspondance : on lui fait confiance.
                Ok(lrclib.get_lyrics(&t, &a, al.as_deref(), duration).await?.map(|lyrics| Candidate { lyrics, source: "lrclib", score: 0.9, language: None }))
            }
        })];
        if let Some(netease) = self.netease.clone() {
            let (t, a, al) = (t.clone(), a.clone(), al.clone());
            jobs.push(wrap("netease", async move { from_netease(&netease, &t, &a, al.as_deref(), duration).await }));
        }
        if let Some(mx) = self.musixmatch.clone() {
            let (t, a, al) = (t.clone(), a.clone(), al.clone());
            jobs.push(wrap("musixmatch", async move { from_musixmatch(&mx, &t, &a, al.as_deref(), duration).await }));
        }
        if let Some(genius) = self.genius.clone() {
            let (t, a) = (t.clone(), a.clone());
            jobs.push(wrap("genius", async move { from_genius(&genius, &t, &a).await }));
        }
        jobs
    }

    /// Interroge toutes les sources en même temps. Avec `late_key` (demande de l'utilisateur) : dès qu'une a des paroles synchronisées, les
    /// autres ont `FAST_GRACE` pour faire mieux ; sinon on répond avec ce qu'on a et elles finissent en arrière-plan (le cache s'améliore à leur
    /// arrivée). Sans (recherche de fond) : on attend toutes les sources.
    async fn search_once(self: &Arc<Self>, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>, late_key: Option<&str>) -> Result<(Option<LyricsResult>, Vec<String>), String> {
        let jobs = self.jobs(title, artist, album, duration);
        let total = jobs.len();
        let mut pending: FuturesUnordered<Job> = jobs.into_iter().collect();
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut deadline: Option<Instant> = None;
        while !pending.is_empty() {
            let first = match deadline {
                None => pending.next().await,
                Some(d) => match tokio::time::timeout_at(d, pending.next()).await {
                    Ok(x) => x,
                    Err(_) => break,
                },
            };
            let Some(first) = first else { break };
            absorb(first, &mut candidates, &mut errors);
            while let Some(Some(more)) = pending.next().now_or_never() {
                absorb(more, &mut candidates, &mut errors);
            }
            if !candidates.is_empty() && late_key.is_some() {
                let best_tier = candidates.iter().map(|c| model::tier(&c.lyrics)).max().unwrap_or(0);
                if best_tier >= 4 {
                    break;
                }
                if deadline.is_none() {
                    deadline = Some(Instant::now() + if best_tier >= 3 { FAST_GRACE } else { PLAIN_GRACE });
                }
            }
        }
        if candidates.is_empty() {
            if !errors.is_empty() && errors.len() == total {
                return Err(errors.join(" ; "));
            }
            return Ok((None, errors));
        }
        let result = pick(&mut candidates, title, artist);
        if let (false, Some(key)) = (pending.is_empty(), late_key) {
            // Les sources lentes finissent après la réponse : on garde leurs paroles si elles sont plus précises (au prochain affichage).
            let (me, key, early, errors_now) = (self.clone(), key.to_owned(), result.clone(), errors.clone());
            let (t, a) = (title.to_owned(), artist.to_owned());
            tokio::spawn(async move {
                let mut errors = errors_now;
                while let Some(done) = pending.next().await {
                    absorb(done, &mut candidates, &mut errors);
                }
                let fin = pick(&mut candidates, &t, &a);
                if model::tier(&fin.lyrics) > model::tier(&early.lyrics) {
                    me.store(&key, &fin, &errors).await;
                    tracing::info!("Paroles améliorées pour {a} - {t} : {} ({})", fin.source, fin.sync());
                }
            });
        }
        Ok((Some(result), errors))
    }
}

fn absorb((name, outcome): (&'static str, JobOutcome), candidates: &mut Vec<Candidate>, errors: &mut Vec<String>) {
    match outcome {
        Ok(Some(c)) => candidates.push(c),
        Ok(None) => {}
        Err(e) => errors.push(format!("{name} : {e}")),
    }
}

fn pick(candidates: &mut [Candidate], title: &str, artist: &str) -> LyricsResult {
    for c in candidates.iter_mut() {
        c.lyrics = model::without_header(&c.lyrics, title, artist);
    }
    let key = |c: &Candidate| (model::tier(&c.lyrics), c.score, source_priority(c.source));
    let mut best = &candidates[0];
    for c in candidates.iter().skip(1) {
        let (a, b) = (key(c), key(best));
        if a.0 > b.0 || (a.0 == b.0 && (a.1 > b.1 || (a.1 == b.1 && a.2 > b.2))) {
            best = c;
        }
    }
    let language = best.language.clone().or_else(|| if best.lyrics.instrumental { None } else { model::detect_language(&best.lyrics) });
    let result = LyricsResult { lyrics: best.lyrics.clone(), source: best.source.to_owned(), language };
    tracing::info!("Paroles {artist} - {title} : {} ({}, note {:.2})", best.source, result.sync(), best.score);
    result
}

async fn from_netease(netease: &Netease, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> JobOutcome {
    let songs = netease.search(&clean_title(title), &main_artist(artist)).await?;
    let want = duration.map(|d| d as f64);
    let mut scored: Vec<((f64, bool), &super::netease::NeteaseSong)> = songs
        .iter()
        .filter_map(|s| model::match_track(title, artist, album, want, &s.title, &s.artist, s.album.as_deref(), s.duration).map(|v| (v, s)))
        .collect();
    // Tri décroissant stable : à égalité, l'ordre de la source.
    scored.sort_by(|a, b| b.0.0.total_cmp(&a.0.0));
    // NetEase a souvent plusieurs éditions du même titre : l'une au mot près, l'autre à la ligne, une troisième sans paroles. On regarde
    // les trois meilleures et on garde la plus précise.
    scored.truncate(3);
    let fetched = futures_util::future::join_all(scored.iter().map(|(_, s)| async move { netease.lyrics(s.id).await.ok().flatten() })).await;
    let mut best: Option<Candidate> = None;
    for (((score, timing_ok), song), lyrics) in scored.iter().zip(fetched) {
        let Some(lyrics) = lyrics else { continue };
        let candidate = Candidate { lyrics: model::fit_timing(lyrics, *timing_ok, song.duration, want), source: "netease", score: *score, language: None };
        let better = match &best {
            None => true,
            Some(b) => (model::tier(&candidate.lyrics), candidate.score) > (model::tier(&b.lyrics), b.score),
        };
        if better {
            best = Some(candidate);
        }
    }
    Ok(best)
}

async fn from_genius(genius: &Genius, title: &str, artist: &str) -> JobOutcome {
    // Texte brut seulement : n'emporte la mise que si personne n'a mieux.
    for song in genius.search(&clean_title(title), &main_artist(artist)).await? {
        let Some((score, _)) = model::match_track(title, artist, None, None, &song.title, &song.artist, None, None) else { continue };
        if let Some(lyrics) = genius.lyrics(&song).await? {
            return Ok(Some(Candidate { lyrics, source: "genius", score, language: None }));
        }
    }
    Ok(None)
}

async fn from_musixmatch(mx: &Musixmatch, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> JobOutcome {
    let Some((meta, lyrics)) = mx.find(&clean_title(title), &main_artist(artist), album, duration).await? else { return Ok(None) };
    let want = duration.map(|d| d as f64);
    let Some((score, timing_ok)) = model::match_track(title, artist, album, want, &meta.title, &meta.artist, meta.album.as_deref(), meta.duration) else {
        tracing::debug!("Musixmatch propose {:?} - {:?} : écarté", meta.artist, meta.title);
        return Ok(None);
    };
    Ok(Some(Candidate { lyrics: model::fit_timing(lyrics, timing_ok, meta.duration, want), source: "musixmatch", score, language: meta.language }))
}
