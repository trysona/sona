//! Préparation et lecture des titres (`app/api/routers/stream.py` + `services/live_stream.py`).
//!
//! État **partagé** par `/stream`, `/prepare`, `/wrong-version`, `/diagnose` et `/health` : échecs récents,
//! verrous par titre, créneaux (un seul téléchargement / extraction / analyse à la fois), flux directs, sources
//! écartées par la vérification, comptes rendus de diagnostic. C'est pourquoi tout le groupe a basculé d'un bloc.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::{
    app::AppState,
    audio_analysis, audio_match,
    auth::ApiError,
    download, media,
    models::TrackInfo,
    preview, repo,
    resolver::{Candidate, rejection_reason, score_candidate},
    sources::{Engines, Found, ResolutionError, iter_audio_sources},
    stream_health::{StreamHealth, classify},
    vault::Vault,
    ytdlp::{DownloadError, Ytdlp},
    ytmusic::YtMusic,
};

/// Mêmes bornes que le bot : au-delà, chaque téléchargement de plus coûte plus qu'il n'a de chances d'aboutir.
const MAX_SOURCE_ATTEMPTS: usize = 4;
/// Court, pour qu'un souci passager (YouTube qui bride) ne bloque pas le morceau longtemps.
const FAILURE_TTL: Duration = Duration::from_secs(120);
/// Sans échéance lisible dans l'adresse ; sinon on la garde jusqu'à un quart d'heure de sa fin (~6 h chez YouTube).
/// Une adresse morte plus tôt est redemandée au moment de lire (voir `/stream`).
const URL_TTL: Duration = Duration::from_secs(20 * 60);
const URL_TTL_MAX: Duration = Duration::from_secs(5 * 3600);
const URL_MARGIN: u64 = 15 * 60;
/// Titres préparés d'avance en attente, au plus : au-delà, les plus anciens sont oubliés.
const MAX_AHEAD: usize = 12;
/// Temps laissé au coffre pour rendre un titre avant de partir sur YouTube.
const VAULT_HEAD_START: Duration = Duration::from_secs(8);
const MISS_TTL: Duration = Duration::from_secs(120);
const MAX_REPORTS: usize = 50;
const MAX_REPORTED_RESULTS: usize = 25;
pub const WRONG_VERSION_REASON: &str = "écartée par « Mauvaise version ? »";

pub type Key = (String, String, String, String);
type Pair = (String, String);

pub fn key(source: &str, source_id: &str, fmt: &str, quality: &str) -> Key {
    (source.into(), source_id.into(), fmt.into(), quality.into())
}

/// Échec de préparation d'un titre : code HTTP et message, mémorisés tels quels.
#[derive(Clone, Debug)]
pub struct Fail(pub StatusCode, pub String);

impl From<Fail> for ApiError {
    fn from(f: Fail) -> Self {
        ApiError::new(f.0, &f.1)
    }
}

type Locks = Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>;

/// Le verrou de ce titre. Ceux dont plus personne ne se sert sont jetés de temps en temps.
fn lock_in(locks: &Locks, k: &Key) -> Arc<tokio::sync::Mutex<()>> {
    let mut all = locks.lock().unwrap();
    if all.len() > 2_000 {
        all.retain(|_, l| Arc::strong_count(l) > 1);
    }
    all.entry(k.clone()).or_default().clone()
}

fn internal(e: impl std::fmt::Display) -> Fail {
    tracing::error!("erreur interne : {e}");
    Fail(StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne.".into())
}

/// Flux audio direct d'une source YouTube, relayé tel quel à l'app.
pub struct LiveSource {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub video_id: Option<String>,
    /// Client YouTube qui l'a trouvé.
    pub client: usize,
}

/// Durée de vie d'une adresse de flux, d'après son paramètre `expire`.
fn url_ttl(url: &str, now: u64) -> Duration {
    let expire = reqwest::Url::parse(url).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == "expire").and_then(|(_, v)| v.parse::<u64>().ok()));
    expire.map_or(URL_TTL, |e| Duration::from_secs(e.saturating_sub(now + URL_MARGIN)).min(URL_TTL_MAX))
}

/// La place des travaux lourds : un seul à la fois (petit serveur). Ce que quelqu'un attend passe devant ce qui peut attendre.
struct HeavySlot {
    slot: Semaphore,
    awaited: AtomicUsize,
}

impl HeavySlot {
    fn new() -> Self {
        HeavySlot { slot: Semaphore::new(1), awaited: AtomicUsize::new(0) }
    }

    /// Quelqu'un attend le résultat.
    async fn now(&self) -> Option<tokio::sync::SemaphorePermit<'_>> {
        struct Waiting<'a>(&'a AtomicUsize);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        self.awaited.fetch_add(1, Ordering::SeqCst);
        // Retiré du compte même si la personne passe au titre suivant pendant l'attente.
        let _waiting = Waiting(&self.awaited);
        self.slot.acquire().await.ok()
    }

    /// Personne n'attend : cède son tour (en se remettant au bout de la file) tant qu'il reste une demande pressée.
    async fn later(&self) -> Option<tokio::sync::SemaphorePermit<'_>> {
        loop {
            let permit = self.slot.acquire().await.ok()?;
            if self.awaited.load(Ordering::SeqCst) == 0 {
                return Some(permit);
            }
            drop(permit);
            tokio::task::yield_now().await;
        }
    }
}

/// Un titre ouvert puis suivi de deux autres avant ce délai est un titre passé : il n'est pas téléchargé.
const SKIPPED: Duration = Duration::from_secs(12);

/// Titre à préparer d'avance, et pour qui.
struct Ahead {
    key: Key,
    by: (i64, bool),
    /// Seul titre annoncé : il est sous le doigt, la lecture va suivre.
    hurry: bool,
}

