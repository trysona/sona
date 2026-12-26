//! Karaoké (`app/services/karaoke.py`) : file des séparations voix / instru, cache des pistes, état.
//!
//! Deux passes : « fast » pour chanter au plus vite, puis « hq » qui remplace les pistes rapides. Une seule séparation à la fois, dans
//! un processus en priorité basse (`nice`) avec un délai maximum ; ordre : le titre écouté, les suivants, les passes fines, la nuit.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::{Notify, oneshot},
};

use crate::{app::AppState, config::Settings, playback, separation};

pub const STEMS: [&str; 2] = ["vocals", "instrumental"];
/// De la meilleure à la moins bonne.
pub const QUALITIES: [&str; 2] = ["hq", "fast"];
// Plus petit = plus urgent.
pub const NOW: u8 = 0;
pub const UPCOMING: u8 = 1;
const REFINE: u8 = 2;
const NIGHT: u8 = 3;
const MAX_QUEUE: usize = 30;
const FAILURE_TTL: Duration = Duration::from_secs(3600);
const TIMEOUT: Duration = Duration::from_secs(25 * 60);
const NIGHT_HOURS: std::ops::Range<u32> = 2..7;
const NIGHT_TRACKS: usize = 10;

type Key = (String, String, &'static str);

struct Job {
    priority: u8,
    order: u64,
    status: &'static str,
    progress: f64,
    error: Option<String>,
    failed_at: Option<Instant>,
    preempted: bool,
    cancelled: bool,
    /// Comptes qui l'attendent (vide : séparation de nuit).
    users: BTreeSet<i64>,
}

#[derive(Default)]
struct Queue {
    jobs: HashMap<Key, Job>,
    order: u64,
    running: Option<Key>,
    /// Arrête le processus de calcul en cours.
    stop: Option<oneshot::Sender<()>>,
    working: bool,
}

#[derive(Default)]
pub struct Karaoke {
    queue: Mutex<Queue>,
    wake: Arc<Notify>,
}

fn safe(text: &str) -> String {
    let kept: String = text.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(100).collect();
    if kept.is_empty() { "track".into() } else { kept }
}

/// Passe fine : noms d'origine (pistes séparées avant les deux passes).
pub fn stem_path(settings: &Settings, source: &str, source_id: &str, stem: &str, quality: &str) -> PathBuf {
    let tag = if quality == "hq" { String::new() } else { format!("_{quality}") };
    settings.karaoke_dir.join(format!("{}_{}{tag}_{stem}.m4a", safe(source), safe(source_id)))
}

/// Meilleure qualité dont les deux pistes sont prêtes.
pub fn ready_quality(settings: &Settings, source: &str, source_id: &str) -> Option<&'static str> {
    QUALITIES.into_iter().find(|q| STEMS.iter().all(|stem| stem_path(settings, source, source_id, stem, q).is_file()))
}

fn delete(settings: &Settings, source: &str, source_id: &str, quality: &str) {
    for stem in STEMS {
        let _ = std::fs::remove_file(stem_path(settings, source, source_id, stem, quality));
    }
}

/// Titre auquel appartient une piste (ses deux qualités ensemble).
fn title_key(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let base = stem.rsplit_once('_').map_or(stem, |p| p.0);
    QUALITIES.iter().find_map(|q| base.strip_suffix(&format!("_{q}"))).unwrap_or(base).to_owned()
}

