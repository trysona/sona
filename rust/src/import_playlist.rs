//! Import d'une playlist (`app/services/playlist_import.py`) : lecture à la source (ici Deezer ; les autres plateformes
//! restent chez Python, qui reçoit ces imports), rapprochement titre par titre avec Deezer, rapport, corrections.
//!
//! L'import tourne en tâche de fond : la playlist est créée tout de suite (« import en cours »), l'app suit l'avancement,
//! les morceaux arrivent d'un bloc à la fin, dans l'ordre d'origine. Seul l'état en base est partagé avec Python.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use chrono::Utc;
use regex::Regex;
use tokio::{sync::Semaphore, time::Instant};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    app::AppState,
    deezer::DeezerError,
    models::TrackInfo,
    repo::{self, ImportItem, Val},
};

/// Deezer tolère 50 requêtes par 5 s et par adresse IP : on reste en dessous, le serveur sert aussi l'app pendant ce temps.
const DEEZER_REQUESTS_PER_SECOND: f64 = 7.0;
const MATCH_CONCURRENCY: usize = 3;
const DURATION_TOLERANCE_SECONDS: i64 = 8;
/// En dessous, même enregistrement sans hésiter ; au-delà (jusqu'à la tolérance), « incertain ».
const SURE_DURATION_GAP: i64 = 3;

/// Erreur à montrer telle quelle dans l'app.
#[derive(Debug)]
pub struct ImportError(pub String);

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Playlist lue sur une autre plateforme, à importer.
pub struct ExternalPlaylist {
    pub name: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub tracks: Vec<TrackInfo>,
    pub note: Option<String>,
}

#[derive(Clone)]
pub struct PlaylistLink {
    pub source: &'static str,
    pub reference: String,
    pub url: String,
    /// `playlist`, ou `likes` (SoundCloud).
    pub kind: String,
}

fn source_label(source: &str) -> &str {
    match source {
        "deezer" => "Deezer",
        "spotify" => "Spotify",
        "apple" => "Apple Music",
        "youtube" => "YouTube",
        "soundcloud" => "SoundCloud",
        "appareil" => "l'iPhone",
        other => other,
    }
}

// ── Rapprochement avec Deezer ────────────────────────────────────────────────

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[].*?[)\]]").unwrap());
static AFTER_DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[-–—]\s.*$").unwrap());
static FEAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:feat|ft)\.?\s.*$").unwrap());
static ARTIST_SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i),|&| x | et | feat\.? | ft\.? ").unwrap());
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(live|remix|rmx|acoustic|acoustique|unplugged|instrumental|karaoke|cover|sped\s*up|slowed|nightcore|extended|a\s*cappella|acapella|demo)\b").unwrap()
});
static TITLE_PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[].*?[)\]]").unwrap());

/// Forme comparable : sans casse, accents, ponctuation, ni mentions entre parenthèses ou après un tiret.
fn key(text: &str) -> String {
    let t = text.to_lowercase();
    let t = BRACKETS.replace_all(&t, " ");
    let t = AFTER_DASH.replace_all(&t, " ");
    let t = FEAT.replace_all(&t, " ");
    t.nfkd().filter(|c| c.is_alphanumeric() && !is_combining_mark(*c)).collect()
}

fn first_artist(artist: &str) -> String {
    match ARTIST_SPLIT.find(artist) {
        Some(m) => artist[..m.start()].trim().to_owned(),
        None => artist.trim().to_owned(),
    }
}

/// Mentions d'une autre version (« - Live », « (Remix) ») : `key` ne les garde pas, on les compare à part.
fn versions(title: &str) -> HashSet<String> {
    VERSION.captures_iter(title).map(|c| c[1].to_lowercase().split_whitespace().collect::<String>()).collect()
}