pub struct Playback {
    pub ytdlp: Option<Arc<Ytdlp>>,
    pub ytmusic: Arc<YtMusic>,
    pub soundcloud: media::Soundcloud,
    pub health: StreamHealth,
    pub vault: Arc<Vault>,
    /// Commit déployé (7 caractères), affiché par `/health`.
    pub version: String,
    /// Cookies, pochettes : suit les redirections (le client de l'API, lui, relaie celles de Python).
    pub follow: reqwest::Client,
    /// Relais du flux direct : 20 s pour se connecter, 60 s sans octet.
    pub relay: reqwest::Client,
    failures: Mutex<HashMap<Key, (Instant, Fail)>>,
    locks: Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>,
    live: Mutex<HashMap<Key, (Instant, Option<Arc<LiveSource>>)>>,
    live_locks: Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>,
    /// Sources dont l'audio téléchargé n'était pas le morceau, depuis le démarrage.
    unfaithful: Mutex<HashMap<Pair, HashSet<String>>>,
    warming: Mutex<HashSet<Key>>,
    /// Les deux derniers titres ouverts par chaque compte.
    listening: Mutex<HashMap<i64, [Option<Key>; 2]>>,
    /// Titres à préparer d'avance, le plus pressé en tête ; `true` : quelqu'un s'en occupe déjà.
    ahead: Mutex<(std::collections::VecDeque<Ahead>, bool)>,
    reports: Mutex<Vec<(Pair, Arc<Mutex<Value>>)>>,
    download_slot: HeavySlot,
    analysis_slot: Semaphore,
    extract_slot: Semaphore,
    /// Fichier de cookies YouTube ; remplaçable depuis l'app (`/admin/youtube-cookies`).
    cookies: std::sync::RwLock<Option<std::path::PathBuf>>,
}

impl Playback {
    /// La place des travaux lourds, partagée avec les téléchargements.
    pub async fn heavy_slot(&self) -> Option<tokio::sync::SemaphorePermit<'_>> {
        self.download_slot.later().await
    }

    pub fn new(ytdlp: Option<Ytdlp>, ytmusic: YtMusic, soundcloud: media::Soundcloud, vault: Vault, version: String) -> Self {
        Playback {
            ytdlp: ytdlp.map(Arc::new),
            ytmusic: Arc::new(ytmusic),
            soundcloud,
            health: StreamHealth::default(),
            vault: Arc::new(vault),
            version,
            follow: reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("client HTTP"),
            relay: reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).build().expect("client de relais"),
            failures: Default::default(),
            locks: Default::default(),
            live: Default::default(),
            live_locks: Default::default(),
            unfaithful: Default::default(),
            warming: Default::default(),
            listening: Default::default(),
            ahead: Default::default(),
            reports: Default::default(),
            download_slot: HeavySlot::new(),
            analysis_slot: Semaphore::new(1),
            extract_slot: Semaphore::new(2),
            cookies: Default::default(),
        }
    }

    pub fn cookies(&self) -> Option<std::path::PathBuf> {
        self.cookies.read().unwrap().clone()
    }

    pub fn set_cookies(&self, path: Option<std::path::PathBuf>) {
        *self.cookies.write().unwrap() = path;
    }

    fn lock_for(&self, k: &Key) -> Arc<tokio::sync::Mutex<()>> {
        lock_in(&self.locks, k)
    }

    /// Ce compte vient d'ouvrir ce titre.
    pub fn opened(&self, user_id: i64, k: &Key) {
        let mut all = self.listening.lock().unwrap();
        let last = all.entry(user_id).or_default();
        if last[0].as_ref() != Some(k) {
            last[1] = last[0].replace(k.clone());
        }
    }

    /// Ouvert en dernier, ou juste avant : Android charge le titre suivant pendant l'écoute de celui-ci.
    pub fn still_on(&self, user_id: i64, k: &Key) -> bool {
        self.listening.lock().unwrap().get(&user_id).is_some_and(|last| last.iter().flatten().any(|l| l == k))
    }

    fn recent_failure(&self, k: &Key) -> Option<Fail> {
        self.failures.lock().unwrap().get(k).filter(|(at, _)| at.elapsed() < FAILURE_TTL).map(|(_, f)| f.clone())
    }

    /// Oublie les échecs récents (cookies renouvelés : on réessaie tout de suite).
    pub fn forget_failures(&self) {
        self.failures.lock().unwrap().clear();
    }

    pub fn forget_track_failures(&self, source: &str, source_id: &str) {
        self.failures.lock().unwrap().retain(|k, _| !(k.0 == source && k.1 == source_id));
    }

    fn drop_live_track(&self, source: &str, source_id: &str) {
        self.live.lock().unwrap().retain(|k, _| !(k.0 == source && k.1 == source_id));
    }

    /// Oublie le flux direct (ou son absence) retenu pour ce morceau, et les sources que la vérification avait écartées.
    pub fn forget_live_source(&self, source: &str, source_id: &str) {
        self.drop_live_track(source, source_id);
        self.unfaithful.lock().unwrap().remove(&(source.to_owned(), source_id.to_owned()));
    }

    #[allow(dead_code)]
    /// Une source choisie par l'admin : plus écartée par la vérification précédente, plus d'échec ni de flux mémorisés.
    pub fn allow_source(&self, source: &str, source_id: &str, video_id: &str) {
        if let Some(set) = self.unfaithful.lock().unwrap().get_mut(&(source.to_owned(), source_id.to_owned())) {
            set.remove(video_id);
        }
        self.drop_live_track(source, source_id);
        self.forget_track_failures(source, source_id);
    }

    fn live_get(&self, k: &Key) -> Option<Option<Arc<LiveSource>>> {
        self.live.lock().unwrap().get(k).filter(|(until, _)| *until > Instant::now()).map(|(_, s)| s.clone())
    }

    fn live_put(&self, k: Key, source: Option<Arc<LiveSource>>) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let ttl = source.as_ref().map_or(MISS_TTL, |s| url_ttl(&s.url, now));
        let mut live = self.live.lock().unwrap();
        // Les adresses sont gardées des heures : on jette les périmées au passage.
        live.retain(|_, (until, _)| *until > Instant::now());
        live.insert(k, (Instant::now() + ttl, source));
    }

    pub fn live_drop(&self, k: &Key) {
        self.live.lock().unwrap().remove(k);
    }

    pub fn last_report(&self, source: &str, source_id: &str) -> Option<Value> {
        let reports = self.reports.lock().unwrap();
        reports.iter().find(|(p, _)| p.0 == source && p.1 == source_id).map(|(_, r)| r.lock().unwrap().clone())
    }

    fn start_report(&self, source: &str, source_id: &str, track: Option<&TrackInfo>) -> Arc<Mutex<Value>> {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let report = Arc::new(Mutex::new(json!({
            "at": at,
            "track": track.map(|t| json!({"title": t.title, "artist": t.artist, "album": t.album, "duration_seconds": t.duration_seconds, "preview": t.preview_url.as_deref().is_some_and(|p| !p.is_empty())})),
            "tried": [],
            "found": [],
            "excluded": 0,
            "result": null,
        })));
        let mut reports = self.reports.lock().unwrap();
        let pair = (source.to_owned(), source_id.to_owned());
        reports.retain(|(p, _)| *p != pair);
        reports.push((pair, report.clone()));
        while reports.len() > MAX_REPORTS {
            reports.remove(0);
        }
        report
    }
}