/// Supprime les titres les moins récemment écoutés (toutes leurs pistes ensemble) jusqu'à repasser sous `limit` octets.
fn prune(directory: &Path, limit: u64, keep: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(directory) else { return 0 };
    let mut groups: HashMap<String, Vec<(PathBuf, u64, SystemTime)>> = HashMap::new();
    for entry in entries.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "m4a")) {
        if let Ok(meta) = entry.metadata() {
            groups.entry(title_key(&entry.path())).or_default().push((entry.path(), meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        }
    }
    let mut total: u64 = groups.values().flatten().map(|f| f.1).sum();
    let mut oldest: Vec<(String, Vec<(PathBuf, u64, SystemTime)>)> = groups.into_iter().collect();
    oldest.sort_by_key(|(_, files)| files.iter().map(|f| f.2).max());
    let mut removed = 0;
    for (base, files) in oldest {
        if total <= limit {
            break;
        }
        if base == keep {
            continue;
        }
        for (path, size, _) in files {
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
        removed += 1;
    }
    removed
}

impl Queue {
    fn rank(job: &Job) -> (u8, u64) {
        (job.priority, job.order)
    }

    fn pending(&self) -> usize {
        self.jobs.values().filter(|j| j.status == "queued").count()
    }

    fn next(&self) -> Option<Key> {
        self.jobs.iter().filter(|(_, j)| j.status == "queued").min_by_key(|(_, j)| Self::rank(j)).map(|(k, _)| k.clone())
    }

    fn job_state(&self, key: &Key) -> Option<Value> {
        let job = self.jobs.get(key)?;
        let mut out = json!({"status": job.status, "progress": (job.progress * 1000.0).round_ties_even() / 1000.0, "quality": key.2});
        if job.status == "queued" {
            let ahead = self.jobs.values().filter(|o| o.status == "queued" && Self::rank(o) < Self::rank(job)).count();
            out["ahead"] = json!(ahead + usize::from(self.running.is_some()));
        }
        if let Some(error) = &job.error {
            out["error"] = json!(error);
        }
        Some(out)
    }

    /// État d'un titre pour l'app : absent, en file, en cours, prêt, échec.
    fn status(&self, ready: Option<&'static str>, source: &str, source_id: &str) -> Value {
        let key = |q: &'static str| (source.to_owned(), source_id.to_owned(), q);
        if let Some(quality) = ready {
            let mut out = json!({"status": "ready", "progress": 1.0, "quality": quality});
            if quality == "fast" && self.jobs.get(&key("hq")).is_some_and(|j| j.status != "failed") {
                out["refining"] = self.job_state(&key("hq")).unwrap_or(Value::Null);
            }
            return out;
        }
        // La passe rapide si elle est demandée (elle arrivera en premier), sinon la passe fine (préparée la nuit).
        self.job_state(&key("fast")).or_else(|| self.job_state(&key("hq"))).unwrap_or_else(|| json!({"status": "absent", "progress": 0.0, "available": true}))
    }

    fn ensure_job(&mut self, key: Key, priority: u8, user: Option<i64>) {
        let failed = self.jobs.get(&key).filter(|j| j.status == "failed").map(|j| j.failed_at);
        if let Some(at) = failed {
            if at.is_some_and(|at| at.elapsed() < FAILURE_TTL) {
                return;
            }
            self.jobs.remove(&key);
        }
        match self.jobs.get_mut(&key) {
            Some(job) => {
                if priority < job.priority {
                    job.priority = priority;
                    if job.status == "queued" {
                        self.order += 1;
                        job.order = self.order;
                    }
                }
                job.users.extend(user);
            }
            None => {
                self.order += 1;
                let job = Job { priority, order: self.order, status: "queued", progress: 0.0, error: None, failed_at: None, preempted: false, cancelled: false, users: user.into_iter().collect() };
                self.jobs.insert(key, job);
                // Au-delà, les demandes les moins urgentes sont oubliées : l'app les redemandera.
                let mut waiting: Vec<(Key, (u8, u64))> = self.jobs.iter().filter(|(_, j)| j.status == "queued").map(|(k, j)| (k.clone(), Self::rank(j))).collect();
                waiting.sort_by_key(|w| w.1);
                for (key, _) in waiting.into_iter().skip(MAX_QUEUE) {
                    self.jobs.remove(&key);
                }
            }
        }
    }

    fn preempt(&mut self) {
        if let Some(job) = self.running.as_ref().and_then(|k| self.jobs.get_mut(k)) {
            job.preempted = true;
        }
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }

    /// Met un titre en file (ou le fait remonter). Demandé pour être chanté : passe rapide d'abord, puis la fine s'il est chanté
    /// maintenant ; préparé la nuit : directement la fine.
    fn request(&mut self, ready: Option<&'static str>, source: &str, source_id: &str, priority: u8, user: Option<i64>) {
        let key = |q: &'static str| (source.to_owned(), source_id.to_owned(), q);
        match ready {
            Some("hq") => return,
            Some(_) => {
                if priority == NOW || priority >= NIGHT {
                    self.ensure_job(key("hq"), priority.max(REFINE), user);
                }
            }
            None if priority >= NIGHT => self.ensure_job(key("hq"), priority, user),
            None => self.ensure_job(key("fast"), priority, user),
        }
        // Un titre à chanter maintenant ne patiente pas derrière une passe fine ou une séparation de nuit.
        let slow = self.running.as_ref().filter(|k| !(k.0 == source && k.1 == source_id)).and_then(|k| self.jobs.get(k)).is_some_and(|j| j.priority >= REFINE);
        if priority == NOW && slow {
            self.preempt();
        }
    }

    /// Titres suivants de la file de l'app : ceux demandés avant par ce compte et qui n'en font plus partie sont retirés.
    fn forget_upcoming(&mut self, user: i64, wanted: &[(String, String)]) {
        self.jobs.retain(|key, job| {
            if job.status == "queued" && job.priority == UPCOMING && job.users.contains(&user) && !wanted.iter().any(|(s, i)| *s == key.0 && *i == key.1) {
                job.users.remove(&user);
                return !job.users.is_empty();
            }
            true
        });
    }

    fn info(&self, user: i64) -> Map<String, Value> {
        let running = self.running.as_ref().and_then(|k| self.jobs.get(k).map(|j| {
            json!({"source": k.0, "source_id": k.1, "quality": k.2, "progress": (j.progress * 1000.0).round_ties_even() / 1000.0, "mine": j.users.contains(&user)})
        }));
        let mut out = Map::new();
        out.insert("queued".into(), json!(self.pending()));
        out.insert("mine".into(), json!(self.jobs.values().filter(|j| j.status == "queued" && j.users.contains(&user)).count()));
        out.insert("running".into(), running.unwrap_or(Value::Null));
        out
    }

    /// Vide sa file (toute la file pour un administrateur) ; renvoie le nombre de séparations retirées.
    fn clear(&mut self, user: i64, is_admin: bool) -> usize {
        let mut removed = 0;
        let keys: Vec<Key> = self.jobs.keys().cloned().collect();
        for key in keys {
            let Some(job) = self.jobs.get_mut(&key) else { continue };
            if !(is_admin || job.users.contains(&user)) {
                continue;
            }
            job.users.remove(&user);
            if !job.users.is_empty() && !is_admin {
                continue; // un autre compte l'attend encore
            }
            if self.running.as_ref() == Some(&key) {
                job.cancelled = true;
                self.preempt();
            } else {
                self.jobs.remove(&key);
            }
            removed += 1;
        }
        removed
    }
}

impl Karaoke {
    pub fn status(&self, settings: &Settings, source: &str, source_id: &str) -> Value {
        self.queue.lock().unwrap().status(ready_quality(settings, source, source_id), source, source_id)
    }

    /// « Mauvaise version ? » : les pistes venaient du mauvais enregistrement.
    pub fn forget(&self, settings: &Settings, source: &str, source_id: &str) {
        let mut q = self.queue.lock().unwrap();
        for quality in QUALITIES {
            delete(settings, source, source_id, quality);
        }
        let running = q.running.clone();
        q.jobs.retain(|k, _| !(k.0 == source && k.1 == source_id) || running.as_ref() == Some(k));
    }

    pub fn info(&self, user: i64) -> Map<String, Value> {
        self.queue.lock().unwrap().info(user)
    }

    pub fn clear(&self, user: i64, is_admin: bool) -> usize {
        self.queue.lock().unwrap().clear(user, is_admin)
    }
}

/// Met le titre en file et renvoie son état ; le calcul n'a jamais lieu dans la requête.
pub fn request(s: &AppState, user: i64, source: &str, source_id: &str, priority: u8) -> Value {
    let ready = ready_quality(&s.settings, source, source_id);
    s.karaoke.queue.lock().unwrap().request(ready, source, source_id, priority, (priority < NIGHT).then_some(user));
    ensure_worker(s);
    s.karaoke.status(&s.settings, source, source_id)
}

pub fn prepare_upcoming(s: &AppState, user: i64, tracks: &[(String, String)]) -> Vec<Value> {
    s.karaoke.queue.lock().unwrap().forget_upcoming(user, tracks);
    tracks
        .iter()
        .map(|(source, source_id)| {
            let mut out = request(s, user, source, source_id, UPCOMING);
            out["source"] = json!(source);
            out["source_id"] = json!(source_id);
            out
        })
        .collect()
}

fn ensure_worker(s: &AppState) {
    let start = {
        let mut q = s.karaoke.queue.lock().unwrap();
        !std::mem::replace(&mut q.working, true)
    };
    s.karaoke.wake.notify_one();
    if start {
        tokio::spawn(work(s.clone()));
    }
}

/// Une séparation à la fois, la plus urgente d'abord.
async fn work(s: AppState) {
    loop {
        // Le verrou est rendu avant toute attente.
        let next = {
            let mut q = s.karaoke.queue.lock().unwrap();
            q.next().map(|key| {
                let job = q.jobs.get_mut(&key).expect("séparation en file");
                (job.status, job.progress, job.error, job.preempted) = ("running", 0.0, None, false);
                let (stop, stopped) = oneshot::channel();
                (q.running, q.stop) = (Some(key.clone()), Some(stop));
                (key, stopped)
            })
        };
        let Some((key, stopped)) = next else {
            s.karaoke.wake.notified().await;
            continue;
        };
        let result = process(&s, &key, stopped).await;
        finish(&s, &key, result);
    }
}

fn finish(s: &AppState, key: &Key, result: Result<(), String>) {
    let mut q = s.karaoke.queue.lock().unwrap();
    (q.running, q.stop) = (None, None);
    let order = q.order + 1;
    let Some(job) = q.jobs.get_mut(key) else { return };
    if job.preempted {
        if job.cancelled {
            q.jobs.remove(key);
        } else {
            tracing::info!("Karaoké : séparation de {}:{} reportée (titre plus urgent)", key.0, key.1);
            (job.status, job.progress, job.order) = ("queued", 0.0, order);
            q.order = order;
        }
        return;
    }
    match result {
        Err(e) => {
            tracing::info!("Karaoké : échec ({}) pour {}:{} — {e}", key.2, key.0, key.1);
            (job.status, job.error, job.failed_at) = ("failed", Some(e), Some(Instant::now()));
        }
        Ok(()) => {
            let (priority, cancelled, users) = (job.priority, job.cancelled, job.users.clone());
            q.jobs.remove(key);
            if key.2 == "hq" {
                delete(&s.settings, &key.0, &key.1, "fast"); // la passe fine remplace les pistes rapides
            } else if priority == NOW && !cancelled {
                // Titre chanté : la passe fine suit, quand la file des titres à chanter est vide.
                let refine = (key.0.clone(), key.1.clone(), "hq");
                q.ensure_job(refine.clone(), REFINE, None);
                if let Some(job) = q.jobs.get_mut(&refine) {
                    job.users.extend(users);
                }
            }
        }
    }
}

/// Le fichier du titre, depuis le cache de lecture — téléchargé et vérifié au besoin, comme pour l'écouter.
async fn source_audio(s: &AppState, source: &str, source_id: &str) -> Result<PathBuf, String> {
    if source == "exclusive" {
        return crate::routes::exclusive_audio(s, source_id).await;
    }
    let (path, _) = playback::ensure_file(s, source, source_id, "best", "auto", (0, true)).await.map_err(|f| f.1)?;
    Ok(path.into())
}

static MODEL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Le modèle sur disque, téléchargé la première fois (publications d'UVR), taille vérifiée.
async fn ensure_model(s: &AppState, spec: &separation::ModelSpec) -> Result<PathBuf, String> {
    let path = s.settings.models_dir.join(spec.file);
    let complete = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.len() == spec.size);
    if complete(&path) {
        return Ok(path);
    }
    let _one = MODEL_LOCK.lock().await;
    if complete(&path) {
        return Ok(path);
    }
    let failed = |e: String| format!("Modèle de séparation impossible à télécharger : {e}");
    tokio::fs::create_dir_all(&s.settings.models_dir).await.map_err(|e| failed(e.to_string()))?;
    let partial = path.with_extension("onnx.part");
    tracing::info!("Karaoké : téléchargement du modèle {}", spec.file);
    let download = async {
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(30)).read_timeout(Duration::from_secs(120)).build().map_err(|e| e.to_string())?;
        let mut resp = client.get(format!("{}{}", separation::MODEL_URL, spec.file)).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())?;
        let mut out = tokio::fs::File::create(&partial).await.map_err(|e| e.to_string())?;
        let mut written = 0;
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url().to_string())? {
            written += chunk.len() as u64;
            if written > spec.size {
                break;
            }
            out.write_all(&chunk).await.map_err(|e| e.to_string())?;
        }
        out.flush().await.map_err(|e| e.to_string())
    };
    if let Err(e) = download.await {
        let _ = std::fs::remove_file(&partial);
        return Err(failed(e));
    }
    if !complete(&partial) {
        let _ = std::fs::remove_file(&partial);
        return Err("Modèle de séparation incomplet : nouvel essai plus tard.".into());
    }
    tokio::fs::rename(&partial, &path).await.map_err(|e| failed(e.to_string()))?;
    Ok(path)
}

