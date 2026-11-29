//! « Écouter sur la TV / PS5 » (`app/services/tv_cast.py`) : l'appli YouTube de l'écran se pilote par le protocole « Lounge ». On
//! s'associe une fois avec le code affiché, puis le serveur envoie à l'écran la vidéo YouTube de chaque titre.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};

use crate::{app::AppState, models::TrackInfo, repo, sources::{Engines, iter_audio_sources}};

const API: &str = "https://www.youtube.com/api/lounge";
const DEVICE_NAME: &str = "Sona";
/// Titres ajoutés à la file de l'écran après le premier.
const QUEUE_AHEAD: usize = 15;
const NOT_RESPONDING: &str = "L'écran ne répond pas : ouvre l'appli YouTube sur la TV / PS5.";

static YOUTUBE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").unwrap());
static SID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\["c","([^"]+)""#).unwrap());
static GSESSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\["S","([^"]+)""#).unwrap());
static EVENT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(\d+),\[").unwrap());

/// Commandes sans paramètre : (action de l'app, nom Lounge).
pub const ACTIONS: [(&str, &str); 5] = [("play", "play"), ("pause", "pause"), ("next", "next"), ("previous", "previous"), ("stop", "stopVideo")];

pub enum CastError {
    /// Jeton périmé : à rafraîchir, puis réessayer.
    Expired,
    /// Session perdue : à rouvrir.
    Lost,
    Other(String),
}

impl CastError {
    pub fn message(&self) -> &str {
        match self {
            CastError::Expired | CastError::Lost => NOT_RESPONDING,
            CastError::Other(m) => m,
        }
    }

    fn other(m: impl Into<String>) -> Self {
        CastError::Other(m.into())
    }
}

/// Ce qu'on sait d'un écran associé : la session ouverte et ce qu'il annonce.
#[derive(Default)]
struct Screen {
    token: String,
    sid: Option<String>,
    gsession: Option<String>,
    last_event: String,
    offset: u64,
    video_id: Option<String>,
    position: f64,
    duration: f64,
    state: Option<i64>,
    volume: Option<i64>,
    updated: Option<Instant>,
    /// Vidéo YouTube → titre Sona envoyé, pour savoir lequel joue à l'écran.
    videos: HashMap<String, (String, String)>,
    listening: bool,
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

impl Screen {
    fn connected(&self) -> bool {
        self.sid.is_some() && self.gsession.is_some()
    }

    fn drop_session(&mut self) {
        (self.sid, self.gsession) = (None, None);
    }

    fn apply(&mut self, name: &str, data: &Value) {
        match name {
            "nowPlaying" | "onStateChange" => {
                if name == "nowPlaying" && data.as_object().is_none_or(serde_json::Map::is_empty) {
                    (self.video_id, self.state, self.position, self.duration) = (None, None, 0.0, 0.0);
                } else {
                    if let Some(v) = data["videoId"].as_str().filter(|v| !v.is_empty()) {
                        self.video_id = Some(v.to_owned());
                    }
                    self.position = number(&data["currentTime"]).unwrap_or(self.position);
                    self.duration = number(&data["duration"]).unwrap_or(self.duration);
                    self.state = number(&data["state"]).map(|n| n as i64).or(self.state);
                }
                self.updated = Some(Instant::now());
            }
            "onVolumeChanged" => self.volume = number(&data["volume"]).map(|n| n as i64).or(self.volume),
            "loungeScreenDisconnected" => {
                self.state = None;
                self.updated = Some(Instant::now());
            }
            _ => {}
        }
    }

    /// Un morceau du flux : des lignes « longueur » puis un tableau `[[index, ["nom", {...}]], ...]`.
    fn feed(&mut self, text: &str) {
        for line in text.lines().map(str::trim).filter(|l| l.starts_with('[')) {
            let Ok(Value::Array(events)) = serde_json::from_str(line) else { continue };
            for event in events {
                let (Some(index), Some(body)) = (event[0].as_i64(), event[1].as_array()) else { continue };
                let Some(name) = body.first().and_then(Value::as_str) else { continue };
                self.last_event = index.to_string();
                let data = body.get(1).filter(|d| d.is_object()).cloned().unwrap_or_else(|| json!({}));
                self.apply(name, &data);
            }
        }
    }

    fn snapshot(&self) -> Value {
        let mut position = self.position;
        if let (Some(1), Some(updated)) = (self.state, self.updated) {
            position += updated.elapsed().as_secs_f64();
            if self.duration > 0.0 {
                position = position.min(self.duration);
            }
        }
        let state = match self.state {
            Some(0) => "ended",
            Some(1) => "playing",
            Some(2) => "paused",
            Some(3) => "buffering",
            _ => "idle",
        };
        let mapped = self.video_id.as_ref().and_then(|v| self.videos.get(v));
        json!({
            "connected": self.connected(), "state": state, "position": (position * 10.0).round_ties_even() / 10.0, "duration": self.duration,
            "video_id": self.video_id, "track": mapped.map(|(source, source_id)| json!({"source": source, "source_id": source_id})), "volume": self.volume,
        })
    }
}

type Shared = Arc<Slot>;

#[derive(Default)]
struct Slot {
    screen: Mutex<Screen>,
    /// Une seule commande à la fois par écran.
    sending: tokio::sync::Mutex<()>,
}

/// Les écrans associés, en mémoire.
pub struct TvCast {
    api: String,
    screens: Mutex<HashMap<String, Shared>>,
}

impl Default for TvCast {
    fn default() -> Self {
        TvCast::new(API)
    }
}

fn client(timeout: u64) -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(timeout)).build().expect("client Lounge")
}