fn is_same_track(wanted: &TrackInfo, candidate: &TrackInfo) -> bool {
    let (wanted_title, found_title) = (key(&wanted.title), key(&candidate.title));
    if wanted_title.is_empty() || found_title.is_empty() {
        return false;
    }
    if !(wanted_title == found_title || wanted_title.starts_with(&found_title) || found_title.starts_with(&wanted_title)) {
        return false;
    }
    if versions(&wanted.title) != versions(&candidate.title) {
        return false;
    }
    let wanted_artist = key(&first_artist(&wanted.artist));
    let found_artist = key(&candidate.artist);
    if !wanted_artist.is_empty() && !found_artist.is_empty() && !found_artist.contains(&wanted_artist) && !key(&wanted.artist).contains(&found_artist) {
        return false;
    }
    match (wanted.duration_seconds.filter(|d| *d != 0), candidate.duration_seconds.filter(|d| *d != 0)) {
        (Some(a), Some(b)) => (a - b).abs() <= DURATION_TOLERANCE_SECONDS,
        _ => true,
    }
}

/// `found` ou `uncertain` (avec la raison) pour un équivalent retenu.
fn match_quality(wanted: &TrackInfo, candidate: &TrackInfo) -> (&'static str, Option<String>) {
    if let (Some(a), Some(b)) = (wanted.isrc.as_deref().filter(|i| !i.is_empty()), candidate.isrc.as_deref().filter(|i| !i.is_empty())) {
        if a.to_uppercase() == b.to_uppercase() {
            return ("found", None);
        }
    }
    if let (Some(a), Some(b)) = (wanted.duration_seconds.filter(|d| *d != 0), candidate.duration_seconds.filter(|d| *d != 0)) {
        let gap = (a - b).abs();
        if gap > SURE_DURATION_GAP {
            return ("uncertain", Some(format!("Durée différente ({gap} s d'écart) : peut-être une autre version.")));
        }
    }
    if key(&wanted.title) != key(&candidate.title) {
        return ("uncertain", Some(format!("Titre approchant : « {} ».", candidate.title)));
    }
    ("found", None)
}

/// Raison du doute quand plusieurs enregistrements différents conviennent sans que l'ISRC ou la durée d'origine ne tranche.
fn ambiguity(wanted: &TrackInfo, candidates: &[TrackInfo]) -> Option<String> {
    if candidates.len() < 2 {
        return None;
    }
    let best = &candidates[0];
    if let (Some(a), Some(b)) = (wanted.isrc.as_deref().filter(|i| !i.is_empty()), best.isrc.as_deref().filter(|i| !i.is_empty())) {
        if a.to_uppercase() == b.to_uppercase() {
            return None;
        }
    }
    let dur = |t: &TrackInfo| t.duration_seconds.filter(|d| *d != 0);
    if let (Some(a), Some(b)) = (dur(wanted), dur(best)) {
        if (a - b).abs() <= SURE_DURATION_GAP {
            return None;
        }
    }
    for other in &candidates[1..] {
        if let (Some(a), Some(b)) = (other.album.as_deref().filter(|a| !a.is_empty()), best.album.as_deref().filter(|a| !a.is_empty())) {
            if key(a) == key(b) {
                continue;
            }
        }
        if let (Some(a), Some(b)) = (dur(other), dur(best)) {
            if (a - b).abs() > SURE_DURATION_GAP {
                return Some("Plusieurs versions du titre existent (durées différentes) : vérifie que c'est la bonne.".into());
            }
        }
    }
    None
}

/// Espace les requêtes : au plus `rate` par seconde, toutes tâches confondues.
pub(crate) struct Throttle {
    interval: Duration,
    next: tokio::sync::Mutex<Instant>,
}

impl Throttle {
    fn new(rate: f64) -> Self {
        Throttle { interval: Duration::from_secs_f64(1.0 / rate), next: tokio::sync::Mutex::new(Instant::now()) }
    }

    async fn wait(&self) {
        let delay = {
            let mut next = self.next.lock().await;
            let now = Instant::now();
            let delay = next.saturating_duration_since(now);
            *next = (*next).max(now) + self.interval;
            delay
        };
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
    }
}

/// Appel Deezer espacé ; un dépassement de quota est réessayé une fois après une pause.
async fn deezer_call<T, F, Fut>(throttle: &Throttle, call: F) -> Result<T, DeezerError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, DeezerError>>,
{
    throttle.wait().await;
    match call().await {
        Err(e) if e.to_string().to_lowercase().contains("quota") => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            throttle.wait().await;
            call().await
        }
        other => other,
    }
}