async fn process(s: &AppState, key: &Key, mut stopped: oneshot::Receiver<()>) -> Result<(), String> {
    let spec = separation::model(key.2).ok_or("modèle inconnu")?;
    let prepare = async {
        let audio = source_audio(s, &key.0, &key.1).await?;
        Ok::<_, String>((audio, ensure_model(s, spec).await?))
    };
    // Interrompu pendant le téléchargement : on abandonne tout de suite.
    let (audio, model) = tokio::select! {
        ready = prepare => ready?,
        _ = &mut stopped => return Err("interrompue".into()),
    };
    tokio::fs::create_dir_all(&s.settings.karaoke_dir).await.map_err(|e| e.to_string())?;
    let vocals = stem_path(&s.settings, &key.0, &key.1, "vocals", key.2);
    let instrumental = stem_path(&s.settings, &key.0, &key.1, "instrumental", key.2);
    let started = Instant::now();

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // `nice -n 19` : le calcul ne prend que le temps processeur que le serveur laisse libre.
    let mut cmd = if cfg!(unix) {
        let mut c = tokio::process::Command::new("nice");
        c.args(["-n", "19"]).arg(&exe);
        c
    } else {
        tokio::process::Command::new(&exe)
    };
    if let Some(library) = separation::onnx_library(&s.settings.root) {
        cmd.env("ORT_DYLIB_PATH", library);
    }
    cmd.arg("separate").arg(&audio).arg(&vocals).arg(&instrumental).arg(&model).arg(key.2).arg(&s.settings.ffmpeg_path).arg(s.settings.karaoke_threads.to_string());
    cmd.env("OMP_NUM_THREADS", s.settings.karaoke_threads.to_string()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("Séparation impossible : {e}"))?;
    let (stdout, stderr) = (child.stdout.take().expect("sortie"), child.stderr.take().expect("erreurs"));
    let progress = async {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(f) = line.strip_prefix("progress ").and_then(|v| v.trim().parse::<f64>().ok()) {
                if let Some(job) = s.karaoke.queue.lock().unwrap().jobs.get_mut(key) {
                    job.progress = f.clamp(0.0, 1.0);
                }
            }
        }
    };
    let errors = async {
        let (mut lines, mut kept) = (BufReader::new(stderr).lines(), Vec::<String>::new());
        while let Ok(Some(line)) = lines.next_line().await {
            kept.push(line);
            if kept.len() > 20 {
                kept.remove(0);
            }
        }
        kept
    };
    let run = async { tokio::join!(progress, errors, child.wait()) };
    let outcome = tokio::select! {
        done = tokio::time::timeout(TIMEOUT, run) => done.map_err(|_| "Séparation trop longue, abandonnée."),
        _ = &mut stopped => Err("interrompue"),
    };
    let remove = || {
        for path in [&vocals, &instrumental] {
            let _ = std::fs::remove_file(path);
        }
    };
    // Le processus encore vivant est tué quand `child` est abandonné (`kill_on_drop`).
    let (_, log, status) = match outcome {
        Ok(done) => done,
        Err(e) => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            remove();
            return Err(e.into());
        }
    };
    if !status.is_ok_and(|s| s.success()) {
        remove();
        // Les erreurs connues arrivent par une ligne « erreur … » ; sinon la dernière ligne.
        let cause = log.iter().rev().find_map(|l| l.strip_prefix("erreur ")).or_else(|| log.iter().rev().map(String::as_str).find(|l| !l.trim().is_empty())).unwrap_or("arrêt inattendu");
        return Err(format!("Séparation impossible : {}", cause.chars().take(200).collect::<String>()));
    }
    tracing::info!("Karaoké : {}:{} séparé ({}) en {} s", key.0, key.1, key.2, started.elapsed().as_secs());
    let keep = format!("{}_{}", safe(&key.0), safe(&key.1));
    prune(&s.settings.karaoke_dir, s.settings.karaoke_cache_max_mb * 1024 * 1024, &keep);
    Ok(())
}

