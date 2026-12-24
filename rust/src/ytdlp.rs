//! `yt-dlp` en sous-processus : recherche (YouTube, SoundCloud), résolution du flux direct et
//! téléchargement audio en cascade de clients YouTube (`app/services/{resolver,downloader,live_stream,
//! ytdlp_runtime}.py`). Mêmes options que le Python (qui passait par l'API de la bibliothèque).

// Pas encore branché à une route : le groupe lecture bascule d'un bloc (étape 3b suite).
#![allow(dead_code)]

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use regex::Regex;
use serde_json::Value;
use tokio::{process::Command, time::timeout};

use crate::resolver::Candidate;

/// Nombre de résultats demandés à chaque recherche.
const SEARCH_LIMIT: usize = 8;
/// Variables de pm2 (un programme Node) qui font planter Deno/Node lancés par yt-dlp (« Failed to open
/// IPC channel from NODE_CHANNEL_FD »).
const INHERITED_NODE_IPC: [&str; 2] = ["NODE_CHANNEL_FD", "NODE_CHANNEL_SERIALIZATION_MODE"];
const AUDIO_SUFFIXES: [&str; 9] = [".m4a", ".mp3", ".opus", ".ogg", ".webm", ".aac", ".flac", ".wav", ".mp4"];
/// Fin du message de YouTube quand il prend le visiteur pour un robot.
const BOT_WALL_MARKER: &str = "not a bot";

#[derive(Debug)]
pub struct DownloadError {
    pub message: String,
    /// Toutes les tentatives ont buté sur le mur anti-bot : le problème vient de la session YouTube
    /// (cookies), pas du morceau.
    pub bot_wall: bool,
    /// Dernière erreur de yt-dlp (`__cause__` de Python) : c'est elle qui explique l'échec à l'admin.
    pub cause: Option<String>,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn fail(message: &str) -> DownloadError {
    DownloadError { message: message.to_owned(), bot_wall: false, cause: None }
}

/// Une tentative de téléchargement : YouTube casse régulièrement l'un ou l'autre de ses clients ;
/// ce qui échoue avec le client par défaut passe très souvent avec « tv », et inversement.
struct Attempt {
    label: &'static str,
    player_client: &'static [&'static str],
    drop_cookies: bool,
    broad_format: bool,
}

const YOUTUBE_ATTEMPTS: [Attempt; 4] = [
    Attempt { label: "client par défaut", player_client: &[], drop_cookies: false, broad_format: false },
    Attempt { label: "client tv", player_client: &["tv"], drop_cookies: false, broad_format: false },
    Attempt { label: "client web_safari", player_client: &["web_safari", "mweb"], drop_cookies: false, broad_format: false },
    Attempt { label: "sans cookies", player_client: &[], drop_cookies: true, broad_format: true },
];
/// Hors YouTube (SoundCloud) : ni mur anti-bot ni clients à alterner. Une seule tentative.
const DIRECT_ATTEMPTS: [Attempt; 1] = [Attempt { label: "direct", player_client: &[], drop_cookies: true, broad_format: false }];
/// Un client YouTube pour le flux direct.
struct LiveClient {
    player_client: &'static [&'static str],
    drop_cookies: bool,
}
/// Clients essayés pour le flux direct. Le premier ne lance aucun moteur JavaScript et ne demande qu'une réponse à YouTube :
/// deux à quatre fois plus rapide que les autres quand il passe (il ne sait pas se servir des cookies).
const LIVE_CLIENTS: [LiveClient; 4] = [
    LiveClient { player_client: &["visionos"], drop_cookies: true },
    LiveClient { player_client: &[], drop_cookies: false },
    LiveClient { player_client: &["tv"], drop_cookies: false },
    LiveClient { player_client: &["web_safari", "mweb"], drop_cookies: false },
];
/// Fichier m4a servi d'un bloc (`https`) de préférence : les autres sont des listes de fragments.
const LIVE_FORMAT: &str = "bestaudio[ext=m4a][protocol=https]/bestaudio[acodec^=mp4a][protocol=https]/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]";
/// Un essai qui n'a rien donné après ce délai est doublé par le suivant.
const LIVE_HEDGE: Duration = Duration::from_millis(2500);
/// Essais simultanés au plus, pour un même titre.
const MAX_LIVE_RACE: usize = 2;
const LIVE_PROBE_EVERY: Duration = Duration::from_secs(3600);