/// Équivalents Deezer plausibles du titre, le meilleur d'abord (au plus trois). Un ISRC identique est seul.
async fn deezer_candidates(s: &AppState, track: &TrackInfo, throttle: &Throttle) -> Result<Vec<TrackInfo>, DeezerError> {
    if let Some(isrc) = track.isrc.as_deref().filter(|i| !i.is_empty()) {
        if let Some(found) = deezer_call(throttle, || s.deezer.track_by_isrc(isrc)).await? {
            return Ok(vec![found]);
        }
    }
    let stripped = TITLE_PARENS.replace_all(&track.title, "").trim().to_owned();
    let title = if stripped.is_empty() { track.title.clone() } else { stripped };
    let artist = first_artist(&track.artist);
    let queries = [format!("artist:\"{}\" track:\"{}\"", artist.replace('"', ""), title.replace('"', "")), format!("{artist} {title}")];
    for query in queries {
        let (items, _) = deezer_call(throttle, || s.deezer.search_tracks(&query, 0, 10, None)).await?;
        let accepted: Vec<TrackInfo> = items.into_iter().filter(|c| is_same_track(track, c)).take(3).collect();
        if !accepted.is_empty() {
            return Ok(accepted);
        }
    }
    Ok(Vec::new())
}

/// Débit et parallélisme à respecter pour rapprocher une liste de titres avec Deezer.
pub(crate) fn deezer_pace() -> (Throttle, usize) {
    (Throttle::new(DEEZER_REQUESTS_PER_SECOND), MATCH_CONCURRENCY)
}

/// Le meilleur équivalent Deezer du titre, s'il y en a un.
pub(crate) async fn match_on_deezer(s: &AppState, track: &TrackInfo, throttle: &Throttle) -> Result<Option<TrackInfo>, DeezerError> {
    Ok(deezer_candidates(s, track, throttle).await?.into_iter().next())
}

struct Match {
    track: Option<TrackInfo>,
    status: &'static str,
    reason: Option<String>,
}

/// Ce que l'import retient pour un titre de la playlist d'origine.
async fn match_track(s: &AppState, track: &TrackInfo, throttle: &Throttle) -> Match {
    if track.source == "deezer" {
        return Match { track: Some(track.clone()), status: "found", reason: None };
    }
    let options = match deezer_candidates(s, track, throttle).await {
        Ok(o) => o,
        Err(e) => {
            tracing::info!("Rapprochement Deezer impossible pour « {} » : {e}", track.title);
            Vec::new()
        }
    };
    if let Some(found) = options.first() {
        let (mut status, mut reason) = match_quality(track, found);
        if status == "found" {
            if let Some(doubt) = ambiguity(track, &options) {
                (status, reason) = ("uncertain", Some(doubt));
            }
        }
        return Match { track: Some(found.clone()), status, reason };
    }
    let label = source_label(&track.source);
    if track.source_id.is_empty() {
        return Match { track: None, status: "missing", reason: Some("Introuvable sur Deezer, et illisible depuis la source.".into()) };
    }
    if matches!(track.source.as_str(), "youtube" | "soundcloud") {
        // L'audio d'origine lui-même : c'est bien ce titre-là.
        return Match { track: Some(track.clone()), status: "found", reason: Some(format!("Lu depuis {label} (pas d'équivalent au catalogue).")) };
    }
    // Sans équivalent Deezer, le morceau se lit quand même : l'audio est cherché d'après son titre.
    Match { track: Some(track.clone()), status: "uncertain", reason: Some(format!("Pas trouvé sur Deezer : l'audio sera cherché d'après le titre ({label}).")) }
}

async fn match_tracks(s: &AppState, playlist_id: i64, tracks: &[TrackInfo]) -> Vec<Match> {
    let throttle = Throttle::new(DEEZER_REQUESTS_PER_SECOND);
    let gate = Semaphore::new(MATCH_CONCURRENCY);
    let done = AtomicUsize::new(0);
    let total = tracks.len();
    futures_util::future::join_all(tracks.iter().map(|t| {
        let (throttle, gate, done) = (&throttle, &gate, &done);
        async move {
            let _permit = gate.acquire().await;
            let m = match_track(s, t, throttle).await;
            let n = done.fetch_add(1, Ordering::SeqCst) + 1;
            if n % 10 == 0 || n == total {
                let _ = repo::playlist_update_fields(&s.db, playlist_id, vec![("import_done", Val::Int(Some(n as i64)))]).await;
            }
            m
        }
    }))
    .await
}