/// Chaque nuit, les titres les plus écoutés des 30 derniers jours sont préparés en passe fine.
pub async fn run_nightly(s: AppState) {
    let mut last = None;
    loop {
        let now = chrono::Local::now();
        let night = (NIGHT_HOURS.contains(&chrono::Timelike::hour(&now))).then(|| now.date_naive());
        if night.is_some() && night != last {
            last = night;
            queue_top_tracks(&s).await;
        }
        tokio::time::sleep(Duration::from_secs(15 * 60)).await;
    }
}

async fn queue_top_tracks(s: &AppState) {
    let since = crate::stats::to_utc_iso(&(chrono::Utc::now() - chrono::Duration::days(30)));
    let top = match crate::repo::plays_top_tracks(&s.db, &since, (NIGHT_TRACKS * 3) as i64).await {
        Ok(t) => t,
        Err(e) => {
            tracing::info!("Karaoké : préparation de nuit impossible — {e}");
            return;
        }
    };
    let mut queued = 0;
    for (source, source_id) in top {
        if queued >= NIGHT_TRACKS {
            break;
        }
        let known = s.karaoke.queue.lock().unwrap().jobs.keys().any(|k| k.0 == source && k.1 == source_id);
        if known || ready_quality(&s.settings, &source, &source_id) == Some("hq") {
            continue;
        }
        request(s, 0, &source, &source_id, NIGHT);
        queued += 1;
    }
    if queued > 0 {
        tracing::info!("Karaoké : {queued} titre(s) les plus écoutés en file pour la nuit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: &str, quality: &'static str) -> Key {
        ("deezer".into(), id.into(), quality)
    }

    #[test]
    fn priorites_preemption_et_menage_de_la_file() {
        let mut q = Queue::default();
        q.request(None, "deezer", "1", UPCOMING, Some(7));
        q.request(None, "deezer", "2", NOW, Some(7));
        assert_eq!(q.next(), Some(key("2", "fast")));
        assert_eq!(q.status(None, "deezer", "1")["ahead"], 1);
        // Une passe fine en cours est interrompue par un titre à chanter maintenant.
        q.request(Some("fast"), "deezer", "3", NOW, Some(8));
        let (stop, mut stopped) = oneshot::channel();
        (q.running, q.stop) = (Some(key("3", "hq")), Some(stop));
        q.jobs.get_mut(&key("3", "hq")).unwrap().status = "running";
        assert_eq!(q.status(Some("fast"), "deezer", "3")["refining"]["status"], "running");
        q.request(None, "deezer", "4", NOW, Some(7));
        assert!(stopped.try_recv().is_ok() && q.jobs[&key("3", "hq")].preempted);
        // La file de l'app a changé : ses anciens « à venir » partent, ceux des autres restent.
        q.forget_upcoming(7, &[]);
        assert!(!q.jobs.contains_key(&key("1", "fast")));
        // Vider sa file ne touche pas à celle des autres ; un administrateur vide tout.
        assert_eq!(q.clear(7, false), 2);
        assert_eq!(q.info(8)["running"]["mine"], true);
        assert_eq!(q.clear(1, true), 1);
        assert!(q.jobs[&key("3", "hq")].cancelled);
        assert_eq!(q.status(None, "deezer", "9"), json!({"status": "absent", "progress": 0.0, "available": true}));
    }

    #[test]
    fn menage_des_pistes() {
        assert_eq!(title_key(Path::new("deezer_1_fast_vocals.m4a")), "deezer_1");
        assert_eq!(title_key(Path::new("deezer_1_instrumental.m4a")), "deezer_1");
        let dir = std::env::temp_dir().join(format!("sona-kar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a_1_vocals.m4a", "a_1_instrumental.m4a", "a_2_vocals.m4a"] {
            std::fs::write(dir.join(name), vec![0u8; 100]).unwrap();
        }
        assert_eq!(prune(&dir, 150, "a_2"), 1);
        assert!(dir.join("a_2_vocals.m4a").exists() && !dir.join("a_1_vocals.m4a").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