/// Sélecteur de flux : le m4a quand il existe (lu nativement, pas de ré-encodage). `broad` : n'importe
/// quoi plutôt que d'échouer.
fn format_selector(quality: &str, broad: bool) -> &'static str {
    if broad {
        "bestaudio/best/bestaudio*"
    } else if quality == "standard" {
        "bestaudio[abr<=128][ext=m4a]/bestaudio[abr<=128]/bestaudio/best"
    } else {
        "bestaudio[ext=m4a]/bestaudio/best"
    }
}

fn is_youtube(url: &str) -> bool {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)^https?://(?:[\w-]+\.)*(?:youtube\.com|youtu\.be)(?:[/?#]|$)").unwrap());
    RE.is_match(url)
}

/// Adresse complète : un identifiant nu est une vidéo YouTube.
pub fn source_url(source: &str) -> String {
    if source.contains("://") { source.to_owned() } else { format!("https://www.youtube.com/watch?v={source}") }
}

pub struct Ytdlp {
    binary: PathBuf,
    ffmpeg: String,
    runtimes: Vec<(String, PathBuf)>,
    /// Client du dernier flux direct trouvé, et dernier essai du plus rapide.
    live_best: AtomicUsize,
    live_probed: std::sync::Mutex<Option<Instant>>,
}

/// Chemin de ffmpeg : `FFMPEG_PATH`, sinon le PATH (yt-dlp exige un chemin réel, pas le nom nu).
pub fn resolve_ffmpeg() -> String {
    std::env::var("FFMPEG_PATH").ok().filter(|p| !p.trim().is_empty()).or_else(|| find_in_path("ffmpeg").map(|p| p.display().to_string())).unwrap_or_else(|| "ffmpeg".into())
}

/// Exécutable du PATH.
fn find_in_path(name: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?).flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}")))).find(|p| p.is_file())
}

impl Ytdlp {
    /// `binary` : `YTDLP_PATH`, sinon le `yt-dlp` du venv du dépôt, sinon celui du PATH.
    pub fn locate(root: &Path, ffmpeg: &str) -> Option<Self> {
        let venv = ["Scripts", "bin"].iter().flat_map(|d| ["yt-dlp.exe", "yt-dlp"].map(|n| root.join(".venv").join(d).join(n))).find(|p| p.is_file());
        let binary = std::env::var_os("YTDLP_PATH").map(PathBuf::from).or(venv).or_else(|| find_in_path("yt-dlp"))?;
        // Moteurs JavaScript : celui livré avec le venv (Deno), puis Node, Bun, QuickJS s'ils existent.
        let beside = binary.parent().and_then(|d| ["deno.exe", "deno"].iter().map(|n| d.join(n)).find(|p| p.is_file()));
        let mut runtimes: Vec<(String, PathBuf)> = Vec::new();
        if let Some(deno) = beside.or_else(|| find_in_path("deno")) {
            runtimes.push(("deno".into(), deno));
        }
        for (name, exe) in [("node", "node"), ("bun", "bun"), ("quickjs", "qjs")] {
            if let Some(p) = find_in_path(exe) {
                runtimes.push((name.into(), p));
            }
        }
        Some(Ytdlp { binary, ffmpeg: ffmpeg.to_owned(), runtimes, live_best: AtomicUsize::new(0), live_probed: Default::default() })
    }

    fn command(&self, cookies: Option<&Path>, drop_cookies: bool, clients: &[&str]) -> Command {
        self.command_skipping(cookies, drop_cookies, clients, None)
    }