/// Identité d'un titre à sa source, pour le reconnaître à la resynchronisation.
fn origin_key(t: &TrackInfo) -> String {
    if t.source_id.is_empty() {
        format!("meta:{}|{}", key(&t.title), key(&first_artist(&t.artist)))
    } else {
        format!("{}:{}", t.source, t.source_id)
    }
}

// ── Tâche de fond ────────────────────────────────────────────────────────────

/// Lien de playlist Deezer, Apple Music, YouTube, SoundCloud (playlist, likes) ou Spotify (sans identifiants d'API : lecteur intégrable) dans un texte collé ;
/// `None` : pas de notre ressort (Python lit Spotify avec API).
pub fn native_link(text: &str, spotify_without_api: bool) -> Option<PlaylistLink> {
    static APPLE_PLAYLIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)https?://(?:[a-z]+\.)?music\.apple\.com/[a-z]{2}/playlist/[^\s?#]+").unwrap());
    let url = crate::links::extract_first_url(text)?.trim_end_matches([')', '.', ',', ';', '»', '"', '\'']);
    // Apple Music : c'est l'adresse de la page qui sert à la lire.
    if let Some(page) = APPLE_PLAYLIST.find(url) {
        return Some(PlaylistLink { source: "apple", reference: page.as_str().to_owned(), url: url.to_owned(), kind: "playlist".into() });
    }
    let found = crate::links::parse(url).filter(|l| match l.source {
        "deezer" | "youtube" | "soundcloud" => l.kind == "playlist" || (l.source == "soundcloud" && l.kind == "likes"),
        "spotify" => spotify_without_api && l.kind == "playlist",
        _ => false,
    })?;
    Some(PlaylistLink { source: found.source, reference: found.reference, url: url.to_owned(), kind: found.kind })
}

/// `native_link`, en suivant d'abord les liens courts (Deezer, SoundCloud, Spotify).
pub async fn detect_link(text: &str, spotify_without_api: bool) -> Option<PlaylistLink> {
    if let Some(link) = native_link(text, spotify_without_api) {
        return Some(link);
    }
    let url = crate::links::extract_first_url(text)?.trim_end_matches([')', '.', ',', ';', '»', '"', '\'']);
    let host = url.split("//").nth(1)?.split(['/', '?', '#']).next()?.to_lowercase();
    if !crate::links::SHORT_HOSTS.contains(&host.as_str()) && !["spotify.link", "spotify.app.link"].contains(&host.as_str()) {
        return None;
    }
    let target = crate::links::follow(url).await?;
    // L'adresse collée reste celle qu'on garde (sauf Spotify, comme Python) : elle se suivra de nouveau à la resynchronisation.
    native_link(&target, spotify_without_api).map(|l| PlaylistLink { url: if host.starts_with("spotify") { target.clone() } else { url.to_owned() }, ..l })
}

/// Le temps laissé à la lecture d'une playlist avant de répondre à l'app : au-delà, elle continue en tâche de fond.
const READ_FIRST: Duration = Duration::from_secs(9);

/// Playlist à importer, lue avant d'être créée : une source illisible ne laisse rien derrière elle.
pub enum FirstRead {
    Ready(PlaylistLink, ExternalPlaylist),
    Failed(String),
    /// Trop long pour faire attendre l'app.
    Slow(PlaylistLink, tokio::task::JoinHandle<Result<ExternalPlaylist, (String, bool)>>),
}

fn shown((message, user_facing): (String, bool), what: &str) -> String {
    if user_facing {
        return message;
    }
    tracing::error!("Import de playlist {what} échoué : {message}");
    format!("Import impossible : {message}")
}

pub async fn read_first(s: &AppState, link: PlaylistLink) -> FirstRead {
    let (state, reading) = (s.clone(), link.clone());
    let mut task = tokio::spawn(async move { read_source(&state, &reading).await });
    match tokio::time::timeout(READ_FIRST, &mut task).await {
        Ok(Ok(Ok(playlist))) => FirstRead::Ready(link, playlist),
        Ok(Ok(Err(e))) => FirstRead::Failed(shown(e, &link.url)),
        Ok(Err(e)) => FirstRead::Failed(shown((e.to_string(), false), &link.url)),
        Err(_) => FirstRead::Slow(link, task),
    }
}