fn set(report: &Mutex<Value>, field: &str, value: Value) {
    report.lock().unwrap()[field] = value;
}

fn describe(c: &Candidate) -> Value {
    json!({"id": c.video_id, "platform": c.platform, "title": c.title, "artist": c.artist, "duration_seconds": c.duration_seconds})
}

/// `round(x, 2)` de Python : arrondi exact de la valeur binaire.
fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

/// Résultats des recherches, du plus au moins ressemblant, avec la raison d'un éventuel rejet.
fn found_summary(track: &TrackInfo, found: &[Candidate], excluded: &HashSet<String>) -> Value {
    let mut scored: Vec<(f64, &Candidate)> = found.iter().map(|c| (score_candidate(track, c), c)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    Value::Array(
        scored
            .into_iter()
            .take(MAX_REPORTED_RESULTS)
            .map(|(score, c)| {
                let mut d = describe(c);
                d["score"] = json!(round2(score));
                d["rejected"] = if excluded.contains(&c.video_id) { json!(WRONG_VERSION_REASON) } else { json!(rejection_reason(track, c)) };
                d
            })
            .collect(),
    )
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        _ => "application/octet-stream",
    }
}

fn persistent_path(s: &AppState, source: &str, source_id: &str, fmt: &str, quality: &str, suffix: &str) -> PathBuf {
    let safe: String = source_id.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    let safe = if safe.is_empty() { "track".to_owned() } else { safe };
    s.settings.stream_cache_dir.join(format!("{source}_{safe}_{quality}_{fmt}{suffix}"))
}

/// Message affiché dans l'app : la vraie cause, pas juste « impossible » (sans elle, on ne sait pas quoi réparer).
fn download_failure(e: &DownloadError) -> String {
    if e.bot_wall {
        return "YouTube bloque le serveur (vérification anti-robot) : renouvelle le fichier de cookies YouTube du serveur.".into();
    }
    let cause = e.cause.as_deref().unwrap_or(&e.message).replace("ERROR: ", "");
    let first: String = cause.trim().lines().next().unwrap_or("").chars().take(200).collect();
    format!("Téléchargement audio impossible : {first}")
}

/// Fiche du titre chez sa source ; si elle ne le retrouve plus (titre retiré, autre pays…), celle enregistrée
/// avec la playlist ou les écoutes.
pub async fn track_for(s: &AppState, source: &str, source_id: &str) -> Result<TrackInfo, String> {
    let pb = &s.playback;
    let fetched: Result<TrackInfo, String> = match source {
        "youtube" => match &pb.ytdlp {
            Some(y) => media::youtube_video_info(y, source_id).await.map_err(|e| e.to_string()),
            None => Err("yt-dlp introuvable".into()),
        },
        "soundcloud" => pb.soundcloud.track(source_id).await.map_err(|e| e.to_string()),
        other => match crate::routes::catalog_src(s, other) {
            Some(v) => crate::routes::catalog_track(s, v, source_id).await.map_err(|e| e.1.as_str().unwrap_or("").to_owned()),
            None => Err(format!("Source inconnue : {other}")),
        },
    };
    match fetched {
        Ok(t) => Ok(t),
        Err(message) => match repo::known_track(&s.db, source, source_id).await {
            Ok(Some(known)) => {
                tracing::info!("{source}:{source_id} introuvable chez la source : fiche enregistrée utilisée");
                Ok(known)
            }
            _ => Err(message),
        },
    }
}

async fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(from, to).await?;
    tokio::fs::remove_file(from).await
}