    /// `skip` : ce que l'extracteur YouTube n'a pas à télécharger. (Une seule option pour tout : la seconde effacerait la première.)
    fn command_skipping(&self, cookies: Option<&Path>, drop_cookies: bool, clients: &[&str], skip: Option<&str>) -> Command {
        let mut cmd = Command::new(&self.binary);
        for name in INHERITED_NODE_IPC {
            cmd.env_remove(name);
        }
        cmd.stdin(Stdio::null()).kill_on_drop(true).env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
        for (name, path) in &self.runtimes {
            cmd.arg("--js-runtimes").arg(format!("{name}:{}", path.display()));
        }
        // Le script qui résout les défis YouTube vient de `yt-dlp-ejs` ; s'il manque ou ne correspond pas à la
        // version installée, yt-dlp va chercher la version officielle plutôt que d'abandonner tous les formats.
        cmd.args(["--remote-components", "ejs:github", "--quiet", "--no-warnings"]);
        match cookies.filter(|_| !drop_cookies) {
            Some(file) => cmd.arg("--cookies").arg(file),
            None => &mut cmd,
        };
        let args: Vec<String> = (!clients.is_empty()).then(|| format!("player_client={}", clients.join(","))).into_iter().chain(skip.map(|s| format!("skip={s}"))).collect();
        if !args.is_empty() {
            cmd.arg("--extractor-args").arg(format!("youtube:{}", args.join(";")));
        }
        cmd
    }

    /// Lance la commande ; renvoie sortie standard et erreur standard (texte), ou le message d'erreur.
    async fn run(mut cmd: Command, limit: Duration) -> Result<(String, String), String> {
        let output = timeout(limit, cmd.output()).await.map_err(|_| "délai dépassé".to_owned())?.map_err(|e| e.to_string())?;
        let (out, err) = (String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned());
        if output.status.success() { Ok((out, err)) } else { Err(err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("échec de yt-dlp").trim().to_owned()) }
    }

    /// Recherche (`ytsearchN:` ou `scsearchN:`), sans télécharger : entrées « à plat » (identifiant, titre,
    /// chaîne, durée, miniature). Échec : liste vide (journalisé), comme le Python.
    pub async fn search(&self, prefix: &str, query: &str, cookies: Option<&Path>) -> Vec<Value> {
        let mut cmd = self.command(cookies, prefix != "ytsearch", &[]);
        cmd.args(["--skip-download", "--flat-playlist", "--dump-single-json", "--socket-timeout", "20"]).arg(format!("{prefix}{SEARCH_LIMIT}:{query}"));
        match Self::run(cmd, Duration::from_secs(90)).await {
            Ok((out, _)) => serde_json::from_str::<Value>(&out).ok().and_then(|d| d.get("entries").and_then(Value::as_array).cloned()).unwrap_or_default(),
            Err(e) => {
                tracing::warn!("Recherche yt-dlp échouée pour {query:?}: {e}");
                Vec::new()
            }
        }
    }

    /// Repli quand YouTube Music ne trouve rien : la recherche YouTube de yt-dlp, qui emprunte le même
    /// chemin que le téléchargement (si elle répond, le morceau est téléchargeable).
    pub async fn search_youtube(&self, query: &str, cookies: Option<&Path>) -> Vec<Candidate> {
        self.search("ytsearch", query, cookies)
            .await
            .iter()
            .filter_map(|e| {
                let id = e.get("id").and_then(Value::as_str).filter(|i| !i.is_empty())?;
                let s = |k: &str| e.get(k).and_then(Value::as_str).filter(|v| !v.is_empty());
                Some(Candidate {
                    video_id: id.to_owned(),
                    title: s("title").unwrap_or("").to_owned(),
                    artist: s("channel").or(s("uploader")).unwrap_or("").to_owned(),
                    album: None,
                    duration_seconds: e.get("duration").and_then(Value::as_f64).filter(|d| *d != 0.0).map(|d| d as i64),
                    cover_url: e.get("thumbnails").and_then(Value::as_array).and_then(|t| t.last()).and_then(|t| t.get("url")).and_then(Value::as_str).map(str::to_owned),
                    is_song: false,
                    video_type: None,
                    artist_id: None,
                    platform: "youtube".into(),
                    url: None,
                })
            })
            .collect()
    }

    /// Playlist YouTube « à plat » (`extract_flat`) : le dictionnaire de la playlist, entrées comprises.
    pub async fn playlist_flat(&self, playlist_id: &str) -> Result<Value, String> {
        let mut cmd = self.command(None, true, &[]);
        cmd.args(["--skip-download", "--flat-playlist", "--dump-single-json", "--socket-timeout", "15"]).arg(format!("https://www.youtube.com/playlist?list={playlist_id}"));
        let (out, _) = Self::run(cmd, Duration::from_secs(120)).await?;
        serde_json::from_str(&out).map_err(|e| e.to_string())
    }