/// Suite d'une lecture longue (`FirstRead::Slow`).
pub fn spawn_slow_import(s: AppState, playlist_id: i64, link: PlaylistLink, reading: tokio::task::JoinHandle<Result<ExternalPlaylist, (String, bool)>>) {
    tokio::spawn(async move {
        match reading.await.unwrap_or_else(|e| Err((e.to_string(), false))) {
            Ok(playlist) => run_import(s, playlist_id, Some(link), false, Some(playlist)).await,
            Err(e) => give_up(&s, playlist_id, shown(e, &link.url), false).await,
        }
    });
}

/// Imports ratés dont la playlist a été retirée : la raison, le temps que l'app la demande.
static GIVEN_UP: LazyLock<std::sync::Mutex<HashMap<i64, String>>> = LazyLock::new(Default::default);

pub fn given_up(playlist_id: i64) -> Option<String> {
    GIVEN_UP.lock().unwrap().get(&playlist_id).cloned()
}

/// Import raté : une playlist neuve et vide disparaît (la raison reste à disposition de l'app) ; une autre garde ses titres et l'erreur.
async fn give_up(s: &AppState, playlist_id: i64, error: String, replace: bool) {
    if !replace && repo::playlist_delete_if_empty(&s.db, playlist_id).await.unwrap_or(false) {
        let mut gone = GIVEN_UP.lock().unwrap();
        if gone.len() > 200 {
            gone.clear();
        }
        gone.insert(playlist_id, error);
        return;
    }
    let _ = repo::playlist_update_fields(&s.db, playlist_id, vec![("import_status", Val::Text(Some("failed".into()))), ("import_error", Val::Text(Some(error)))]).await;
}

pub fn spawn_import(s: AppState, playlist_id: i64, link: Option<PlaylistLink>, replace: bool, playlist: Option<ExternalPlaylist>) {
    tokio::spawn(async move { run_import(s, playlist_id, link, replace, playlist).await });
}

/// Import mené jusqu'au bout dans la tâche appelante (resynchronisation automatique, une playlist après l'autre).
pub async fn run_import_now(s: AppState, playlist_id: i64, link: Option<PlaylistLink>, replace: bool, playlist: Option<ExternalPlaylist>) {
    run_import(s, playlist_id, link, replace, playlist).await;
}

async fn run_import(s: AppState, playlist_id: i64, link: Option<PlaylistLink>, replace: bool, playlist: Option<ExternalPlaylist>) {
    let origin = link.as_ref().map_or("appareil", |l| l.source);
    match import(&s, playlist_id, link.as_ref(), replace, playlist, origin).await {
        Ok(()) => {}
        Err(e) => give_up(&s, playlist_id, shown(e, link.as_ref().map_or(origin, |l| l.url.as_str())), replace).await,
    }
}

fn db_err(e: sqlx::Error) -> (String, bool) {
    (e.to_string(), false)
}

/// Lit la playlist à sa source ; vide, c'est un échec. L'erreur dit si elle se montre telle quelle.
async fn read_source(s: &AppState, link: &PlaylistLink) -> Result<ExternalPlaylist, (String, bool)> {
    let user_facing = |e: String| (e, true);
    let playlist = match (link.source, link.kind.as_str()) {
        ("deezer", _) => s.deezer.playlist_for_import(&link.reference).await.map_err(|e| user_facing(e.to_string()))?,
        ("spotify", _) => s.spotify.playlist(&link.reference).await.map_err(|e| user_facing(e.to_string()))?,
        ("soundcloud", "likes") => s.playback.soundcloud.likes(&link.reference).await.map_err(|e| user_facing(e.to_string()))?,
        ("soundcloud", _) => s.playback.soundcloud.playlist(&link.reference).await.map_err(|e| user_facing(e.to_string()))?,
        ("youtube", _) => crate::media::youtube_playlist_for_import(&s.playback.ytmusic, s.playback.ytdlp.as_deref(), &link.reference).await.map_err(|e| user_facing(e.to_string()))?,
        ("apple", _) => crate::apple_playlist::playlist(&s.apple, &link.reference).await.map_err(|e| user_facing(e.to_string()))?,
        (other, _) => return Err((format!("Source non prise en charge : {other}"), false)),
    };
    if playlist.tracks.is_empty() {
        return Err((EMPTY_PLAYLIST.into(), true));
    }
    Ok(playlist)
}