/// Reproduit `deliver_track_audio` du bot, sans Telegram : télécharge, vérifie l'audio contre l'extrait officiel,
/// et rend un fichier persistant. Chaque tentative est consignée (voir `last_report`).
async fn resolve_and_download(s: &AppState, source: &str, source_id: &str, quality: &str, fmt: &str) -> Result<PathBuf, Fail> {
    let pb = &s.playback;
    let track = match track_for(s, source, source_id).await {
        Ok(t) => t,
        Err(message) => {
            let report = pb.start_report(source, source_id, None);
            let detail = format!("Morceau introuvable : {message}");
            set(&report, "result", json!(detail));
            return Err(Fail(StatusCode::BAD_GATEWAY, detail));
        }
    };
    let track = preview::complete_preview(&s.deezer, track).await;
    let report = pb.start_report(source, source_id, Some(&track));
    let excluded = repo::rejected_sources(&s.db, source, source_id).await.map_err(internal)?;
    set(&report, "excluded", json!(excluded.len()));
    let found: Found = Default::default();
    let result = download_first_faithful(s, source, source_id, quality, fmt, &track, &report, &found, &excluded).await;
    set(&report, "found", found_summary(&track, &found.lock().unwrap(), &excluded));
    set(&report, "result", json!(match &result { Ok(_) => "ok", Err(f) => f.1.as_str() }));
    result
}

#[allow(clippy::too_many_arguments)]
async fn download_first_faithful(s: &AppState, source: &str, source_id: &str, quality: &str, fmt: &str, track: &TrackInfo, report: &Mutex<Value>, found: &Found, excluded: &HashSet<String>) -> Result<PathBuf, Fail> {
    let pb = &s.playback;
    let Some(ytdlp) = pb.ytdlp.clone() else { return Err(Fail(StatusCode::BAD_GATEWAY, "Résolution de la source audio impossible.".into())) };
    // Source déjà trouvée (lecture directe précédente) : essayée d'abord, sans nouvelle recherche. Toujours vérifiée.
    let preferred = repo::stream_source_get(&s.db, source, source_id).await.map_err(internal)?;
    let cookies = s.playback.cookies();
    let engines = Engines { ytmusic: pb.ytmusic.clone(), ytdlp: ytdlp.clone(), cookies: cookies.clone() };
    let stream = iter_audio_sources(&engines, track.clone(), excluded.clone(), preferred.clone(), found.clone());
    tokio::pin!(stream);

    let mut attempts = 0;
    // YouTube en panne : on ne s'acharne pas sur ses autres vidéos, mais on essaie encore les autres sources.
    let mut youtube_failure: Option<String> = None;
    while let Some(item) = stream.next().await {
        let candidate = match item {
            Ok(c) => c,
            Err(ResolutionError(_)) => return Err(Fail(StatusCode::BAD_GATEWAY, "Résolution de la source audio impossible.".into())),
        };
        let index = {
            let mut r = report.lock().unwrap();
            let tried = r["tried"].as_array_mut().expect("tried");
            tried.push(describe(&candidate));
            tried.len() - 1
        };
        let outcome = |text: String| report.lock().unwrap()["tried"][index]["outcome"] = json!(text);
        if youtube_failure.is_some() && candidate.platform == "youtube" {
            outcome("sautée : YouTube indisponible".into());
            continue;
        }
        attempts += 1;
        let path = match download::download_and_tag(&ytdlp, &pb.follow, &s.settings.downloads_dir, &s.settings.ffmpeg_path, cookies.as_deref(), &candidate.source_url(), track, quality, fmt).await {
            Ok(p) => p,
            Err(e) => {
                let failure = download_failure(&e);
                outcome(format!("téléchargement impossible : {}", failure.strip_prefix("Téléchargement audio impossible : ").unwrap_or(&failure)));
                if e.bot_wall {
                    tracing::warn!("Mur anti-bot YouTube sur toutes les tentatives (cookies à renouveler)");
                }
                // La source mémorisée a pu disparaître (vidéo retirée) : cela ne dit rien de YouTube.
                if candidate.platform == "youtube" && preferred.as_deref() != Some(candidate.video_id.as_str()) {
                    pb.health.record(false, Some(classify(e.cause.as_deref().unwrap_or(&e.message), e.bot_wall)));
                    youtube_failure = Some(failure);
                    tracing::info!("YouTube indisponible pour {} — {}, essai des autres sources", track.artist, track.title);
                    continue;
                }
                tracing::info!("Source {} inutilisable : {}", candidate.video_id, e.cause.as_deref().unwrap_or(&e.message));
                if attempts >= MAX_SOURCE_ATTEMPTS {
                    break;
                }
                continue;
            }
        };

        let verdict = audio_match::verify_recording(track, &path, &s.settings.ffmpeg_path).await;
        let reason = || verdict.reason.clone().unwrap_or_else(|| format!("écart d'empreinte {:.3}", verdict.error.unwrap_or(0.0)));
        outcome(if verdict.rejected() {
            format!("écartée : {}", reason())
        } else if let Some(error) = verdict.error {
            format!("retenue (écart d'empreinte {error:.3})")
        } else {
            format!("retenue sans comparaison ({})", verdict.reason.as_deref().unwrap_or(""))
        });
        if !verdict.rejected() {
            let suffix = path.extension().and_then(|e| e.to_str()).map_or(String::new(), |e| format!(".{e}"));
            let dest = persistent_path(s, source, source_id, fmt, quality, &suffix);
            if let Some(dir) = dest.parent() {
                tokio::fs::create_dir_all(dir).await.map_err(internal)?;
            }
            move_file(&path, &dest).await.map_err(internal)?;
            download::cleanup_download(&path); // nettoie le dossier de travail temporaire restant
            repo::stream_cache_set(&s.db, source, source_id, fmt, quality, &dest.to_string_lossy(), content_type(&dest)).await.map_err(internal)?;
            repo::stream_source_set(&s.db, source, source_id, &candidate.video_id).await.map_err(internal)?;
            pb.health.record(true, None);
            return Ok(dest);
        }

        tracing::info!("Audio {} écarté pour {} — {} : {}", candidate.video_id, track.artist, track.title, reason());
        download::cleanup_download(&path);
        pb.unfaithful.lock().unwrap().entry((source.to_owned(), source_id.to_owned())).or_default().insert(candidate.video_id.clone());
        pb.drop_live_track(source, source_id);
        if preferred.as_deref() == Some(candidate.video_id.as_str()) {
            repo::stream_source_forget(&s.db, source, source_id, &candidate.video_id).await.map_err(internal)?;
        }
        if attempts >= MAX_SOURCE_ATTEMPTS {
            break;
        }
    }

    if let Some(failure) = youtube_failure {
        return Err(Fail(StatusCode::BAD_GATEWAY, failure));
    }
    if attempts == 0 {
        if found.lock().unwrap().iter().any(|c| excluded.contains(&c.video_id) && rejection_reason(track, c).is_none()) {
            return Err(Fail(StatusCode::NOT_FOUND, "Les seules versions trouvées ont été écartées avec « Mauvaise version ? ».".into()));
        }
        return Err(Fail(StatusCode::NOT_FOUND, "Aucune source audio trouvée pour ce morceau.".into()));
    }
    Err(Fail(StatusCode::NOT_FOUND, "Aucune version fidèle de ce morceau n'a été trouvée.".into()))
}