fn unreachable_screen(e: reqwest::Error) -> CastError {
    tracing::info!("Écran injoignable : {}", e.without_url());
    CastError::other(NOT_RESPONDING)
}

impl TvCast {
    pub fn new(api: &str) -> Self {
        TvCast { api: api.trim_end_matches('/').to_owned(), screens: Default::default() }
    }

    /// Associe l'écran qui affiche `code` : (identifiant, nom, jeton).
    pub async fn pair(&self, code: &str) -> Result<(String, String, String), CastError> {
        let digits: String = code.chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 8 {
            return Err(CastError::other("Code incomplet : recopie tout le code affiché sur la TV."));
        }
        let resp = client(15).post(format!("{}/pairing/get_screen", self.api)).form(&[("pairing_code", &digits)]).send().await.map_err(unreachable_screen)?;
        if resp.status().as_u16() != 200 {
            return Err(CastError::other("Code refusé par YouTube : vérifie-le, ou affiches-en un nouveau sur la TV."));
        }
        let data: Value = resp.json().await.map_err(unreachable_screen)?;
        let screen = &data["screen"];
        match (screen["screenId"].as_str().filter(|v| !v.is_empty()), screen["loungeToken"].as_str().filter(|v| !v.is_empty())) {
            (Some(id), Some(token)) => Ok((id.into(), screen["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("TV").into(), token.into())),
            _ => Err(CastError::other("Code refusé par YouTube.")),
        }
    }

    async fn refresh_token(&self, screen_id: &str) -> Result<String, CastError> {
        let gone = || CastError::other("L'écran n'est plus associé : refais l'association avec un nouveau code.");
        let resp = client(15).post(format!("{}/pairing/get_lounge_token_batch", self.api)).form(&[("screen_ids", screen_id)]).send().await.map_err(unreachable_screen)?;
        let data: Value = resp.json().await.map_err(|_| gone())?;
        data["screens"][0]["loungeToken"].as_str().map(str::to_owned).ok_or_else(gone)
    }

    async fn screen(&self, s: &AppState, user_id: i64, screen_id: &str) -> Result<Shared, CastError> {
        let token = repo::tv_screen_token(&s.db, user_id, screen_id).await.map_err(|e| CastError::other(e.to_string()))?;
        let Some(token) = token else { return Err(CastError::other("Écran inconnu : associe-le d'abord.")) };
        let mut all = self.screens.lock().unwrap();
        let slot = all.entry(screen_id.to_owned()).or_default();
        let outdated = {
            let screen = slot.screen.lock().unwrap();
            !screen.token.is_empty() && screen.token != token
        };
        if outdated {
            *slot = Default::default();
        }
        slot.screen.lock().unwrap().token = token;
        Ok(slot.clone())
    }

    fn query(&self, screen: &Screen) -> Vec<(&'static str, String)> {
        vec![
            ("name", DEVICE_NAME.into()),
            ("loungeIdToken", screen.token.clone()),
            ("SID", screen.sid.clone().unwrap_or_default()),
            ("AID", screen.last_event.clone()),
            ("gsessionid", screen.gsession.clone().unwrap_or_default()),
            ("device", "REMOTE_CONTROL".into()),
            ("app", "youtube-desktop".into()),
            ("VER", "8".into()),
            ("v", "2".into()),
        ]
    }

    async fn connect(&self, slot: &Slot, screen_id: &str) -> Result<(), CastError> {
        let token = slot.screen.lock().unwrap().token.clone();
        let body = [
            ("app", "web"), ("mdx-version", "3"), ("name", DEVICE_NAME), ("id", screen_id), ("device", "REMOTE_CONTROL"),
            ("capabilities", "que,dsdtr,atp"), ("magnaKey", "cloudPairedDevice"), ("ui", "false"), ("theme", "cl"), ("loungeIdToken", &token),
        ];
        let resp = client(15)
            .post(format!("{}/bc/bind", self.api))
            .query(&[("RID", "1"), ("VER", "8"), ("CVER", "1"), ("auth_failure_option", "send_error")])
            .form(&body)
            .send()
            .await
            .map_err(unreachable_screen)?;
        match resp.status().as_u16() {
            200 => {}
            401 => return Err(CastError::Expired),
            other => return Err(CastError::other(format!("Connexion à l'écran impossible ({other})."))),
        }
        let text = resp.text().await.map_err(unreachable_screen)?;
        let (Some(sid), Some(gsession)) = (SID.captures(&text), GSESSION.captures(&text)) else { return Err(CastError::other(NOT_RESPONDING)) };
        let mut screen = slot.screen.lock().unwrap();
        (screen.sid, screen.gsession) = (Some(sid[1].to_owned()), Some(gsession[1].to_owned()));
        screen.last_event = EVENT_ID.captures_iter(&text).last().map_or_else(|| "0".into(), |c| c[1].to_owned());
        screen.offset = 0;
        screen.state = None;
        Ok(())
    }

    async fn command(&self, slot: &Slot, name: &str, parameters: &[(&str, String)]) -> Result<(), CastError> {
        let (query, body) = {
            let mut screen = slot.screen.lock().unwrap();
            screen.offset += 1;
            let mut body = vec![("count".to_owned(), "1".to_owned()), ("ofs".into(), screen.offset.to_string()), ("req0__sc".into(), name.to_owned())];
            body.extend(parameters.iter().map(|(k, v)| (format!("req0_{k}"), v.clone())));
            let mut query = self.query(&screen);
            query.push(("RID", screen.offset.to_string()));
            (query, body)
        };
        let resp = client(15).post(format!("{}/bc/bind", self.api)).query(&query).form(&body).send().await.map_err(unreachable_screen)?;
        let status = resp.status().as_u16();
        if matches!(status, 400 | 401 | 404 | 410) {
            slot.screen.lock().unwrap().drop_session();
            return Err(if status == 401 { CastError::Expired } else { CastError::Lost });
        }
        if status != 200 {
            return Err(CastError::other(format!("Commande refusée par l'écran ({status}).")));
        }
        Ok(())
    }

    /// Écoute l'écran tant que la session vit (longue requête rouverte à chaque fin) : c'est ce qui donne la position et l'état.
    fn ensure_listener(&self, slot: &Shared) {
        {
            let mut screen = slot.screen.lock().unwrap();
            if !screen.connected() || screen.listening {
                return;
            }
            screen.listening = true;
        }
        let (url, slot) = (format!("{}/bc/bind", self.api), Arc::downgrade(slot));
        let api = TvCast::new(&self.api);
        tokio::spawn(async move {
            // La référence faible : un écran oublié (jeton changé) arrête son écoute.
            while let Some(slot) = slot.upgrade() {
                let query = {
                    let screen = slot.screen.lock().unwrap();
                    if !screen.connected() {
                        break;
                    }
                    let mut query = api.query(&screen);
                    query.extend([("RID", "rpc".to_owned()), ("CI", "0".into()), ("TYPE", "xmlhttp".into())]);
                    query
                };
                let pause = match client(90).get(&url).query(&query).send().await {
                    Ok(resp) if resp.status().as_u16() != 200 => {
                        slot.screen.lock().unwrap().drop_session();
                        break;
                    }
                    Ok(resp) => {
                        // Les lignes arrivent au fil de l'eau : on ne lit que les lignes complètes.
                        let (mut stream, mut pending) = (resp.bytes_stream(), Vec::<u8>::new());
                        while let Some(Ok(chunk)) = stream.next().await {
                            pending.extend_from_slice(&chunk);
                            if let Some(end) = pending.iter().rposition(|b| *b == b'\n') {
                                let lines: Vec<u8> = pending.drain(..=end).collect();
                                slot.screen.lock().unwrap().feed(&String::from_utf8_lossy(&lines));
                            }
                        }
                        slot.screen.lock().unwrap().feed(&String::from_utf8_lossy(&pending));
                        Duration::from_millis(500)
                    }
                    Err(e) if e.is_timeout() => Duration::ZERO,
                    Err(_) => Duration::from_secs(2),
                };
                tokio::time::sleep(pause).await;
            }
            if let Some(slot) = slot.upgrade() {
                slot.screen.lock().unwrap().listening = false;
            }
        });
    }

    /// Envoie une commande, en (re)connectant au besoin : une session expirée ou perdue est rouverte une fois, jeton rafraîchi.
    pub async fn send(&self, s: &AppState, user_id: i64, screen_id: &str, name: &str, parameters: &[(&str, String)]) -> Result<(), CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        let _one = slot.sending.lock().await;
        let mut last = CastError::Lost;
        for attempt in 0..2 {
            let result = async {
                if !slot.screen.lock().unwrap().connected() {
                    self.connect(&slot, screen_id).await?;
                }
                self.command(&slot, name, parameters).await
            }
            .await;
            match result {
                Ok(()) => {
                    self.ensure_listener(&slot);
                    return Ok(());
                }
                Err(CastError::Other(m)) => return Err(CastError::Other(m)),
                Err(e) if attempt == 1 => last = e,
                Err(e) => {
                    if matches!(e, CastError::Expired) {
                        let token = self.refresh_token(screen_id).await?;
                        slot.screen.lock().unwrap().token = token.clone();
                        repo::tv_screen_set_token(&s.db, user_id, screen_id, &token).await.map_err(|e| CastError::other(e.to_string()))?;
                    }
                    slot.screen.lock().unwrap().drop_session();
                }
            }
        }
        Err(CastError::other(last.message()))
    }

    /// Ce que joue l'écran, sans rien lui envoyer sauf une demande d'état à la première connexion.
    pub async fn state(&self, s: &AppState, user_id: i64, screen_id: &str) -> Result<Value, CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        let silent = {
            let screen = slot.screen.lock().unwrap();
            !screen.connected() || !screen.listening
        };
        if silent {
            // Écran éteint : son dernier état connu.
            let _ = self.send(s, user_id, screen_id, "getNowPlaying", &[]).await;
        }
        let snapshot = slot.screen.lock().unwrap().snapshot();
        Ok(snapshot)
    }

    /// Lance `tracks[0]` tout de suite, puis ajoute la suite à la file de l'écran en arrière-plan (résolue titre par titre).
    pub async fn play(&self, s: &AppState, user_id: i64, screen_id: &str, tracks: Vec<TrackInfo>) -> Result<String, CastError> {
        let Some(first) = video_id_for(s, &tracks[0]).await else { return Err(CastError::other("Titre introuvable sur YouTube.")) };
        let slot = self.screen(s, user_id, screen_id).await?;
        slot.screen.lock().unwrap().videos = HashMap::from([(first.clone(), (tracks[0].source.clone(), tracks[0].source_id.clone()))]);
        self.send(s, user_id, screen_id, "setPlaylist", &[("videoId", first.clone()), ("currentTime", "0".into()), ("currentIndex", "0".into())]).await?;
        if tracks.len() > 1 {
            let (s, screen_id) = (s.clone(), screen_id.to_owned());
            tokio::spawn(async move {
                for track in tracks.into_iter().skip(1).take(QUEUE_AHEAD) {
                    let Some(video) = video_id_for(&s, &track).await else { continue };
                    slot.screen.lock().unwrap().videos.entry(video.clone()).or_insert((track.source.clone(), track.source_id.clone()));
                    if let Err(e) = s.tv.send(&s, user_id, &screen_id, "addVideo", &[("videoId", video)]).await {
                        tracing::info!("File de l'écran interrompue : {}", e.message());
                        return;
                    }
                }
            });
        }
        Ok(first)
    }
}

/// Vidéo YouTube d'un titre : celle déjà retenue par Sona pour le lire, sinon la première source YouTube du résolveur.
async fn video_id_for(s: &AppState, track: &TrackInfo) -> Option<String> {
    if let Ok(Some(known)) = repo::stream_source_get(&s.db, &track.source, &track.source_id).await {
        if YOUTUBE_ID.is_match(&known) {
            return Some(known);
        }
    }
    let excluded = repo::rejected_sources(&s.db, &track.source, &track.source_id).await.unwrap_or_default();
    let engines = Engines { ytmusic: s.playback.ytmusic.clone(), ytdlp: s.playback.ytdlp.clone()?, cookies: s.playback.cookies() };
    let stream = iter_audio_sources(&engines, track.clone(), excluded, None, Default::default());
    tokio::pin!(stream);
    while let Some(Ok(candidate)) = stream.next().await {
        if candidate.platform == "youtube" && YOUTUBE_ID.is_match(&candidate.video_id) {
            return Some(candidate.video_id);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evenements_de_l_ecran() {
        let mut screen = Screen { sid: Some("s".into()), gsession: Some("g".into()), ..Screen::default() };
        screen.videos.insert("abcdefghijk".into(), ("deezer".into(), "5".into()));
        screen.feed("123\n[[7,[\"nowPlaying\",{\"videoId\":\"abcdefghijk\",\"currentTime\":\"12.5\",\"duration\":\"200\",\"state\":\"2\"}]],[8,[\"onVolumeChanged\",{\"volume\":\"40\"}]]]\npas du json\n[cassé\n");
        assert_eq!(screen.last_event, "8");
        assert_eq!(screen.snapshot(), json!({"connected": true, "state": "paused", "position": 12.5, "duration": 200.0, "video_id": "abcdefghijk", "track": {"source": "deezer", "source_id": "5"}, "volume": 40}));
        screen.feed("[[9,[\"nowPlaying\",{}]]]");
        assert_eq!((screen.snapshot()["state"].as_str(), screen.snapshot()["video_id"].is_null()), (Some("idle"), true));
    }

    /// Association puis commande contre un faux serveur Lounge : session ouverte, jeton rafraîchi quand il expire.
    #[tokio::test]
    async fn association_et_commandes() {
        use axum::{Router, extract::{Form, Query}, http::StatusCode, routing::{get, post}};
        let sent: Arc<Mutex<Vec<String>>> = Default::default();
        let log = sent.clone();
        let bind = post(move |Query(q): Query<HashMap<String, String>>, Form(body): Form<HashMap<String, String>>| {
            let log = log.clone();
            async move {
                let token = q.get("loungeIdToken").or_else(|| body.get("loungeIdToken")).cloned().unwrap_or_default();
                if token == "vieux" {
                    return (StatusCode::UNAUTHORIZED, String::new());
                }
                if let Some(command) = body.get("req0__sc") {
                    log.lock().unwrap().push(format!("{command} {}", body.get("req0_newTime").cloned().unwrap_or_default()));
                }
                (StatusCode::OK, r#"[[0,["c","SID1"]],[1,["S","GS1"]]]"#.to_owned())
            }
        });
        let app = Router::new()
            .route("/pairing/get_screen", post(|| async { r#"{"screen":{"screenId":"tv1","loungeToken":"vieux","name":"Salon"}}"# }))
            .route("/pairing/get_lounge_token_batch", post(|| async { r#"{"screens":[{"loungeToken":"neuf"}]}"# }))
            .route("/bc/bind", bind.merge(get(|| async { StatusCode::GONE })));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let s = crate::app::tests::state("http://127.0.0.1:1").await;
        let tv = TvCast::new(&url);
        assert!(tv.pair("123").await.is_err());
        let (id, name, token) = tv.pair("123 456 789 012").await.ok().unwrap();
        assert_eq!((id.as_str(), name.as_str()), ("tv1", "Salon"));
        repo::tv_screen_add(&s.db, 1, &id, &name, &token).await.unwrap();
        assert!(tv.send(&s, 1, "tv1", "seekTo", &[("newTime", "42".into())]).await.is_ok());
        assert_eq!(*sent.lock().unwrap(), ["seekTo 42"]);
        assert_eq!(repo::tv_screen_token(&s.db, 1, "tv1").await.unwrap().as_deref(), Some("neuf"));
        // Un autre compte ne voit pas cet écran.
        assert_eq!(tv.send(&s, 2, "tv1", "play", &[]).await.err().unwrap().message(), "Écran inconnu : associe-le d'abord.");
    }
}
