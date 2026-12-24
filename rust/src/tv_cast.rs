//! « Écouter sur la TV / PS5 » (`app/services/tv_cast.py`) : l'appli YouTube de l'écran se pilote par le protocole « Lounge ». On
//! s'associe une fois avec le code affiché, puis le serveur envoie à l'écran la vidéo YouTube de chaque titre.
//!
//! La file de l'écran est tenue ici : dix titres d'avance, complétés au fil de la lecture même quand le téléphone dort.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{app::AppState, models::TrackInfo, repo, sources::{Engines, iter_audio_sources}};

const API: &str = "https://www.youtube.com/api/lounge";
const DEVICE_NAME: &str = "Sona";
/// Titres gardés d'avance dans la file de l'écran, après celui qui joue.
const QUEUE_AHEAD: usize = 10;
/// Écran injoignable : pas plus d'un essai de reconnexion par intervalle, même si l'app demande l'état chaque seconde.
const RECONNECT_EVERY: Duration = Duration::from_secs(10);
/// Plus personne ne demande l'état et rien ne joue : l'écoute de l'écran s'arrête.
const IDLE_AFTER: Duration = Duration::from_secs(15 * 60);
/// Même en lecture, une diffusion que plus personne ne suit est lâchée.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(12 * 3600);
const NOT_RESPONDING: &str = "L'écran ne répond pas : ouvre l'appli YouTube sur la TV / PS5.";
const YOUTUBE_DOWN: &str = "YouTube ne répond pas pour le moment : réessaie dans un instant.";

static YOUTUBE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").unwrap());
static SID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\["c","([^"]+)""#).unwrap());
static GSESSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\["S","([^"]+)""#).unwrap());

/// Commandes sans paramètre : (action de l'app, nom Lounge). « stop » a sa propre fonction.
pub const ACTIONS: [(&str, &str); 5] = [("play", "play"), ("pause", "pause"), ("next", "next"), ("previous", "previous"), ("skip_ad", "skipAd")];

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

/// Un titre envoyé à l'écran, et la vidéo qui le joue.
#[derive(Clone)]
struct Sent {
    video: String,
    source: String,
    source_id: String,
}

/// Ce qu'on sait d'un écran associé : la session ouverte, ce qu'il annonce et la file qu'on lui a donnée.
#[derive(Default)]
struct Screen {
    token: String,
    sid: Option<String>,
    gsession: Option<String>,
    last_event: String,
    offset: u64,
    /// Morceau du flux en cours de lecture (il tient souvent sur plusieurs lignes).
    chunk: String,
    /// L'appli YouTube est-elle ouverte ? (`loungeStatus` ; `None` : pas encore dit.)
    present: Option<bool>,
    /// Publicité en cours, et si elle peut être passée.
    ad: Option<bool>,
    video_id: Option<String>,
    position: f64,
    duration: f64,
    state: Option<i64>,
    volume: Option<i64>,
    updated: Option<Instant>,
    /// Titres envoyés (dans l'ordre de l'écran) et celui qui joue.
    sent: Vec<Sent>,
    at: usize,
    /// Suite de la file, pas encore envoyée.
    upcoming: VecDeque<TrackInfo>,
    /// Titres sans vidéo YouTube : sautés.
    skipped: HashSet<(String, String)>,
    /// Dernière demande de lecture reçue / lecture en cours / dernière modification de la file : ce qui date d'avant s'abandonne.
    asked_play: u64,
    play: u64,
    edit: u64,
    /// Lecture dont la file est en train d'être complétée (0 : aucune), par quelle tâche, et reprise au plus tôt après des refus.
    filling: u64,
    fill_run: u64,
    fill_after: Option<Instant>,
    /// Numéro de la session ouverte, et de celle qu'on écoute (0 : aucune).
    session: u64,
    listening: u64,
    asked: Option<Instant>,
    tried: Option<Instant>,
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn yes(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_str() == Some("true"))
}

impl Screen {
    fn connected(&self) -> bool {
        self.sid.is_some() && self.gsession.is_some()
    }

    fn drop_session(&mut self) {
        (self.sid, self.gsession) = (None, None);
        self.chunk.clear();
    }

    /// Position avancée jusqu'à maintenant (rien n'avance en pause ni pendant une publicité).
    fn settle(&mut self) {
        self.position = self.position_now();
        self.updated = Some(Instant::now());
    }

    fn position_now(&self) -> f64 {
        match (self.state, self.ad, self.updated) {
            (Some(1), None, Some(updated)) => {
                let position = self.position + updated.elapsed().as_secs_f64();
                if self.duration > 0.0 { position.min(self.duration) } else { position }
            }
            _ => self.position,
        }
    }

    fn forget_playback(&mut self) {
        (self.video_id, self.state, self.ad, self.position, self.duration) = (None, None, None, 0.0, 0.0);
    }

    fn now_showing(&mut self, video: &str) {
        if self.video_id.as_deref() == Some(video) {
            return;
        }
        (self.position, self.duration) = (0.0, 0.0);
        self.video_id = Some(video.to_owned());
        // La suite d'abord : une même vidéo peut revenir deux fois dans la file.
        let ours = |s: &Sent| s.video == video;
        let ahead = self.sent.iter().skip(self.at).position(ours).map(|i| i + self.at);
        if let Some(i) = ahead.or_else(|| self.sent.iter().position(ours)) {
            self.at = i;
        }
    }