const EMPTY_PLAYLIST: &str = "Cette playlist est vide.";

async fn import(s: &AppState, playlist_id: i64, link: Option<&PlaylistLink>, replace: bool, playlist: Option<ExternalPlaylist>, origin: &str) -> Result<(), (String, bool)> {
    let playlist = match (playlist, link) {
        (Some(p), _) => p,
        (None, Some(link)) => read_source(s, link).await?,
        (None, None) => return Err(("Lien d'import manquant.".into(), false)),
    };
    if playlist.tracks.is_empty() {
        return Err((EMPTY_PLAYLIST.into(), true));
    }
    let mut known: Vec<ImportItem> = if replace { repo::import_items(&s.db, playlist_id, None).await.map_err(db_err)? } else { Vec::new() };
    if replace && known.is_empty() {
        // Importée avant le rapport titre par titre.
        if link.is_none() {
            known = adopt(s, playlist_id, &playlist.tracks).await.map_err(db_err)?;
        } else {
            repo::playlist_clear_tracks(&s.db, playlist_id).await.map_err(db_err)?; // on reprend tout
        }
    }
    let incremental = !known.is_empty();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for item in &known {
        *seen.entry(item.origin_key.clone()).or_default() += 1;
    }
    let mut source_keys: HashMap<String, usize> = HashMap::new();
    let mut wanted: Vec<(i64, &TrackInfo)> = Vec::new();
    for (position, track) in playlist.tracks.iter().enumerate() {
        let k = origin_key(track);
        let n = source_keys.entry(k.clone()).or_default();
        *n += 1;
        // Un titre présent deux fois à la source l'est deux fois ici.
        if *n > seen.get(&k).copied().unwrap_or(0) {
            wanted.push((position as i64, track));
        }
    }
    let removed: usize = seen.iter().map(|(k, n)| n.saturating_sub(source_keys.get(k).copied().unwrap_or(0))).sum();

    let total = wanted.len();
    let mut details: Vec<(&'static str, Val)> = vec![
        ("description", Val::Text(playlist.description.as_deref().filter(|d| !d.is_empty()).map(|d| d.chars().take(1000).collect()))),
        ("cover_url", Val::Text(playlist.cover_url.clone())),
        ("import_total", Val::Int(Some(total as i64))),
    ];
    if !replace {
        details.push(("name", Val::Text(Some(playlist.name.chars().take(200).collect()))));
    }
    if link.is_none() {
        details.retain(|(_, value)| !matches!(value, Val::Text(None))); // envoyée par l'app : ce qu'elle ne sait pas ne s'efface pas
    }
    if replace && repo::playlist_by_id(&s.db, playlist_id).await.map_err(db_err)?.is_some_and(|p| p.custom_cover.is_some()) {
        details.retain(|(column, _)| *column != "cover_url"); // la personne a choisi la sienne
    }
    repo::playlist_update_fields(&s.db, playlist_id, details).await.map_err(db_err)?;

    let originals: Vec<TrackInfo> = wanted.iter().map(|(_, t)| (*t).clone()).collect();
    let matches = match_tracks(s, playlist_id, &originals).await;
    let kept: Vec<TrackInfo> = matches.iter().filter_map(|m| m.track.clone()).collect();
    let mut entry_ids = repo::playlist_add_infos(&s.db, playlist_id, &kept).await.map_err(db_err)?.into_iter();
    let items: Vec<ImportItem> = wanted
        .iter()
        .zip(matches)
        .map(|((position, original), found)| ImportItem {
            id: None,
            playlist_id,
            position: *position,
            origin_key: origin_key(original),
            original: (*original).clone(),
            status: found.status.into(),
            reason: found.reason,
            entry_id: if found.track.is_some() { entry_ids.next() } else { None },
            matched: found.track,
            fixed: false,
        })
        .collect();
    repo::import_items_add(&s.db, playlist_id, &items).await.map_err(db_err)?;

    let counts = repo::import_counts(&s.db, playlist_id).await.map_err(db_err)?;
    let count = |k: &str| counts.get(k).copied().unwrap_or(0);
    let mut notes: Vec<String> = playlist.note.clone().into_iter().collect();
    if incremental && removed > 0 {
        notes.push(format!("{removed} titre(s) retiré(s) de la playlist d'origine restent ici."));
    }
    // Complétée par un fichier : le lien, coupé à 100 titres, n'a rien à en redire.
    if playlist.note.is_some() && known.len() > playlist.tracks.len() {
        notes.clear();
    }
    repo::playlist_update_fields(
        &s.db,
        playlist_id,
        vec![("import_uncertain", Val::Int(Some(count("uncertain")))), ("import_added", Val::Int(Some(if incremental { kept.len() as i64 } else { 0 }))), ("synced_at", Val::Text(Some(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false))))],
    )
    .await
    .map_err(db_err)?;
    repo::playlist_update_fields(
        &s.db,
        playlist_id,
        vec![
            ("import_status", Val::Text(Some("done".into()))),
            ("import_done", Val::Int(Some(total as i64))),
            ("import_missing", Val::Int(Some(count("missing")))),
            ("import_error", Val::Text(Some(notes.join(" ")).filter(|n| !n.is_empty()))),
        ],
    )
    .await
    .map_err(db_err)?;
    tracing::info!("Playlist {} ({origin}) : « {} », {}/{total} morceaux retenus, {} à vérifier", if incremental { "resynchronisée" } else { "importée" }, playlist.name, kept.len(), count("uncertain"));
    Ok(())
}