/// Supprime les fichiers les moins récemment utilisés jusqu'à repasser sous `max_bytes` (un fichier servi voit sa
/// date rafraîchie). Un fichier supprimé est simplement retéléchargé s'il est redemandé.
pub fn prune_cache(directory: &Path, max_bytes: u64, keep: Option<&Path>) -> usize {
    let Ok(entries) = std::fs::read_dir(directory) else { return 0 };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            Some((e.path(), meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH)))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.2);
    let mut removed = 0;
    for (path, size, _) in files {
        if total <= max_bytes {
            break;
        }
        if keep == Some(path.as_path()) || std::fs::remove_file(&path).is_err() {
            continue;
        }
        total -= size;
        removed += 1;
    }
    if removed > 0 {
        tracing::info!("Cache audio : {removed} ancien(s) fichier(s) supprimé(s)");
    }
    removed
}

pub async fn cached_file(s: &AppState, source: &str, source_id: &str, fmt: &str, quality: &str) -> Result<Option<(String, String)>, Fail> {
    let Some((path, ctype)) = repo::stream_cache_get(&s.db, source, source_id, fmt, quality).await.map_err(internal)? else { return Ok(None) };
    if tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file()) {
        return Ok(Some((path, ctype)));
    }
    tracing::warn!("Fichier en cache manquant sur disque, retéléchargement : {path}");
    Ok(None)
}

fn max_cache_bytes(s: &AppState) -> u64 {
    s.settings.stream_cache_max_mb * 1024 * 1024
}

/// Chemin et type du fichier audio prêt à servir : depuis le cache, ou après téléchargement + vérification
/// (un seul à la fois par morceau).
/// `by` : (compte, admin) qui demande ; un compte ne déclenche que 40 téléchargements par tranche de 10 minutes.
pub async fn ensure_file(s: &AppState, source: &str, source_id: &str, quality: &str, fmt: &str, by: (i64, bool)) -> Result<(String, String), Fail> {
    make_file(s, source, source_id, quality, fmt, by, None).await
}

/// `slot` : la place déjà obtenue par un travail d'arrière-plan. Il la prend avant le verrou du titre, pour ne pas le garder
/// pendant toute la file ; si ce titre est déjà en préparation, il n'a plus rien à faire.
async fn make_file(s: &AppState, source: &str, source_id: &str, quality: &str, fmt: &str, by: (i64, bool), slot: Option<tokio::sync::SemaphorePermit<'_>>) -> Result<(String, String), Fail> {
    let pb = &s.playback;
    if let Some(c) = cached_file(s, source, source_id, fmt, quality).await? {
        return Ok(c);
    }
    let k = key(source, source_id, fmt, quality);
    // Une panne de YouTube ne concerne pas un titre qu'on a en réserve dans le coffre.
    if let Some(f) = pb.recent_failure(&k) {
        if !pb.vault.has(source, source_id, fmt, quality).await {
            return Err(f);
        }
    }
    let lock = pb.lock_for(&k);
    let _guard = if slot.is_none() {
        lock.lock().await
    } else {
        lock.try_lock().map_err(|_| Fail(StatusCode::CONFLICT, "déjà en préparation".into()))?
    };
    // Une requête concurrente a peut-être fini (ou échoué) pendant qu'on attendait le verrou.
    if let Some(c) = cached_file(s, source, source_id, fmt, quality).await? {
        return Ok(c);
    }
    // Effacé du disque mais gardé dans le coffre Drivecord : on le retrouve là (bien plus vite, sans YouTube).
    if let Some((path, ctype)) = pb.vault.restore(source, source_id, fmt, quality, |suffix| persistent_path(s, source, source_id, fmt, quality, suffix)).await {
        repo::stream_cache_set(&s.db, source, source_id, fmt, quality, &path.to_string_lossy(), &ctype).await.map_err(internal)?;
        prune_cache(&s.settings.stream_cache_dir, max_cache_bytes(s), Some(&path));
        pb.failures.lock().unwrap().remove(&k);
        spawn_analysis(s, source, source_id, path.clone());
        return Ok((path.to_string_lossy().into_owned(), ctype));
    }
    if let Some(f) = pb.recent_failure(&k) {
        return Err(f);
    }
    crate::limits::download(by.0, by.1).map_err(|m| Fail(StatusCode::TOO_MANY_REQUESTS, m.to_owned()))?;
    let result = {
        let _slot = match slot {
            Some(slot) => Some(slot),
            None => pb.download_slot.now().await,
        };
        resolve_and_download(s, source, source_id, quality, fmt).await
    };
    let dest = match result {
        Ok(d) => d,
        Err(f) => {
            let mut failures = pb.failures.lock().unwrap();
            failures.retain(|_, (at, _)| at.elapsed() < FAILURE_TTL);
            failures.insert(k, (Instant::now(), f.clone()));
            return Err(f);
        }
    };
    prune_cache(&s.settings.stream_cache_dir, max_cache_bytes(s), Some(&dest));
    pb.failures.lock().unwrap().remove(&k);
    // Analyse pour l'AutoMix, puis copie de secours dans le coffre Drivecord : en arrière-plan (la lecture n'attend pas).
    spawn_analysis(s, source, source_id, dest.clone());
    let ctype = content_type(&dest);
    pb.vault.spawn_upload(source, source_id, fmt, quality, dest.clone(), ctype.to_owned());
    Ok((dest.to_string_lossy().into_owned(), ctype.to_owned()))
}