    fn apply(&mut self, name: &str, data: &Value) {
        match name {
            "nowPlaying" | "onStateChange" => {
                self.settle();
                if name == "nowPlaying" && data.as_object().is_none_or(serde_json::Map::is_empty) {
                    return self.forget_playback();
                }
                let state = number(&data["state"]).map(|n| n as i64);
                // 1081 : publicité ; sa position n'est pas celle du titre.
                if state == Some(1081) {
                    self.ad = self.ad.or(Some(false));
                    return;
                }
                if let Some(v) = data["videoId"].as_str().filter(|v| !v.is_empty()) {
                    self.now_showing(v);
                }
                if state == Some(1082) {
                    self.ad = None;
                    return;
                }
                if state.is_some() {
                    self.ad = None;
                }
                self.position = number(&data["currentTime"]).unwrap_or(self.position);
                self.duration = number(&data["duration"]).unwrap_or(self.duration);
                self.state = state.or(self.state);
            }
            "adPlaying" | "onAdStateChange" => {
                self.settle();
                let playing = matches!(number(&data["adState"]).map(|n| n as i64), Some(1 | 2 | 3 | 1081));
                self.ad = playing.then(|| yes(&data["isSkipEnabled"]));
            }
            "onVolumeChanged" => self.volume = number(&data["volume"]).map(|n| n as i64).or(self.volume),
            "loungeStatus" => {
                let listed = match &data["devices"] {
                    Value::String(text) => serde_json::from_str(text).ok(),
                    other => Some(other.clone()),
                };
                if let Some(Value::Array(devices)) = listed {
                    self.present = Some(devices.iter().any(|d| d["type"] == "LOUNGE_SCREEN"));
                }
            }
            "loungeScreenDisconnected" => {
                // L'appli YouTube s'est fermée : la session ne mène plus nulle part, la prochaine commande en rouvrira une.
                self.settle();
                (self.state, self.ad, self.present) = (None, None, Some(false));
                self.drop_session();
            }
            _ => {}
        }
    }

    /// Des lignes complètes du flux. Chaque envoi est annoncé par sa longueur, puis `[[index, ["nom", {...}]], ...]` — le plus
    /// souvent sur plusieurs lignes : on les rassemble jusqu'à obtenir un tableau entier.
    fn feed(&mut self, text: &str) {
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if line.bytes().all(|b| b.is_ascii_digit()) {
                self.chunk.clear();
                continue;
            }
            if line.starts_with("[[") {
                self.chunk.clear();
            } else if self.chunk.is_empty() {
                continue;
            }
            self.chunk.push_str(line);
            if !line.ends_with(']') {
                continue;
            }
            let Ok(Value::Array(events)) = serde_json::from_str(&self.chunk) else { continue };
            self.chunk.clear();
            for event in events {
                let (Some(index), Some(body)) = (event[0].as_i64(), event[1].as_array()) else { continue };
                let Some(name) = body.first().and_then(Value::as_str) else { continue };
                self.last_event = index.to_string();
                let data = body.get(1).filter(|d| d.is_object()).cloned().unwrap_or_else(|| json!({}));
                self.apply(name, &data);
            }
        }
    }

    /// Le titre Sona qui joue (`None` : l'écran lit autre chose, ou rien).
    fn current(&self) -> Option<&Sent> {
        self.sent.get(self.at).filter(|s| Some(&s.video) == self.video_id.as_ref())
    }

    fn ahead(&self) -> usize {
        self.sent.len().saturating_sub(self.at + 1)
    }

    fn snapshot(&self) -> Value {
        let state = match (self.ad, self.state) {
            (Some(_), _) => "buffering",
            (_, Some(0)) => "ended",
            (_, Some(1)) => "playing",
            (_, Some(2)) => "paused",
            (_, Some(3)) => "buffering",
            _ => "idle",
        };
        let track = self.current().map(|t| json!({"source": t.source, "source_id": t.source_id}));
        json!({
            "connected": self.connected(), "state": state, "position": (self.position_now() * 10.0).round_ties_even() / 10.0, "duration": self.duration,
            "video_id": self.video_id, "track": track, "volume": self.volume,
            "screen": self.present, "ad": self.ad.is_some(), "ad_skippable": self.ad == Some(true), "next": track.is_some() && self.ahead() > 0,
        })
    }

    fn abandoned(&self) -> bool {
        let since = self.asked.map_or(Duration::ZERO, |t| t.elapsed());
        let playing = self.ad.is_some() || matches!(self.state, Some(1 | 3));
        since > FORGOTTEN_AFTER || (since > IDLE_AFTER && !playing)
    }
}

type Shared = Arc<Slot>;

#[derive(Default)]
struct Slot {
    screen: Mutex<Screen>,
    /// Une seule commande à la fois par écran.
    sending: tokio::sync::Mutex<()>,
    /// Une seule modification de la file de l'écran à la fois (lancer, ajouter, retirer).
    editing: tokio::sync::Mutex<()>,
}