    /// Recherche YouTube « brute » (`ytsearchN:`), à plat : titres, chaînes, durées.
    pub async fn search_flat(&self, query: &str, limit: usize) -> Result<Value, String> {
        let mut cmd = self.command(None, true, &[]);
        cmd.args(["--skip-download", "--flat-playlist", "--dump-single-json", "--socket-timeout", "20", "--"]).arg(format!("ytsearch{limit}:{query}"));
        let (out, _) = Self::run(cmd, Duration::from_secs(60)).await?;
        serde_json::from_str(&out).map_err(|e| e.to_string())
    }

    /// Version de yt-dlp installée.
    pub async fn version(&self) -> Option<String> {
        let mut cmd = Command::new(&self.binary);
        for name in INHERITED_NODE_IPC {
            cmd.env_remove(name);
        }
        cmd.arg("--version").stdin(Stdio::null()).kill_on_drop(true);
        Self::run(cmd, Duration::from_secs(30)).await.ok().map(|(out, _)| out.trim().to_owned()).filter(|v| !v.is_empty())
    }

    /// Essai : yt-dlp trouve-t-il un flux audio pour cette vidéo ? (avec une copie des cookies : yt-dlp réécrit son fichier.)
    pub async fn selftest(&self, url: &str, cookies: Option<&Path>) -> (bool, String) {
        let copy = cookies.and_then(|c| {
            let tmp = tempfile::Builder::new().prefix("sona-selftest-").suffix(".txt").tempfile().ok()?;
            std::fs::copy(c, tmp.path()).ok()?;
            Some(tmp)
        });
        let mut cmd = self.command(copy.as_ref().map(|t| t.path()), false, &[]);
        cmd.args(["--skip-download", "--no-playlist", "--dump-single-json", "--socket-timeout", "20"]).arg(url);
        let outcome = Self::run(cmd, Duration::from_secs(180)).await;
        drop(copy);
        match outcome {
            Err(e) => (false, e.replace("ERROR: ", "").trim().lines().next().unwrap_or("").chars().take(300).collect()),
            Ok((out, _)) => {
                let info: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
                let audio = info.get("formats").and_then(Value::as_array).into_iter().flatten().filter(|f| f.get("acodec").and_then(Value::as_str).is_some_and(|a| a != "none") && f.get("url").and_then(Value::as_str).is_some_and(|u| !u.is_empty())).count();
                if audio == 0 { (false, "aucun format audio renvoyé".into()) } else { (true, format!("{audio} formats audio")) }
            }
        }
    }

    /// Métadonnées d'une vidéo (sans télécharger), sans cookies : comme `providers/youtube.get_video_info`.
    pub async fn info(&self, url: &str) -> Result<Value, String> {
        let mut cmd = self.command(None, true, &[]);
        cmd.args(["--skip-download", "--no-playlist", "--dump-single-json", "--socket-timeout", "15"]).arg(url);
        let (out, _) = Self::run(cmd, Duration::from_secs(90)).await?;
        serde_json::from_str(&out).map_err(|e| e.to_string())
    }

    /// Flux audio direct de `url` (adresse + en-têtes à renvoyer), pour lire avant la fin du téléchargement.
    ///
    /// Les clients sont essayés à partir du dernier qui a répondu. `hurry` (quelqu'un attend le son) : si le premier traîne,
    /// le suivant part en parallèle et le premier flux trouvé l'emporte ; sinon (préparation d'avance), un à la fois.
    pub async fn live_stream(&self, url: &str, cookies: Option<&Path>, hurry: bool) -> Option<LiveStream> {
        let order = self.live_order();
        let mut waiting = order.into_iter();
        let mut running = FuturesUnordered::new();
        let mut last_error = None;
        running.extend(waiting.next().map(|i| self.live_attempt(url, cookies, i)));
        loop {
            let full = !hurry || running.len() >= MAX_LIVE_RACE || waiting.len() == 0;
            let outcome = tokio::select! {
                done = running.next() => done,
                () = tokio::time::sleep(LIVE_HEDGE), if !full => {
                    running.extend(waiting.next().map(|i| self.live_attempt(url, cookies, i)));
                    continue;
                }
            };
            match outcome {
                Some((i, Ok(mut found))) => {
                    self.live_best.store(i, Ordering::Relaxed);
                    found.client = i;
                    return Some(found);
                }
                Some((_, Err(e))) => last_error = Some(e),
                None => {}
            }
            if running.is_empty() {
                match waiting.next() {
                    Some(i) => running.push(self.live_attempt(url, cookies, i)),
                    None => break,
                }
            }
        }
        if let Some(e) = last_error {
            tracing::info!("Pas de flux direct pour {url} : {e}");
        }
        None
    }

