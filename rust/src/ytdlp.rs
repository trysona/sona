//! `yt-dlp` en sous-processus : recherche (YouTube, SoundCloud), résolution du flux direct et
//! téléchargement audio en cascade de clients YouTube (`app/services/{resolver,downloader,live_stream,
//! ytdlp_runtime}.py`). Mêmes options que le Python (qui passait par l'API de la bibliothèque).

// Pas encore branché à une route : le groupe lecture bascule d'un bloc (étape 3b suite).
#![allow(dead_code)]

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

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
/// Clients essayés pour le flux direct.
const LIVE_CLIENTS: [&[&str]; 3] = [&[], &["tv"], &["web_safari", "mweb"]];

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
        Some(Ytdlp { binary, ffmpeg: ffmpeg.to_owned(), runtimes })
    }

    fn command(&self, cookies: Option<&Path>, drop_cookies: bool, clients: &[&str]) -> Command {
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
        if !clients.is_empty() {
            cmd.arg("--extractor-args").arg(format!("youtube:player_client={}", clients.join(",")));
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
    pub async fn live_stream(&self, url: &str, cookies: Option<&Path>) -> Option<LiveStream> {
        let mut last_error = None;
        for clients in LIVE_CLIENTS {
            let mut cmd = self.command(cookies, false, clients);
            cmd.args(["--skip-download", "--no-playlist", "--dump-single-json", "-f", "bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]", "--socket-timeout", "15"]).arg(url);
            let info: Value = match Self::run(cmd, Duration::from_secs(90)).await {
                Ok((out, _)) => match serde_json::from_str(&out) {
                    Ok(v) => v,
                    Err(e) => {
                        last_error = Some(e.to_string());
                        continue;
                    }
                },
                Err(e) => {
                    last_error = Some(e);
                    continue;
                }
            };
            let direct = info.get("url").and_then(Value::as_str).filter(|u| !u.is_empty());
            let ext_ok = matches!(info.get("ext").and_then(Value::as_str), Some("m4a" | "mp4")) || info.get("acodec").and_then(Value::as_str).is_some_and(|a| a.starts_with("mp4a"));
            if let (Some(direct), true) = (direct, ext_ok) {
                let headers = info
                    .get("http_headers")
                    .and_then(Value::as_object)
                    .map(|h| h.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("accept-encoding")).filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect())
                    .unwrap_or_default();
                return Some(LiveStream { url: direct.to_owned(), headers });
            }
        }
        if let Some(e) = last_error {
            tracing::info!("Pas de flux direct pour {url} : {e}");
        }
        None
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
        let live = ytdlp.live_stream("https://www.youtube.com/watch?v=aqz-KE-bpKQ", cookies.as_deref()).await.expect("flux direct");
        println!("FLUX direct {} octets d'adresse, {} en-têtes, hôte {}", live.url.len(), live.headers.len(), live.url.split('/').nth(2).unwrap_or(""));
        let range = reqwest::Client::new().get(&live.url).header("Range", "bytes=0-99").headers((&live.headers.iter().cloned().collect::<std::collections::HashMap<_, _>>()).try_into().unwrap()).send().await.unwrap();
        println!("RANGE {} {:?} {:?}", range.status(), range.headers().get("content-range"), range.headers().get("content-type"));
    }
}