pub fn spawn_analysis(s: &AppState, source: &str, source_id: &str, path: PathBuf) {
    let (s, source, source_id) = (s.clone(), source.to_owned(), source_id.to_owned());
    tokio::spawn(async move {
        let result = {
            let _slot = s.playback.analysis_slot.acquire().await;
            if let Ok(Some(known)) = repo::analysis_get(&s.db, &source, &source_id).await {
                if known.version.unwrap_or(1) >= audio_analysis::VERSION {
                    return;
                }
            }
            audio_analysis::analyze(&path, &s.settings.ffmpeg_path).await
        };
        if let Some(mut row) = result {
            row.version = Some(audio_analysis::VERSION);
            if let Err(e) = repo::analysis_set(&s.db, &source, &source_id, &row).await {
                tracing::warn!("Analyse de {source}:{source_id} non enregistrée : {e}");
            }
        }
    });
}

/// Flux direct de la source la plus probable (la même que le chemin complet essaie en premier), ou `None` pour se
/// rabattre sur le chemin complet. `preferred` : source déjà connue (pas de recherche du tout).
async fn live_resolve(s: &AppState, track: &TrackInfo, excluded: HashSet<String>, preferred: Option<String>, hurry: bool) -> Result<Option<LiveSource>, String> {
    let pb = &s.playback;
    let Some(ytdlp) = pb.ytdlp.clone() else { return Ok(None) };
    let cookies = s.playback.cookies();
    let started = Instant::now();
    let engines = Engines { ytmusic: pb.ytmusic.clone(), ytdlp: ytdlp.clone(), cookies: cookies.clone() };
    let stream = iter_audio_sources(&engines, track.clone(), excluded, preferred.clone(), Default::default());
    tokio::pin!(stream);
    // Seule la première source compte : le chemin complet essaie la même en premier.
    if let Some(item) = stream.next().await {
        let candidate = item.map_err(|e| e.0.to_owned())?;
        if candidate.platform != "youtube" {
            return Ok(None);
        }
        // Deux extractions à la fois au plus : chacune peut lancer un moteur JavaScript (plusieurs dizaines de Mo). Les titres
        // préparés d'avance passent un par un (`prepare_ahead`) : il reste toujours une place pour celui qu'on attend.
        let live = {
            let _slot = pb.extract_slot.acquire().await;
            ytdlp.live_stream(&candidate.source_url(), cookies.as_deref(), hurry).await
        };
        tracing::info!(
            "Flux direct {} pour {} — {} en {:.1} s{}",
            if live.is_some() { "prêt" } else { "introuvable" },
            track.artist,
            track.title,
            started.elapsed().as_secs_f64(),
            if preferred.as_deref() == Some(candidate.video_id.as_str()) { " (source connue)" } else { "" }
        );
        return Ok(live.map(|l| LiveSource { url: l.url, headers: l.headers, video_id: Some(candidate.video_id), client: l.client }));
    }
    Ok(None)
}

/// `hurry` : quelqu'un attend le son (sinon, préparation d'avance).
pub async fn live_source(s: &AppState, source: &str, source_id: &str, k: &Key, hurry: bool) -> Option<Arc<LiveSource>> {
    let pb = &s.playback;
    if let Some(cached) = pb.live_get(k) {
        return cached;
    }
    let lock = lock_in(&pb.live_locks, k);
    let _guard = lock.lock().await;
    if let Some(cached) = pb.live_get(k) {
        return cached;
    }
    let found: Result<Option<LiveSource>, String> = async {
        let mut excluded = repo::rejected_sources(&s.db, source, source_id).await.map_err(|e| e.to_string())?;
        if let Some(bad) = pb.unfaithful.lock().unwrap().get(&(source.to_owned(), source_id.to_owned())) {
            excluded.extend(bad.iter().cloned());
        }
        let preferred = repo::stream_source_get(&s.db, source, source_id).await.map_err(|e| e.to_string())?;
        // Source déjà connue : la fiche du titre ne servirait qu'au journal, on ne l'attend pas si la nôtre suffit.
        let known = match &preferred {
            Some(p) if !excluded.contains(p) => repo::known_track(&s.db, source, source_id).await.ok().flatten(),
            _ => None,
        };
        let track = match known {
            Some(t) => t,
            None => track_for(s, source, source_id).await?,
        };
        let found = live_resolve(s, &track, excluded, preferred, hurry).await?;
        if let Some(id) = found.as_ref().and_then(|f| f.video_id.as_deref()).filter(|i| !i.is_empty()) {
            repo::stream_source_set(&s.db, source, source_id, id).await.map_err(|e| e.to_string())?;
        }
        Ok(found)
    }
    .await;
    // En cas d'échec, le chemin complet prend le relais, avec son propre message.
    let found = found.unwrap_or_else(|e| {
        tracing::info!("Flux direct indisponible pour {source}:{source_id} : {e}");
        None
    });
    let found = found.map(Arc::new);
    pb.live_put(k.clone(), found.clone());
    found
}