    /// Ordre des clients : le dernier qui a répondu d'abord. Le plus rapide (sans moteur JavaScript) est retenté en tête
    /// une fois par heure : YouTube le bloque et le débloque au fil des semaines.
    fn live_order(&self) -> Vec<usize> {
        let best = self.live_best.load(Ordering::Relaxed);
        let first = {
            let mut probed = self.live_probed.lock().unwrap();
            if best != 0 && probed.is_none_or(|at| at.elapsed() > LIVE_PROBE_EVERY) {
                *probed = Some(Instant::now());
                0
            } else {
                best
            }
        };
        let mut order = vec![first];
        order.extend([best].into_iter().chain(0..LIVE_CLIENTS.len()).filter(|i| *i != first));
        let mut seen = std::collections::HashSet::new();
        order.retain(|i| seen.insert(*i));
        order
    }

    /// Le flux trouvé par ce client a été refusé au moment de le lire : on commencera par un autre.
    pub fn demote_live(&self, client: usize) {
        let _ = self.live_best.compare_exchange(client, (client + 1) % LIVE_CLIENTS.len(), Ordering::Relaxed, Ordering::Relaxed);
        if client == 0 {
            *self.live_probed.lock().unwrap() = Some(Instant::now());
        }
    }

    async fn live_attempt(&self, url: &str, cookies: Option<&Path>, index: usize) -> (usize, Result<LiveStream, String>) {
        (index, self.live_with(url, cookies, &LIVE_CLIENTS[index]).await)
    }