/// Playlist de l'iPhone sans rapport : les titres déjà là y sont notés, pour n'ajouter que les autres. Rien n'est vidé.
async fn adopt(s: &AppState, playlist_id: i64, tracks: &[TrackInfo]) -> sqlx::Result<Vec<ImportItem>> {
    let mut free: Vec<(i64, TrackInfo)> = repo::playlist_tracks(&s.db, playlist_id).await?.into_iter().map(|e| (e.entry_id, e.track.into())).collect();
    let mut items = Vec::new();
    for (position, track) in tracks.iter().enumerate() {
        let same_id = |(_, e): &(i64, TrackInfo)| !track.source_id.is_empty() && e.source == track.source && e.source_id == track.source_id;
        let Some(found) = free.iter().position(same_id).or_else(|| free.iter().position(|(_, e)| is_same_track(track, e))) else { continue };
        let (entry_id, matched) = free.remove(found);
        items.push(ImportItem { id: None, playlist_id, position: position as i64, origin_key: origin_key(track), original: track.clone(), status: "found".into(), reason: None, entry_id: Some(entry_id), matched: Some(matched), fixed: false });
    }
    repo::import_items_add(&s.db, playlist_id, &items).await?;
    Ok(items)
}

/// Corrige un titre du rapport : `accept` (c'est le bon), `remove` (le retirer), `replace` (mettre `track` à sa place).
/// Un titre corrigé n'est plus jamais remis en cause par la resynchronisation.
pub async fn fix_item(s: &AppState, playlist_id: i64, item_id: i64, action: &str, track: Option<TrackInfo>) -> Result<ImportItem, ImportError> {
    let internal = |e: sqlx::Error| ImportError(format!("Import impossible : {e}"));
    let item = repo::import_item(&s.db, playlist_id, item_id).await.map_err(internal)?.ok_or_else(|| ImportError("Ce titre n'est pas dans le rapport d'import.".into()))?;
    let (status, reason, matched, entry_id): (&str, &str, Option<TrackInfo>, Option<i64>) = match (action, track) {
        ("accept", _) => {
            let matched = item.matched.clone().ok_or_else(|| ImportError("Rien à valider : ce titre n'a pas été trouvé.".into()))?;
            ("found", "Validé à la main.", Some(matched), item.entry_id)
        }
        ("remove", _) => {
            if let Some(entry) = item.entry_id {
                repo::playlist_remove_entry(&s.db, playlist_id, entry).await.map_err(internal)?;
            }
            ("missing", "Retiré à la main.", None, None)
        }
        ("replace", Some(track)) => {
            let mut entry_id = item.entry_id;
            let replaced = match entry_id {
                Some(entry) => repo::playlist_replace_entry(&s.db, playlist_id, entry, &track).await.map_err(internal)?,
                None => false,
            };
            if !replaced {
                entry_id = repo::playlist_add_infos(&s.db, playlist_id, std::slice::from_ref(&track)).await.map_err(internal)?.first().copied();
            }
            ("found", "Corrigé à la main.", Some(track), entry_id)
        }
        _ => return Err(ImportError("Correction inconnue.".into())),
    };
    repo::import_item_update(&s.db, item.id.unwrap_or(item_id), status, Some(reason), matched.as_ref(), entry_id, true).await.map_err(internal)?;
    let counts = repo::import_counts(&s.db, playlist_id).await.map_err(internal)?;
    repo::playlist_update_fields(&s.db, playlist_id, vec![("import_uncertain", Val::Int(Some(counts.get("uncertain").copied().unwrap_or(0)))), ("import_missing", Val::Int(Some(counts.get("missing").copied().unwrap_or(0))))]).await.map_err(internal)?;
    repo::import_item(&s.db, playlist_id, item.id.unwrap_or(item_id)).await.map_err(internal)?.ok_or_else(|| ImportError("Ce titre n'est pas dans le rapport d'import.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str, secs: Option<i64>) -> TrackInfo {
        TrackInfo { release_date: None, popularity: None, source: "spotify".into(), source_id: "x".into(), title: title.into(), artist: artist.into(), album: None, year: None, duration_seconds: secs, cover_url: None, artist_source_id: None, album_source_id: None, preview_url: None, isrc: None, bpm: None, disc_number: None, track_number: None, artists: vec![] }
    }

    #[test]
    fn cles_comparables() {
        assert_eq!(key("Héros (feat. X) [Remastered]"), "heros");
        assert_eq!(key("Titre - Radio Edit"), "titre");
        assert_eq!(key("Song ft. Someone"), "song");
        assert_eq!(first_artist("A & B"), "A");
        assert_eq!(first_artist("Solo"), "Solo");
        assert_eq!(first_artist("Duo feat. Z"), "Duo");
    }

    #[test]
    fn meme_enregistrement_et_versions() {
        assert!(is_same_track(&t("Alors on danse", "Stromae", Some(206)), &t("Alors on danse (Radio Edit)", "Stromae", Some(208))));
        assert!(!is_same_track(&t("Alors on danse", "Stromae", Some(206)), &t("Alors on danse - Live", "Stromae", Some(206))));
        assert!(!is_same_track(&t("Alors on danse", "Stromae", Some(206)), &t("Alors on danse", "Stromae", Some(240))));
        assert!(!is_same_track(&t("Alors on danse", "Stromae", None), &t("Papaoutai", "Stromae", None)));
        assert_eq!(match_quality(&t("A", "B", Some(200)), &t("A", "B", Some(205))).0, "uncertain");
        assert_eq!(match_quality(&t("A", "B", Some(200)), &t("A", "B", Some(201))).0, "found");
        assert_eq!(origin_key(&t("T", "A & B", None)), "spotify:x");
    }

    #[test]
    fn lien_deezer() {
        let l = native_link("regarde https://www.deezer.com/fr/playlist/1234567890).", false).unwrap();
        assert_eq!((l.source, l.reference.as_str()), ("deezer", "1234567890"));
        assert!(native_link("https://open.spotify.com/playlist/abc", false).is_none());
        assert_eq!(native_link("https://open.spotify.com/playlist/abc", true).unwrap().source, "spotify");
        assert!(native_link("https://open.spotify.com/album/abc", true).is_none());
        assert_eq!(native_link("https://soundcloud.com/user/likes", false).unwrap().kind, "likes");
        assert_eq!(native_link("https://music.apple.com/fr/playlist/mix/pl.u-abc?l=en", true).unwrap().reference, "https://music.apple.com/fr/playlist/mix/pl.u-abc");
        assert!(native_link("https://music.apple.com/fr/album/x/123", true).is_none());
        assert!(native_link("pas de lien", false).is_none());
    }
}