/// Titre gardé dans le coffre Drivecord : il en revient d'ordinaire en une ou deux secondes, bien avant une extraction YouTube.
/// `None` : pas dans le coffre, ou il tarde (il continue en arrière-plan).
pub async fn from_vault(s: &AppState, source: &str, source_id: &str, quality: &str, fmt: &str, by: (i64, bool)) -> Option<(String, String)> {
    if s.playback.live_get(&key(source, source_id, fmt, quality)).flatten().is_some() || !s.playback.vault.has(source, source_id, fmt, quality).await {
        return None;
    }
    let (s, source, source_id, quality, fmt) = (s.clone(), source.to_owned(), source_id.to_owned(), quality.to_owned(), fmt.to_owned());
    let restoring = tokio::spawn(async move { ensure_file(&s, &source, &source_id, &quality, &fmt, by).await.ok() });
    tokio::time::timeout(VAULT_HEAD_START, restoring).await.ok()?.ok()?
}

/// Prépare des titres d'avance, le premier d'abord, un seul à la fois : adresse du flux direct (ou fichier du coffre), sans rien
/// télécharger de YouTube. La demande la plus récente passe devant : c'est ce que la personne a sous les yeux.
pub fn prepare_ahead(s: &AppState, keys: Vec<Key>, by: (i64, bool)) {
    let hurry = keys.len() == 1;
    {
        let mut ahead = s.playback.ahead.lock().unwrap();
        ahead.0.retain(|a| !keys.contains(&a.key));
        for key in keys.into_iter().rev() {
            ahead.0.push_front(Ahead { key, by, hurry });
        }
        ahead.0.truncate(MAX_AHEAD);
        if ahead.1 || ahead.0.is_empty() {
            return;
        }
        ahead.1 = true;
    }
    let s = s.clone();
    tokio::spawn(async move {
        loop {
            let Ahead { key: k, by, hurry } = {
                let mut ahead = s.playback.ahead.lock().unwrap();
                match ahead.0.pop_front() {
                    Some(next) => next,
                    None => {
                        ahead.1 = false;
                        return;
                    }
                }
            };
            // Une panique ne doit pas arrêter la file pour de bon.
            let (state, key) = (s.clone(), k.clone());
            if tokio::spawn(async move { ready_one(&state, &key, by, hurry).await }).await.is_err() {
                tracing::warn!("Préparation d'avance de {}:{} interrompue", k.0, k.1);
            }
        }
    });
}

async fn ready_one(s: &AppState, k: &Key, by: (i64, bool), hurry: bool) {
    let (source, source_id, fmt, quality) = (&k.0, &k.1, &k.2, &k.3);
    if source == "exclusive" {
        let _ = crate::routes::exclusive_ahead(s, source_id, quality).await;
        return;
    }
    if !matches!(cached_file(s, source, source_id, fmt, quality).await, Ok(None)) || from_vault(s, source, source_id, quality, fmt, by).await.is_some() {
        return;
    }
    live_source(s, source, source_id, k, hurry).await;
}

/// Télécharge et vérifie le fichier en arrière-plan pendant la lecture directe : les écoutes suivantes partent du cache. Rien pour
/// un titre passé au bout de quelques secondes : une personne qui zappe n'occupe pas le serveur.
pub fn warm(s: &AppState, source: &str, source_id: &str, quality: &str, fmt: &str, by: (i64, bool)) {
    let k = key(source, source_id, fmt, quality);
    if !s.playback.warming.lock().unwrap().insert(k.clone()) {
        return;
    }
    let (s, source, source_id, quality, fmt) = (s.clone(), source.to_owned(), source_id.to_owned(), quality.to_owned(), fmt.to_owned());
    tokio::spawn(async move {
        tokio::time::sleep(SKIPPED).await;
        if s.playback.still_on(by.0, &k) {
            let slot = s.playback.download_slot.later().await;
            if let Err(f) = make_file(&s, &source, &source_id, &quality, &fmt, by, slot).await {
                tracing::info!("Mise en cache de {source}:{source_id} après lecture directe impossible : {}", f.1);
            }
        }
        s.playback.warming.lock().unwrap().remove(&k);
    });
}

/// « Mauvaise version ? » : la source servie pour ce morceau est écartée pour de bon, son fichier en cache
/// supprimé, et la prochaine lecture en cherche une autre. Renvoie l'identifiant écarté.
pub async fn wrong_version(s: &AppState, source: &str, source_id: &str) -> Result<Option<String>, Fail> {
    let pb = &s.playback;
    let video_id = repo::stream_source_get(&s.db, source, source_id).await.map_err(internal)?;
    if let Some(v) = &video_id {
        repo::reject_source(&s.db, source, source_id, v).await.map_err(internal)?;
    }
    // Fichier mis en cache avant qu'on note les sources : pas d'identifiant à écarter, mais le supprimer suffit souvent.
    repo::analysis_delete(&s.db, source, source_id).await.map_err(internal)?;
    // La copie du coffre est la mauvaise version, elle aussi.
    pb.vault.forget(source, source_id).await;
    for path in repo::stream_cache_delete(&s.db, source, source_id).await.map_err(internal)? {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::info!("Fichier {path} impossible à supprimer : {e}");
            }
        }
    }
    pb.drop_live_track(source, source_id);
    s.karaoke.forget(&s.settings, source, source_id);
    pb.forget_track_failures(source, source_id);
    tracing::info!("Source {video_id:?} écartée pour {source}:{source_id} (mauvaise version signalée)");
    Ok(video_id)
}