    async fn live_with(&self, url: &str, cookies: Option<&Path>, client: &LiveClient) -> Result<LiveStream, String> {
        // Chaque essai a sa copie des cookies : yt-dlp réécrit son fichier en partant, et deux essais peuvent finir ensemble.
        let copy = cookies.filter(|_| !client.drop_cookies).and_then(|c| {
            let tmp = tempfile::Builder::new().prefix("sona-flux-").suffix(".txt").tempfile().ok()?;
            std::fs::copy(c, tmp.path()).ok()?;
            Some(tmp)
        });
        // Les listes de flux HLS et DASH ne se relaient pas : inutile de les télécharger.
        let mut cmd = self.command_skipping(copy.as_ref().map(|t| t.path()), client.drop_cookies, client.player_client, Some("hls,dash,translated_subs"));
        cmd.args(["--skip-download", "--no-playlist", "--dump-single-json", "-f", LIVE_FORMAT, "--socket-timeout", "15"]).arg(url);
        let (out, _) = Self::run(cmd, Duration::from_secs(60)).await?;
        let info: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
        let direct = info.get("url").and_then(Value::as_str).filter(|u| !u.is_empty());
        let ext_ok = matches!(info.get("ext").and_then(Value::as_str), Some("m4a" | "mp4")) || info.get("acodec").and_then(Value::as_str).is_some_and(|a| a.starts_with("mp4a"));
        let (Some(direct), true) = (direct, ext_ok) else { return Err("aucun flux m4a".into()) };
        let headers = info
            .get("http_headers")
            .and_then(Value::as_object)
            .map(|h| h.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("accept-encoding")).filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect())
            .unwrap_or_default();
        Ok(LiveStream { url: direct.to_owned(), headers, client: 0 })
    }

    /// Télécharge l'audio de `source` dans `work_dir` (dossier propre à ce téléchargement), en cascade de
    /// clients. Renvoie le fichier produit (m4a ou mp3).
    pub async fn download(&self, source: &str, work_dir: &Path, stem: &str, quality: &str, format_pref: &str, cookies: Option<&Path>) -> Result<PathBuf, DownloadError> {
        let url = source_url(source);
        let attempts: &[Attempt] = if is_youtube(&url) { &YOUTUBE_ATTEMPTS } else { &DIRECT_ATTEMPTS };
        let codec = if format_pref == "mp3" { "mp3" } else { "m4a" };
        let template = work_dir.join(format!("{stem}.%(ext)s"));
        let (mut last_error, mut bot_walls) = (String::new(), 0);
        for (i, attempt) in attempts.iter().enumerate() {
            let mut cmd = self.command(cookies, attempt.drop_cookies, attempt.player_client);
            cmd.args(["-f", format_selector(quality, attempt.broad_format), "--ffmpeg-location", &self.ffmpeg, "-x", "--audio-format", codec, "--audio-quality", "0"])
                .args(["--no-progress", "--no-playlist", "--socket-timeout", "20", "--retries", "3", "-o"])
                .arg(&template)
                .arg(&url);
            match Self::run(cmd, Duration::from_secs(600)).await {
                Ok(_) => return find_output(&work_dir.join(format!("{stem}.{codec}"))),
                Err(e) => {
                    if e.to_lowercase().contains(BOT_WALL_MARKER) {
                        bot_walls += 1;
                    }
                    tracing::warn!("Téléchargement de {source} : tentative {}/{} ({}) échouée: {e}", i + 1, attempts.len(), attempt.label);
                    last_error = e;
                    if i + 1 < attempts.len() {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
        }
        tracing::debug!("dernière erreur : {last_error}");
        Err(DownloadError { message: "Téléchargement audio impossible.".into(), bot_wall: bot_walls == attempts.len(), cause: Some(last_error) })
    }
}

pub struct LiveStream {
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// Client qui l'a trouvé (voir `demote_live`).
    pub client: usize,
}

/// Retrouve le fichier produit : le nom exact dépend du post-traitement ffmpeg, on liste donc le dossier
/// de travail (unique à ce téléchargement) plutôt que de deviner. Le fichier au format demandé prime ;
/// sinon le plus récent.
pub fn find_output(expected: &Path) -> Result<PathBuf, DownloadError> {
    if expected.exists() {
        return Ok(expected.to_owned());
    }
    let dir = expected.parent().filter(|d| d.is_dir()).ok_or_else(|| fail("Fichier audio introuvable après téléchargement."))?;
    let audio: Vec<(PathBuf, std::time::SystemTime)> = std::fs::read_dir(dir)
        .map_err(|_| fail("Fichier audio introuvable après téléchargement."))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            AUDIO_SUFFIXES.iter().any(|s| name.ends_with(s)) && !name.ends_with(".part")
        })
        .map(|p| {
            let t = p.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            (p, t)
        })
        .collect();
    let ext = expected.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let converted: Vec<&(PathBuf, std::time::SystemTime)> = audio.iter().filter(|(p, _)| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.to_lowercase() == ext)).collect();
    let pool: Vec<&(PathBuf, std::time::SystemTime)> = if converted.is_empty() { audio.iter().collect() } else { converted };
    pool.into_iter().max_by_key(|(_, t)| *t).map(|(p, _)| p.clone()).ok_or_else(|| fail("Fichier audio introuvable après téléchargement."))
}