/// Les écrans associés, en mémoire : une session par compte et par écran.
pub struct TvCast {
    api: String,
    http: reqwest::Client,
    screens: Mutex<HashMap<(i64, String), Shared>>,
}

impl Default for TvCast {
    fn default() -> Self {
        TvCast::new(API)
    }
}

fn unreachable_screen(e: reqwest::Error) -> CastError {
    tracing::info!("Écran injoignable : {}", e.without_url());
    CastError::other(YOUTUBE_DOWN)
}

/// Identifiant de cette télécommande auprès de l'écran : stable, et différent pour chaque compte (deux télécommandes du même
/// nom se délogeraient l'une l'autre).
fn remote_id(user_id: i64, screen_id: &str) -> String {
    let hex: String = Sha256::digest(format!("sona:{user_id}:{screen_id}")).iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

impl TvCast {
    pub fn new(api: &str) -> Self {
        TvCast { api: api.trim_end_matches('/').to_owned(), http: reqwest::Client::builder().build().expect("client Lounge"), screens: Default::default() }
    }

    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.post(format!("{}{path}", self.api)).timeout(Duration::from_secs(15))
    }

    /// Associe l'écran qui affiche `code` : (identifiant, nom, jeton).
    pub async fn pair(&self, code: &str) -> Result<(String, String, String), CastError> {
        let digits: String = code.chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 8 {
            return Err(CastError::other("Code incomplet : recopie tout le code affiché sur la TV."));
        }
        let resp = self.post("/pairing/get_screen").form(&[("pairing_code", &digits)]).send().await.map_err(unreachable_screen)?;
        match resp.status().as_u16() {
            200 => {}
            429 | 500.. => return Err(CastError::other(YOUTUBE_DOWN)),
            _ => return Err(CastError::other("Code refusé par YouTube : vérifie-le, ou affiches-en un nouveau sur la TV.")),
        }
        let data: Value = resp.json().await.map_err(unreachable_screen)?;
        let screen = &data["screen"];
        match (screen["screenId"].as_str().filter(|v| !v.is_empty()), screen["loungeToken"].as_str().filter(|v| !v.is_empty())) {
            (Some(id), Some(token)) => Ok((id.into(), screen["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("TV").into(), token.into())),
            _ => Err(CastError::other("Code refusé par YouTube.")),
        }
    }

    /// Écran oublié ou associé de nouveau : sa session en mémoire ne vaut plus rien.
    pub fn forget(&self, user_id: i64, screen_id: &str) {
        if let Some(slot) = self.screens.lock().unwrap().remove(&(user_id, screen_id.to_owned())) {
            let mut screen = slot.screen.lock().unwrap();
            screen.drop_session();
            screen.asked_play += 1;
            screen.play += 1;
        }
    }

    async fn refresh_token(&self, screen_id: &str) -> Result<String, CastError> {
        let resp = self.post("/pairing/get_lounge_token_batch").form(&[("screen_ids", screen_id)]).send().await.map_err(unreachable_screen)?;
        if matches!(resp.status().as_u16(), 429 | 500..) {
            return Err(CastError::other(YOUTUBE_DOWN));
        }
        let gone = || CastError::other("L'écran n'est plus associé : refais l'association avec un nouveau code.");
        let data: Value = resp.json().await.map_err(|_| gone())?;
        data["screens"][0]["loungeToken"].as_str().map(str::to_owned).ok_or_else(gone)
    }

    /// YouTube dit-il que l'appli est fermée ? Dans le doute, non : on tente la commande.
    async fn screen_closed(&self, slot: &Slot) -> bool {
        let token = slot.screen.lock().unwrap().token.clone();
        let Ok(resp) = self.post("/pairing/get_screen_availability").form(&[("lounge_token", &token)]).send().await else { return false };
        let Ok(data) = resp.json::<Value>().await else { return false };
        data["screens"][0]["status"].as_str().is_some_and(|status| status != "online")
    }

    async fn screen(&self, s: &AppState, user_id: i64, screen_id: &str) -> Result<Shared, CastError> {
        let token = repo::tv_screen_token(&s.db, user_id, screen_id).await.map_err(|e| CastError::other(e.to_string()))?;
        let Some(token) = token else { return Err(CastError::other("Écran inconnu : associe-le d'abord.")) };
        let slot = self.screens.lock().unwrap().entry((user_id, screen_id.to_owned())).or_default().clone();
        let mut screen = slot.screen.lock().unwrap();
        // Une fois la session ouverte, le jeton en mémoire fait foi (il peut être plus récent que celui qu'on vient de lire).
        if screen.token.is_empty() {
            screen.token = token;
        }
        screen.asked = Some(Instant::now());
        drop(screen);
        Ok(slot)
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

    async fn connect(&self, slot: &Slot, user_id: i64, screen_id: &str) -> Result<(), CastError> {
        let (token, id) = (slot.screen.lock().unwrap().token.clone(), remote_id(user_id, screen_id));
        let body = [
            ("app", "web"), ("mdx-version", "3"), ("name", DEVICE_NAME), ("id", &id), ("device", "REMOTE_CONTROL"),
            ("capabilities", "que,dsdtr,atp"), ("magnaKey", "cloudPairedDevice"), ("ui", "false"), ("theme", "cl"), ("loungeIdToken", &token),
        ];
        let resp = self
            .post("/bc/bind")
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
        screen.settle();
        screen.drop_session();
        screen.session += 1;
        (screen.offset, screen.state, screen.ad, screen.present) = (0, None, None, None);
        screen.last_event = "0".into();
        // La réponse dit déjà si l'écran est là, et ce qu'il joue.
        screen.feed(&text);
        (screen.sid, screen.gsession) = (Some(sid[1].to_owned()), Some(gsession[1].to_owned()));
        Ok(())
    }

    /// Session ouverte (jeton rafraîchi au besoin). À appeler en tenant `sending`.
    async fn open(&self, s: &AppState, slot: &Slot, user_id: i64, screen_id: &str) -> Result<(), CastError> {
        if slot.screen.lock().unwrap().connected() {
            return Ok(());
        }
        match self.connect(slot, user_id, screen_id).await {
            Err(CastError::Expired) => {
                self.renew(s, slot, user_id, screen_id).await?;
                self.connect(slot, user_id, screen_id).await
            }
            done => done,
        }
    }

    async fn renew(&self, s: &AppState, slot: &Slot, user_id: i64, screen_id: &str) -> Result<(), CastError> {
        let token = self.refresh_token(screen_id).await?;
        slot.screen.lock().unwrap().token = token.clone();
        repo::tv_screen_set_token(&s.db, user_id, screen_id, &token).await.map_err(|e| CastError::other(e.to_string()))
    }

    /// L'écran a-t-il YouTube ouvert ? Sans ça, YouTube accepte les commandes et elles se perdent en silence.
    async fn check_present(&self, slot: &Slot) -> Result<(), CastError> {
        if slot.screen.lock().unwrap().present == Some(false) {
            if self.screen_closed(slot).await {
                return Err(CastError::other(NOT_RESPONDING));
            }
            slot.screen.lock().unwrap().present = None;
        }
        Ok(())
    }

    async fn command(&self, slot: &Slot, name: &str, parameters: &[(&str, String)]) -> Result<(), CastError> {
        let (query, body) = {
            let mut screen = slot.screen.lock().unwrap();
            screen.offset += 1;
            let mut body = vec![("count".to_owned(), "1".to_owned()), ("ofs".into(), screen.offset.to_string()), ("req0__sc".into(), name.to_owned())];
            body.extend(parameters.iter().map(|(k, v)| (format!("req0_{k}"), v.clone())));
            let mut query = self.query(&screen);
            // Le numéro 1 a servi à ouvrir la session : le réutiliser ferait passer la première commande pour une répétition.
            query.push(("RID", (screen.offset + 1).to_string()));
            (query, body)
        };
        let resp = self.post("/bc/bind").query(&query).form(&body).send().await.map_err(unreachable_screen)?;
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
        let session = {
            let mut screen = slot.screen.lock().unwrap();
            if !screen.connected() || screen.listening == screen.session {
                return;
            }
            screen.listening = screen.session;
            screen.session
        };
        let (url, slot) = (format!("{}/bc/bind", self.api), Arc::downgrade(slot));
        let api = TvCast { api: self.api.clone(), http: self.http.clone(), screens: Default::default() };
        tokio::spawn(async move {
            // La référence faible : un écran oublié arrête son écoute. Une session rouverte a la sienne : celle-ci s'efface.
            while let Some(slot) = slot.upgrade() {
                let query = {
                    let mut screen = slot.screen.lock().unwrap();
                    if screen.session != session || !screen.connected() {
                        break;
                    }
                    if screen.abandoned() {
                        screen.drop_session();
                        break;
                    }
                    screen.chunk.clear();
                    let mut query = api.query(&screen);
                    query.extend([("RID", "rpc".to_owned()), ("CI", "0".into()), ("TYPE", "xmlhttp".into())]);
                    query
                };
                let pause = match api.http.get(&url).timeout(Duration::from_secs(90)).query(&query).send().await {
                    Ok(resp) if matches!(resp.status().as_u16(), 429 | 500..) => Duration::from_secs(5),
                    Ok(resp) if resp.status().as_u16() != 200 => {
                        let mut screen = slot.screen.lock().unwrap();
                        if screen.session == session {
                            screen.settle();
                            screen.drop_session();
                        }
                        break;
                    }
                    Ok(resp) => {
                        // Les lignes arrivent au fil de l'eau : on ne lit que les lignes complètes.
                        let (mut stream, mut pending) = (resp.bytes_stream(), Vec::<u8>::new());
                        while let Some(Ok(chunk)) = stream.next().await {
                            pending.extend_from_slice(&chunk);
                            let mut screen = slot.screen.lock().unwrap();
                            if screen.session != session {
                                break;
                            }
                            if let Some(end) = pending.iter().rposition(|b| *b == b'\n') {
                                let lines: Vec<u8> = pending.drain(..=end).collect();
                                screen.feed(&String::from_utf8_lossy(&lines));
                            }
                        }
                        let mut screen = slot.screen.lock().unwrap();
                        if screen.session == session {
                            screen.feed(&String::from_utf8_lossy(&pending));
                        }
                        Duration::from_millis(500)
                    }
                    Err(e) if e.is_timeout() => Duration::ZERO,
                    Err(_) => Duration::from_secs(2),
                };
                tokio::time::sleep(pause).await;
            }
            if let Some(slot) = slot.upgrade() {
                let mut screen = slot.screen.lock().unwrap();
                if screen.listening == session {
                    screen.listening = 0;
                }
            }
        });
    }

    /// Envoie une commande, en (re)connectant au besoin : une session expirée ou perdue est rouverte une fois, jeton rafraîchi.
    pub async fn send(&self, s: &AppState, user_id: i64, screen_id: &str, name: &str, parameters: &[(&str, String)]) -> Result<(), CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        self.send_to(s, &slot, user_id, screen_id, name, parameters).await
    }

    async fn send_to(&self, s: &AppState, slot: &Shared, user_id: i64, screen_id: &str, name: &str, parameters: &[(&str, String)]) -> Result<(), CastError> {
        let _one = slot.sending.lock().await;
        for attempt in 0..2 {
            self.open(s, slot, user_id, screen_id).await?;
            // Écouté dès maintenant : si YouTube s'ouvre sur l'écran, on l'apprend.
            self.ensure_listener(slot);
            if name != "getNowPlaying" {
                self.check_present(slot).await?;
            }
            match self.command(slot, name, parameters).await {
                Err(CastError::Expired) if attempt == 0 => self.renew(s, slot, user_id, screen_id).await?,
                Err(CastError::Lost) if attempt == 0 => {}
                done => return done,
            }
        }
        Err(CastError::Lost)
    }

    /// Ce que joue l'écran, sans rien lui envoyer sauf une demande d'état à la première connexion.
    pub async fn state(&self, s: &AppState, user_id: i64, screen_id: &str) -> Result<Value, CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        let silent = {
            let mut screen = slot.screen.lock().unwrap();
            let silent = (!screen.connected() || screen.listening != screen.session) && screen.tried.is_none_or(|t| t.elapsed() > RECONNECT_EVERY);
            if silent {
                screen.tried = Some(Instant::now());
            }
            silent
        };
        if silent {
            // Écran éteint : son dernier état connu.
            let _ = self.send_to(s, &slot, user_id, screen_id, "getNowPlaying", &[]).await;
        }
        ensure_fill(s, &slot, user_id, screen_id);
        let snapshot = slot.screen.lock().unwrap().snapshot();
        Ok(snapshot)
    }

    /// Lance `tracks[0]` tout de suite (à `position` secondes) ; la suite rejoint la file de l'écran en arrière-plan.
    pub async fn play(&self, s: &AppState, user_id: i64, screen_id: &str, tracks: Vec<TrackInfo>, position: f64) -> Result<String, CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        let mine = {
            let mut screen = slot.screen.lock().unwrap();
            screen.asked_play += 1;
            screen.asked_play
        };
        {
            // Écran éteint : on le dit tout de suite, sans chercher la vidéo.
            let _one = slot.sending.lock().await;
            self.open(s, &slot, user_id, screen_id).await?;
            self.ensure_listener(&slot);
            self.check_present(&slot).await?;
        }
        let Some(first) = video_id_for(s, &tracks[0]).await else { return Err(CastError::other("Titre introuvable sur YouTube.")) };
        let _edit = slot.editing.lock().await;
        let before = {
            let mut screen = slot.screen.lock().unwrap();
            // Un autre titre a été lancé pendant la recherche : c'est lui qui compte.
            if screen.asked_play != mine {
                return Ok(first);
            }
            screen.play += 1;
            screen.forget_playback();
            screen.position = position;
            let sent = vec![Sent { video: first.clone(), source: tracks[0].source.clone(), source_id: tracks[0].source_id.clone() }];
            let upcoming = tracks.into_iter().skip(1).collect();
            screen.skipped.clear();
            (std::mem::replace(&mut screen.sent, sent), std::mem::take(&mut screen.at), std::mem::replace(&mut screen.upcoming, upcoming))
        };
        let parameters = [("videoId", first.clone()), ("currentTime", (position as i64).to_string()), ("currentIndex", "0".into())];
        if let Err(e) = self.send_to(s, &slot, user_id, screen_id, "setPlaylist", &parameters).await {
            let mut screen = slot.screen.lock().unwrap();
            (screen.sent, screen.at, screen.upcoming) = before;
            return Err(e);
        }
        slot.screen.lock().unwrap().fill_after = None;
        ensure_fill(s, &slot, user_id, screen_id);
        Ok(first)
    }

    /// La suite de la file a changé (ajout, retrait, ordre) : ce que l'écran a déjà et qui reste bon ne bouge pas.
    pub async fn queue(&self, s: &AppState, user_id: i64, screen_id: &str, wanted: Vec<TrackInfo>) -> Result<(), CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        let _edit = slot.editing.lock().await;
        let extra = {
            let mut screen = slot.screen.lock().unwrap();
            if screen.sent.is_empty() {
                return Err(CastError::other("Rien n'est diffusé sur cet écran."));
            }
            let wanted: Vec<TrackInfo> = wanted.into_iter().filter(|t| !screen.skipped.contains(&(t.source.clone(), t.source_id.clone()))).collect();
            let start = (screen.at + 1).min(screen.sent.len());
            let same = screen.sent[start..].iter().zip(&wanted).take_while(|(a, b)| a.source == b.source && a.source_id == b.source_id).count();
            let extra = screen.sent.split_off(start + same);
            screen.upcoming = wanted.into_iter().skip(same).collect();
            screen.edit += 1;
            // Une vidéo encore utile plus haut dans la file ne se retire pas : l'écran les enlèverait toutes.
            let mut seen: HashSet<String> = screen.sent.iter().map(|t| t.video.clone()).collect();
            extra.into_iter().map(|t| t.video).filter(|v| seen.insert(v.clone())).collect::<Vec<_>>()
        };
        for video in extra {
            self.send_to(s, &slot, user_id, screen_id, "removeVideo", &[("videoId", video)]).await?;
        }
        slot.screen.lock().unwrap().fill_after = None;
        ensure_fill(s, &slot, user_id, screen_id);
        Ok(())
    }

    /// Fin de la diffusion : la vidéo s'arrête et l'écran voit la télécommande partir.
    pub async fn stop(&self, s: &AppState, user_id: i64, screen_id: &str) -> Result<(), CastError> {
        let slot = self.screen(s, user_id, screen_id).await?;
        {
            let mut screen = slot.screen.lock().unwrap();
            screen.asked_play += 1;
            screen.play += 1;
            screen.sent.clear();
            screen.upcoming.clear();
            screen.at = 0;
        }
        let stopped = self.send_to(s, &slot, user_id, screen_id, "stopVideo", &[]).await;
        let _one = slot.sending.lock().await;
        let query = {
            let mut screen = slot.screen.lock().unwrap();
            let mut query = self.query(&screen);
            query.extend([("CVER", "1".to_owned()), ("RID", (screen.offset + 2).to_string()), ("auth_failure_option", "send_error".into())]);
            let open = screen.connected();
            screen.drop_session();
            screen.forget_playback();
            open.then_some(query)
        };
        if let Some(query) = query {
            let bye = [("ui", ""), ("TYPE", "terminate"), ("clientDisconnectReason", "MDX_SESSION_DISCONNECT_REASON_DISCONNECTED_BY_USER")];
            let _ = self.post("/bc/bind").query(&query).form(&bye).send().await;
        }
        stopped
    }
}