/// Message Telegram aux admins du bot (au mieux, jamais bloquant).
pub async fn notify_admins(s: &AppState, text: &str) {
    let Some(token) = s.settings.bot_token.clone() else {
        tracing::warn!("Alerte non envoyée (pas de bot Telegram) : {}", text.lines().next().unwrap_or(""));
        return;
    };
    let result: Result<(), String> = async {
        for chat_id in repo::list_admins(&s.db).await.map_err(|e| e.to_string())? {
            s.http
                .post(format!("{}/bot{token}/sendMessage", s.settings.telegram_base))
                .form(&[("chat_id", chat_id.to_string()), ("text", text.to_owned())])
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::info!("Alerte Telegram impossible : {e}");
    }
}

/// Surveille la santé de la lecture : les admins sont prévenus d'une panne (et de son retour), avec quoi faire.
pub async fn watch_streaming(s: AppState) {
    let mut previous = "ok".to_owned();
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let current = s.playback.health.status();
        let message = crate::stream_health::alert_for(&previous, &current);
        previous = current.state.to_owned();
        if let Some(text) = message {
            tracing::warn!("Santé de la lecture : {}", text.lines().next().unwrap_or(""));
            notify_admins(&s, &text).await;
            if current.cause.as_deref() == Some("cookies") {
                crate::youtube_session::schedule_check(&s, "panne de lecture");
            }
        }
    }
}

/// Commit en cours (7 premiers caractères), ou « inconnue ».
pub fn server_version(root: &Path) -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .current_dir(root)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "inconnue".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_d_echec_comme_python() {
        let e = |message: &str, cause: Option<&str>, bot_wall| DownloadError { message: message.into(), bot_wall, cause: cause.map(Into::into) };
        assert_eq!(download_failure(&e("x", None, true)), "YouTube bloque le serveur (vérification anti-robot) : renouvelle le fichier de cookies YouTube du serveur.");
        assert_eq!(download_failure(&e("Téléchargement audio impossible.", Some("ERROR: [youtube] abc: Video unavailable\nsuite"), false)), "Téléchargement audio impossible : [youtube] abc: Video unavailable");
        assert_eq!(download_failure(&e("Fichier audio introuvable après téléchargement.", None, false)), "Téléchargement audio impossible : Fichier audio introuvable après téléchargement.");
        assert_eq!(download_failure(&e("m", Some(&"é".repeat(300)), false)).chars().count(), "Téléchargement audio impossible : ".chars().count() + 200);
    }

    /// Une longue file de téléchargements d'arrière-plan ne fait pas attendre quelqu'un.
    #[tokio::test]
    async fn ce_qu_on_attend_passe_devant() {
        let slot = Arc::new(HeavySlot::new());
        let order = Arc::new(Mutex::new(Vec::new()));
        let first = slot.now().await;
        let mut tasks = Vec::new();
        for i in 0..20 {
            let (slot, order) = (slot.clone(), order.clone());
            tasks.push(tokio::spawn(async move {
                let _p = slot.later().await;
                order.lock().unwrap().push(i);
            }));
        }
        tokio::task::yield_now().await;
        // Une demande pressée abandonnée (titre passé) ne bloque pas la suite.
        assert!(tokio::time::timeout(Duration::from_millis(20), slot.now()).await.is_err());
        let (s, o) = (slot.clone(), order.clone());
        let awaited = tokio::spawn(async move {
            let _p = s.now().await;
            o.lock().unwrap().push(100);
        });
        tokio::task::yield_now().await;
        drop(first);
        awaited.await.unwrap();
        for t in tasks {
            tokio::time::timeout(Duration::from_secs(5), t).await.unwrap().unwrap();
        }
        let order = order.lock().unwrap();
        assert_eq!((order[0], order.len()), (100, 21));
    }

    #[test]
    fn nettoyage_du_cache_comme_python() {
        let dir = tempfile::tempdir().unwrap();
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            let p = dir.path().join(name);
            std::fs::write(&p, vec![0u8; 100]).unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000 + i as u64)).unwrap();
        }
        // 300 octets, plafond 150, « a » protégé : b part (le plus ancien non protégé), puis c ; a reste.
        assert_eq!(prune_cache(dir.path(), 150, Some(&dir.path().join("a"))), 2);
        assert!(dir.path().join("a").exists() && !dir.path().join("b").exists() && !dir.path().join("c").exists());
        assert_eq!(prune_cache(&dir.path().join("absent"), 0, None), 0);
    }

    #[test]
    fn duree_de_vie_d_une_adresse() {
        let ttl = |u: &str| url_ttl(u, 1_000_000).as_secs();
        assert_eq!(ttl("https://x/videoplayback?expire=1010000&id=a"), 10_000 - URL_MARGIN);
        assert_eq!(ttl("https://x/videoplayback?expire=1900000"), URL_TTL_MAX.as_secs());
        assert_eq!(ttl("https://x/videoplayback?expire=1000100"), 0); // presque finie : pas gardée
        assert_eq!(ttl("https://x/videoplayback"), URL_TTL.as_secs());
    }

    #[test]
    fn arrondi_a_deux_decimales() {
        assert_eq!(round2(0.125), 0.12); // exact binaire : 0.125 → pair
        assert_eq!(round2(2.675), 2.67); // 2.675 vaut 2.67499999… en binaire
    }
}