/// Appels réels (`cargo test live_ytdlp -- --ignored --nocapture`) : recherche YouTube et flux direct.
#[cfg(all(test, unix))]
mod race {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Un faux yt-dlp dont la réponse dépend du client demandé.
    fn fake(dir: &Path, cases: &str) -> Ytdlp {
        let binary = dir.join("yt-dlp");
        std::fs::write(&binary, format!("#!/bin/sh\necho \"$*\" >> {}/appels\ncase \"$*\" in\n{cases}\nesac\n", dir.display())).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        Ytdlp { binary, ffmpeg: "ffmpeg".into(), runtimes: vec![], live_best: AtomicUsize::new(0), live_probed: Default::default() }
    }
    fn found(name: &str) -> String {
        format!("echo '{{\"url\":\"https://x/{name}\",\"ext\":\"m4a\",\"http_headers\":{{\"User-Agent\":\"ua\",\"Accept-Encoding\":\"gzip\"}}}}'")
    }
    fn calls(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("appels")).unwrap().lines().map(str::to_owned).collect()
    }

    #[tokio::test]
    async fn le_client_rapide_suffit_quand_il_repond() {
        let dir = tempfile::tempdir().unwrap();
        let y = fake(dir.path(), &format!("*visionos*) {} ;;\n*) {} ;;", found("rapide"), found("lent")));
        let live = y.live_stream("https://youtu.be/a", None, true).await.unwrap();
        assert_eq!((live.url.as_str(), live.client), ("https://x/rapide", 0));
        assert_eq!(live.headers, [("User-Agent".to_owned(), "ua".to_owned())]);
        let calls = calls(dir.path());
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("youtube:player_client=visionos;skip=hls,dash,translated_subs"), "{}", calls[0]);
    }

    /// Bloqué : le suivant prend le relais, et c'est par lui qu'on commence ensuite.
    #[tokio::test]
    async fn on_retient_le_client_qui_a_repondu() {
        let dir = tempfile::tempdir().unwrap();
        let y = fake(dir.path(), &format!("*visionos*) echo 'Sign in to confirm you are not a bot' >&2; exit 1 ;;\n*) {} ;;", found("defaut")));
        assert_eq!(y.live_stream("https://youtu.be/a", None, true).await.unwrap().client, 1);
        // Le client rapide a droit à un essai par heure, pas plus.
        assert_eq!(y.live_stream("https://youtu.be/b", None, true).await.unwrap().client, 1);
        let before = calls(dir.path()).len();
        assert_eq!(y.live_stream("https://youtu.be/c", None, true).await.unwrap().client, 1);
        assert_eq!(calls(dir.path()).len(), before + 1);
    }

    /// Un client qui traîne est doublé, et le plus rapide des deux gagne.
    #[tokio::test]
    async fn un_client_lent_est_double() {
        let dir = tempfile::tempdir().unwrap();
        let y = fake(dir.path(), &format!("*visionos*) sleep 20 ;;\n*) {} ;;", found("defaut")));
        let started = Instant::now();
        assert_eq!(y.live_stream("https://youtu.be/a", None, true).await.unwrap().url, "https://x/defaut");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn un_flux_refuse_fait_changer_de_client() {
        let dir = tempfile::tempdir().unwrap();
        let y = fake(dir.path(), "*) exit 1 ;;");
        y.demote_live(0);
        assert_eq!(y.live_order(), [1, 0, 2, 3]);
        y.demote_live(0); // déjà fait : sans effet
        assert_eq!(y.live_order(), [1, 0, 2, 3]);
    }
}

#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "réseau"]
    async fn live_ytdlp() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned();
        let ytdlp = Ytdlp::locate(&root, &resolve_ffmpeg()).expect("yt-dlp introuvable");
        let cookies = root.join("data/cookies.txt");
        let cookies = cookies.is_file().then_some(cookies);
        let found = ytdlp.search_youtube("Blender Big Buck Bunny", cookies.as_deref()).await;
        println!("RECHERCHE {} résultats", found.len());
        for c in found.iter().take(3) {
            println!("  {} | {} | {} | {:?}s", c.video_id, c.title, c.artist, c.duration_seconds);
        }
        let live = ytdlp.live_stream("https://www.youtube.com/watch?v=aqz-KE-bpKQ", cookies.as_deref(), true).await.expect("flux direct");
        println!("FLUX direct {} octets d'adresse, {} en-têtes, hôte {}", live.url.len(), live.headers.len(), live.url.split('/').nth(2).unwrap_or(""));
        let range = reqwest::Client::new().get(&live.url).header("Range", "bytes=0-99").headers((&live.headers.iter().cloned().collect::<std::collections::HashMap<_, _>>()).try_into().unwrap()).send().await.unwrap();
        println!("RANGE {} {:?} {:?}", range.status(), range.headers().get("content-range"), range.headers().get("content-type"));
    }
}