/// Complète la file de l'écran s'il en reste et que personne ne s'en occupe déjà.
fn ensure_fill(s: &AppState, slot: &Shared, user_id: i64, screen_id: &str) {
    let (play, run) = {
        let mut screen = slot.screen.lock().unwrap();
        let resting = screen.fill_after.is_some_and(|t| Instant::now() < t);
        if screen.upcoming.is_empty() || screen.filling == screen.play || !screen.connected() || resting {
            return;
        }
        screen.filling = screen.play;
        screen.fill_run += 1;
        (screen.play, screen.fill_run)
    };
    let (s, slot, screen_id) = (s.clone(), slot.clone(), screen_id.to_owned());
    tokio::spawn(async move {
        fill(&s, &slot, user_id, &screen_id, play).await;
        let mut screen = slot.screen.lock().unwrap();
        if screen.fill_run == run {
            screen.filling = 0;
        }
    });
}

async fn fill(s: &AppState, slot: &Shared, user_id: i64, screen_id: &str, play: u64) {
    let (mut lost, mut refused) = (0, 0);
    loop {
        let (next, edit, connected) = {
            let mut screen = slot.screen.lock().unwrap();
            if screen.play != play {
                return;
            }
            if screen.upcoming.is_empty() {
                // Rendu tout de suite, sous le même verrou : une file rallongée à cet instant relance bien une tâche.
                screen.filling = 0;
                return;
            }
            let next = if screen.ahead() < QUEUE_AHEAD { screen.upcoming.front().cloned() } else { None };
            (next, screen.edit, screen.connected())
        };
        if !connected {
            // Session perdue, téléphone peut-être en veille : personne d'autre ne la rouvrira.
            lost += 1;
            if lost > 5 || slot.screen.lock().unwrap().present == Some(false) {
                return;
            }
            let _ = s.tv.send_to(s, slot, user_id, screen_id, "getNowPlaying", &[]).await;
            tokio::time::sleep(RECONNECT_EVERY).await;
            continue;
        }
        lost = 0;
        let Some(track) = next else {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        let video = video_id_for(s, &track).await;
        let _edit = slot.editing.lock().await;
        let video = {
            let mut screen = slot.screen.lock().unwrap();
            if screen.play != play {
                return;
            }
            if screen.edit != edit {
                continue; // la file a changé pendant la recherche
            }
            screen.upcoming.pop_front();
            let Some(video) = video else {
                screen.skipped.insert((track.source, track.source_id));
                continue;
            };
            screen.sent.push(Sent { video: video.clone(), source: track.source.clone(), source_id: track.source_id.clone() });
            video
        };
        if let Err(e) = s.tv.send_to(s, slot, user_id, screen_id, "addVideo", &[("videoId", video)]).await {
            tracing::info!("Ajout à la file de l'écran refusé : {}", e.message());
            refused += 1;
            let mut screen = slot.screen.lock().unwrap();
            if screen.play != play {
                return;
            }
            screen.sent.pop();
            screen.upcoming.push_front(track);
            if refused >= 2 {
                screen.fill_after = Some(Instant::now() + Duration::from_secs(30));
                return;
            }
        } else {
            refused = 0;
        }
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
        screen.sent = vec![Sent { video: "abcdefghijk".into(), source: "deezer".into(), source_id: "5".into() }];
        screen.feed("123\n[[7,[\"nowPlaying\",{\"videoId\":\"abcdefghijk\",\"currentTime\":\"12.5\",\"duration\":\"200\",\"state\":\"2\"}]],[8,[\"onVolumeChanged\",{\"volume\":\"40\"}]]]\npas du json\n[cassé\n");
        assert_eq!(screen.last_event, "8");
        assert_eq!(screen.snapshot(), json!({"connected": true, "state": "paused", "position": 12.5, "duration": 200.0, "video_id": "abcdefghijk", "track": {"source": "deezer", "source_id": "5"}, "volume": 40,
            "screen": null, "ad": false, "ad_skippable": false, "next": false}));
        screen.feed("[[9,[\"nowPlaying\",{}]]]");
        assert_eq!((screen.snapshot()["state"].as_str(), screen.snapshot()["video_id"].is_null()), (Some("idle"), true));
    }

    /// Tel que YouTube l'envoie : un tableau étalé sur plusieurs lignes, coupé n'importe où.
    #[test]
    fn evenements_sur_plusieurs_lignes() {
        let mut screen = Screen { sid: Some("s".into()), gsession: Some("g".into()), ..Screen::default() };
        screen.feed("310\n[[3,[\"loungeStatus\",{\"devices\":\"[{\\\"type\\\":\\\"LOUNGE_SCREEN\\\"}]\"}]]\n,[4,[\"nowPlaying\",{\"videoId\":\"abcdefghijk\",\"currentTime\":\"5\",\"duration\":\"200\",\"state\":\"2\"}]]\n");
        assert_eq!((screen.last_event.as_str(), screen.present), ("", None)); // pas encore entier
        screen.feed(",[5,[\"onVolumeChanged\",{\"volume\":\"30\"}]]\n]\n14\n[[6,[\"noop\"]]\n]\n");
        assert_eq!((screen.last_event.as_str(), screen.present), ("6", Some(true)));
        let got = screen.snapshot();
        assert_eq!((&got["state"], &got["position"], &got["volume"]), (&json!("paused"), &json!(5.0), &json!(30)));
    }

    #[test]
    fn publicite_file_et_ecran_ferme() {
        let sent = |v: &str, id: &str| Sent { video: v.into(), source: "deezer".into(), source_id: id.into() };
        let mut screen = Screen { sid: Some("s".into()), gsession: Some("g".into()), ..Screen::default() };
        // Deux titres Sona, une même vidéo : la file avance quand même.
        screen.sent = vec![sent("aaaaaaaaaaa", "1"), sent("bbbbbbbbbbb", "2"), sent("aaaaaaaaaaa", "3")];
        screen.feed("[[1,[\"nowPlaying\",{\"videoId\":\"aaaaaaaaaaa\",\"currentTime\":\"30\",\"duration\":\"200\",\"state\":\"2\"}]]]");
        // La publicité ne touche pas à la position du titre.
        screen.feed("[[2,[\"onStateChange\",{\"currentTime\":\"3\",\"duration\":\"15\",\"state\":\"1081\"}]],[3,[\"onAdStateChange\",{\"adState\":\"1\",\"currentTime\":\"6\",\"isSkipEnabled\":\"true\"}]]]");
        let got = screen.snapshot();
        assert_eq!((&got["state"], &got["ad"], &got["ad_skippable"], &got["position"]), (&json!("buffering"), &json!(true), &json!(true), &json!(30.0)));
        screen.feed("[[4,[\"onStateChange\",{\"currentTime\":\"30\",\"duration\":\"200\",\"state\":\"2\"}]]]");
        assert_eq!((&screen.snapshot()["ad"], &screen.snapshot()["next"]), (&json!(false), &json!(true)));
        // Titre suivant sans position : on repart de zéro, pas de celle d'avant.
        screen.feed("[[5,[\"nowPlaying\",{\"videoId\":\"bbbbbbbbbbb\"}]]]");
        assert_eq!((&screen.snapshot()["track"]["source_id"], &screen.snapshot()["position"]), (&json!("2"), &json!(0.0)));
        screen.feed("[[6,[\"nowPlaying\",{\"videoId\":\"aaaaaaaaaaa\"}]]]");
        assert_eq!((&screen.snapshot()["track"]["source_id"], &screen.snapshot()["next"]), (&json!("3"), &json!(false)));
        // Quelqu'un lance autre chose sur la TV.
        screen.feed("[[7,[\"nowPlaying\",{\"videoId\":\"zzzzzzzzzzz\",\"state\":\"1\"}]]]");
        assert!(screen.snapshot()["track"].is_null());
        screen.feed("[[8,[\"loungeScreenDisconnected\",{}]]]");
        assert_eq!((&screen.snapshot()["connected"], &screen.snapshot()["screen"], &screen.snapshot()["state"]), (&json!(false), &json!(false), &json!("idle")));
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
    /// Lancer, compléter la file, la modifier, puis l'écran qui se ferme : contre un faux écran.
    #[tokio::test]
    async fn file_de_l_ecran() {
        use axum::{Router, extract::{Form, Query}, routing::post};
        let sent: Arc<Mutex<Vec<String>>> = Default::default();
        let open = Arc::new(Mutex::new(true));
        let (log, there, there2) = (sent.clone(), open.clone(), open.clone());
        let bind = post(move |Query(q): Query<HashMap<String, String>>, Form(body): Form<HashMap<String, String>>| {
            let (log, there) = (log.clone(), there.clone());
            async move {
                if let Some(command) = body.get("req0__sc") {
                    let more = body.get("req0_videoId").or(body.get("req0_volume")).cloned().unwrap_or_default();
                    log.lock().unwrap().push(format!("{command} {more} {}", body.get("req0_currentTime").cloned().unwrap_or_default()).trim().to_owned());
                    assert_ne!(q["RID"], "1");
                } else if body.get("TYPE").is_some_and(|t| t == "terminate") {
                    log.lock().unwrap().push("terminate".into());
                }
                let devices = if *there.lock().unwrap() { r#"[{\"type\":\"LOUNGE_SCREEN\"}]"# } else { "[]" };
                format!("90\n[[0,[\"c\",\"SID1\",\"\",8]]\n,[1,[\"S\",\"GS1\"]]\n,[2,[\"loungeStatus\",{{\"devices\":\"{devices}\"}}]]\n]\n")
            }
        });
        let app = Router::new()
            .route("/pairing/get_screen_availability", post(move || { let up = *there2.lock().unwrap(); async move { format!(r#"{{"screens":[{{"status":"{}"}}]}}"#, if up { "online" } else { "offline" }) } }))
            .route("/bc/bind", bind.get(|| async { tokio::time::sleep(Duration::from_secs(60)).await }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut s = crate::app::tests::state("http://127.0.0.1:1").await;
        s.tv = Arc::new(TvCast::new(&url));
        repo::tv_screen_add(&s.db, 1, "tv1", "Salon", "jeton").await.unwrap();
        let track = |i: usize| -> TrackInfo { serde_json::from_value::<crate::models::Track>(json!({"source": "deezer", "source_id": i.to_string(), "title": format!("T{i}"), "artist": "A"})).unwrap().into() };
        let video = |i: usize| format!("video{i:06}");
        for i in 0..20 {
            sqlx::query("INSERT INTO stream_sources (source, source_id, video_id, updated_at) VALUES ('deezer', ?, ?, '2026-01-01')").bind(i.to_string()).bind(video(i)).execute(&s.db).await.unwrap();
        }
        let wait = |n: usize| { let sent = sent.clone(); async move {
            for _ in 0..200 { if sent.lock().unwrap().len() >= n { break; } tokio::time::sleep(Duration::from_millis(20)).await; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        } };

        assert!(s.tv.play(&s, 1, "tv1", (0..20).map(track).collect(), 42.7).await.is_ok());
        wait(11).await;
        let expected: Vec<String> = std::iter::once(format!("setPlaylist {} 42", video(0))).chain((1..=QUEUE_AHEAD).map(|i| format!("addVideo {}", video(i)))).collect();
        assert_eq!(*sent.lock().unwrap(), expected); // dix d'avance, pas plus

        // « Lire ensuite » : le titre 15 passe après le 1 ; seul ce qui ne va plus est retiré.
        sent.lock().unwrap().clear();
        assert!(s.tv.queue(&s, 1, "tv1", vec![track(1), track(15), track(2)]).await.is_ok());
        wait(11).await;
        let expected: Vec<String> = (2..=QUEUE_AHEAD).map(|i| format!("removeVideo {}", video(i))).chain([15, 2].map(|i| format!("addVideo {}", video(i)))).collect();
        assert_eq!(*sent.lock().unwrap(), expected);

        // Deux comptes sur la même TV : chacun sa session.
        repo::tv_screen_add(&s.db, 2, "tv1", "Salon", "autre").await.unwrap();
        assert!(s.tv.state(&s, 2, "tv1").await.is_ok_and(|st| st["connected"] == true && st["track"].is_null()));
        assert_ne!(remote_id(1, "tv1"), remote_id(2, "tv1"));

        sent.lock().unwrap().clear();
        assert!(s.tv.stop(&s, 1, "tv1").await.is_ok());
        assert_eq!(*sent.lock().unwrap(), ["stopVideo", "terminate"]);

        // YouTube fermé sur la TV : on le dit, au lieu d'envoyer dans le vide.
        *open.lock().unwrap() = false;
        sent.lock().unwrap().clear();
        assert_eq!(s.tv.play(&s, 1, "tv1", vec![track(0)], 0.0).await.err().unwrap().message(), NOT_RESPONDING);
        assert!(sent.lock().unwrap().is_empty());
    }
}
