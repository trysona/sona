//! Onglet iPhone (port de iphone.js) : installer et renouveler Sona sur l'iPhone.
//! Le travail (compte Apple, signature, câble / Wi-Fi) reste fait par `sona-iphone`
//! (desktop/iphone, déjà en Rust), piloté en JSON, une ligne par message.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::updater::compare_versions;
use crate::App;

const SOURCE_URL: &str = "https://github.com/trysona/sona/releases/latest/download/source.json";
const BUNDLE_ID: &str = "com.sona.encre";
const APP_ID: &str = "sona";
const DAY: f64 = 86_400_000.0;

type Reply = Sender<Result<Value, String>>;

pub struct Iphone {
    model: Mutex<Value>,
    helper: Mutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<u64, Reply>>,
    seq: AtomicU64,
    auto_busy: AtomicBool,
    auto_installed: Mutex<HashSet<String>>,
}

impl Default for Iphone {
    fn default() -> Self {
        Iphone {
            model: Mutex::new(json!({
                "available": true, "status": { "active": null, "profiles": [], "busy": false },
                "devices": [], "devicesError": null, "icloud": false, "apps": [], "latest": null,
                "lastCheck": null, "checking": false, "scanning": false, "busy": null,
                "progress": null, "twoFactor": null, "error": null, "auto": true,
            })),
            helper: Mutex::default(),
            pending: Mutex::default(),
            seq: AtomicU64::new(0),
            auto_busy: AtomicBool::new(false),
            auto_installed: Mutex::default(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn this(app: &AppHandle) -> &Iphone {
    &app.state::<App>().inner().iphone
}

#[cfg(feature = "embed_iphone")]
const EMBEDDED: &[u8] = include_bytes!("../../desktop/iphone/target/release/sona-iphone.exe");

/// Le module livré dans l'exécutable, écrit une fois par version dans le dossier local de l'app.
fn embedded(app: &AppHandle) -> Option<PathBuf> {
    #[cfg(feature = "embed_iphone")]
    {
        let dir = app.path().app_local_data_dir().ok()?.join("bin");
        let file = dir.join(format!("sona-iphone-{}.exe", app.package_info().version));
        if std::fs::metadata(&file).map(|m| m.len()).ok() != Some(EMBEDDED.len() as u64) {
            std::fs::create_dir_all(&dir).ok()?;
            for old in std::fs::read_dir(&dir).ok()?.flatten() {
                let _ = std::fs::remove_file(old.path());
            }
            let tmp = file.with_extension("tmp");
            std::fs::write(&tmp, EMBEDDED).ok()?;
            std::fs::rename(&tmp, &file).ok()?;
        }
        return Some(file);
    }
    #[allow(unreachable_code)]
    {
        let _ = app;
        None
    }
}

fn helper_path(app: &AppHandle) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.parent()?.join("sona-iphone.exe");
    let mut candidates = vec![beside];
    candidates.extend(embedded(app));
    // Pendant le développement : le module compilé dans desktop/iphone, ou celui donné.
    if cfg!(feature = "inspect") {
        candidates.extend(std::env::var_os("SONA_IPHONE_EXE").map(PathBuf::from));
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../desktop/iphone/target/release/sona-iphone.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn snapshot(app: &AppHandle) -> Value {
    let mut model = lock(&this(app).model).clone();
    model["now"] = crate::now_ms().into();
    model
}

fn push(app: &AppHandle) {
    let _ = app.emit("desktop:iphone", snapshot(app));
}

fn update(app: &AppHandle, values: Value) {
    {
        let mut model = lock(&this(app).model);
        if let Value::Object(values) = values {
            for (k, v) in values {
                model[k.as_str()] = v;
            }
        }
    }
    push(app);
}

fn field(app: &AppHandle, key: &str) -> Value {
    lock(&this(app).model)[key].clone()
}

// ── Programme d'aide ───────────────────────────────────────────────────

fn start(app: &AppHandle) -> Result<(), String> {
    let mut helper = lock(&this(app).helper);
    if helper.is_some() {
        return Ok(());
    }
    let missing = "Le module iPhone n'est pas inclus dans cette version de Sona.";
    let exe = helper_path(app).ok_or(missing)?;
    let dir = crate::data_dir(app).join("iphone");
    let _ = std::fs::create_dir_all(&dir);
    let mut child = Command::new(exe)
        .env("SONA_IPHONE_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .map_err(|_| missing)?;
    *helper = child.stdin.take();
    let output = child.stdout.take().ok_or(missing)?;
    let app = app.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str::<Value>(line.trim()) {
                on_message(&app, message);
            }
        }
        // Programme parti : les demandes en cours sont refusées au lieu d'attendre sans fin.
        let _ = child.wait();
        lock(&this(&app).helper).take();
        for (_, reply) in lock(&this(&app).pending).drain() {
            let _ = reply.send(Err("Le module iPhone s'est arrêté. Réessaie.".into()));
        }
        update(&app, json!({ "busy": null, "progress": null, "twoFactor": null }));
    });
    Ok(())
}

fn on_message(app: &AppHandle, mut message: Value) {
    match message["event"].as_str() {
        Some("2fa") => {
            message["receivedAt"] = crate::now_ms().into();
            update(app, json!({ "twoFactor": message }));
        }
        Some("signed-in") => update(app, json!({ "twoFactor": null })),
        Some("progress") => update(app, json!({ "progress": { "phase": message["phase"], "progress": message["progress"] } })),
        Some(_) => {}
        None => {
            let Some(reply) = message["id"].as_u64().and_then(|id| lock(&this(app).pending).remove(&id)) else { return };
            let _ = reply.send(if message["ok"] == true {
                Ok(message["result"].take())
            } else {
                Err(message["error"].as_str().unwrap_or("Erreur").to_string())
            });
        }
    }
}

fn call(app: &AppHandle, cmd: &str, args: Value) -> Result<Value, String> {
    start(app)?;
    let iphone = this(app);
    let id = iphone.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let mut message = json!({ "id": id, "cmd": cmd });
    if let (Some(m), Value::Object(args)) = (message.as_object_mut(), args) {
        m.extend(args);
    }
    let (tx, rx) = channel();
    lock(&iphone.pending).insert(id, tx);
    let written = lock(&iphone.helper).as_mut().is_some_and(|stdin| writeln!(stdin, "{message}").is_ok());
    if !written {
        lock(&iphone.pending).remove(&id);
        return Err("Le module iPhone s'est arrêté. Réessaie.".into());
    }
    rx.recv().unwrap_or_else(|_| Err("Le module iPhone s'est arrêté. Réessaie.".into()))
}

// ── Lecture de l'état ──────────────────────────────────────────────────

/// Le compte actif peut installer sans rien redemander.
fn can_install(status: &Value) -> bool {
    status["profiles"].as_array().into_iter().flatten().find(|p| p["active"] == true).is_some_and(|p| {
        let truthy = |v: &Value| !matches!(v, Value::Null | Value::Bool(false)) && v.as_i64() != Some(0);
        (truthy(&p["connected"]) || truthy(&p["remembered"])) && !truthy(&p["pausedFor"])
    })
}

fn refresh(app: &AppHandle, devices: bool) {
    if field(app, "available") != true {
        return;
    }
    // Même fichier que celui que cherche sona-iphone (local_anisette.rs).
    let icloud = std::env::var_os("ProgramFiles(x86)")
        .is_some_and(|d| PathBuf::from(d).join(r"Common Files\Apple\Internet Services\AOSKit.dll").exists());
    update(app, json!({ "icloud": icloud }));
    let scan = devices && field(app, "scanning") != true;
    if scan {
        update(app, json!({ "scanning": true }));
    }
    std::thread::scope(|scope| {
        scope.spawn(|| {
            if let Ok(status) = call(app, "status", json!({})) {
                lock(&this(app).model)["status"] = status;
            }
        });
        scope.spawn(|| {
            if let Ok(Value::Array(apps)) = call(app, "apps", json!({})) {
                lock(&this(app).model)["apps"] = apps.into_iter().filter(|a| a["id"] == APP_ID).collect();
            }
        });
        if scan {
            scope.spawn(|| {
                let result = call(app, "devices", json!({}));
                let mut model = lock(&this(app).model);
                match result {
                    Ok(list) => {
                        model["devices"] = list;
                        model["devicesError"] = Value::Null;
                    }
                    Err(e) => {
                        model["devices"] = json!([]);
                        model["devicesError"] = e.into();
                    }
                }
                model["scanning"] = false.into();
            });
        }
    });
    push(app);
}

/// La dernière version iOS publiée dans la source SideStore.
fn latest_from(source: &Value) -> Value {
    let apps = source["apps"].as_array();
    let entry = apps.and_then(|a| a.iter().find(|x| x["bundleIdentifier"] == BUNDLE_ID).or(a.first()));
    let Some(entry) = entry else { return Value::Null };
    let v = entry["versions"].get(0).cloned().unwrap_or_else(|| {
        json!({ "version": entry["version"], "downloadURL": entry["downloadURL"], "size": entry["size"] })
    });
    if v["downloadURL"].as_str().is_none_or(str::is_empty) {
        return Value::Null;
    }
    json!({ "version": v["version"], "url": v["downloadURL"], "size": v["size"], "notes": v["localizedDescription"], "date": v["date"] })
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    tauri::async_runtime::block_on(async {
        let response = reqwest::get(url).await.map_err(|e| format!("Téléchargement impossible : {e}"))?;
        if !response.status().is_success() {
            return Err(format!("Téléchargement impossible (code {}).", response.status().as_u16()));
        }
        response.bytes().await.map(|b| b.to_vec()).map_err(|e| format!("Téléchargement impossible : {e}"))
    })
}

fn check_latest(app: &AppHandle) -> Value {
    update(app, json!({ "checking": true }));
    let latest = fetch(SOURCE_URL).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|s| latest_from(&s));
    match &latest {
        Some(latest) => update(app, json!({ "latest": latest, "lastCheck": crate::now_ms(), "checking": false })),
        None => update(app, json!({ "checking": false })),
    }
    latest.unwrap_or(Value::Null)
}

fn latest_or_check(app: &AppHandle) -> Option<(String, String)> {
    let mut latest = field(app, "latest");
    if latest.is_null() {
        latest = check_latest(app);
    }
    Some((latest["version"].as_str().unwrap_or_default().into(), latest["url"].as_str()?.into()))
}

/// Une mise à jour existe pour cette installation : (version, adresse).
fn update_for(latest: &Value, installed: &Value) -> Option<(String, String)> {
    let (new, old) = (latest["version"].as_str()?, installed["version"].as_str()?);
    compare_versions(new, old).is_gt().then(|| (new.to_string(), latest["url"].as_str().unwrap_or_default().to_string()))
}

// ── Actions ────────────────────────────────────────────────────────────

/// Opération longue : une seule à la fois, progression suivie.
fn operation(app: &AppHandle, label: &str, run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    {
        let mut model = lock(&this(app).model);
        if !model["busy"].is_null() {
            return Err("Une opération iPhone est déjà en cours.".into());
        }
        model["busy"] = label.into();
    }
    update(app, json!({ "error": null, "progress": null }));
    let result = run();
    if let Err(e) = &result {
        update(app, json!({ "error": e }));
    }
    update(app, json!({ "busy": null, "progress": null, "twoFactor": null }));
    refresh(app, false);
    result
}

fn device_name(app: &AppHandle, udid: &str) -> Value {
    let model = lock(&this(app).model);
    let find = |list: &str, key: &str| {
        model[list].as_array().into_iter().flatten().find(|d| d["udid"] == udid).map(|d| d[key].clone()).filter(|v| !v.is_null())
    };
    find("devices", "name").or_else(|| find("apps", "deviceName")).unwrap_or(Value::Null)
}

fn install(app: &AppHandle, udid: &str, key: &str, source: &str) -> Result<(), String> {
    let mut args = json!({ "app": APP_ID, "name": "Sona", "udid": udid, "deviceName": device_name(app, udid) });
    args[key] = source.into();
    operation(app, "Installation de Sona…", || call(app, "sideload", args).map(drop))
}

fn installed_app(app: &AppHandle, udid: &str) -> Value {
    field(app, "apps").as_array().into_iter().flatten().find(|a| a["udid"] == udid).cloned().unwrap_or(Value::Null)
}

fn toast(app: &AppHandle, title: &str, body: &str) {
    crate::shell::notify(app, title, body);
}

/// Montre un fichier dans l'Explorateur.
pub fn reveal(path: &std::path::Path) {
    let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

fn log_file(app: &AppHandle) -> Option<PathBuf> {
    let file = crate::data_dir(app).join("iphone").join("logs").join("iphone.log");
    file.exists().then_some(file)
}

/// Une action de l'onglet (bloquante : à appeler hors du fil de l'interface).
pub fn action(app: &AppHandle, name: &str, args: &Value) -> Result<Value, String> {
    let text = |key: &str| args[key].as_str().unwrap_or_default().to_string();
    let udid = text("udid");
    let no_latest = "Impossible de trouver la dernière version de Sona pour iPhone. Vérifie ta connexion Internet.";
    match name {
        "refresh" => refresh(app, true),
        "check" => {
            check_latest(app);
            refresh(app, true);
            return Ok(snapshot(app));
        }
        "login" => operation(app, "Connexion au compte Apple…", || {
            let status = call(app, "login", json!({ "email": args["email"], "password": args["password"], "remember": args["remember"] == true }))?;
            lock(&this(app).model)["status"] = status;
            Ok(())
        })?,
        "twoFactor" => return call(app, "two_factor", json!({ "response": args["response"] })),
        "switch" | "forget" => {
            let status = call(app, name, json!({ "email": args["email"] }))?;
            update(app, json!({ "status": status }));
        }
        "resetDevice" => {
            call(app, "reset_device", json!({}))?;
            refresh(app, false);
        }
        "setWifi" => {
            call(app, "set_wifi", json!({ "udid": udid, "enabled": args["enabled"] == true }))?;
            refresh(app, true);
        }
        "install" => {
            let (version, url) = latest_or_check(app).ok_or(no_latest)?;
            install(app, &udid, "ipaUrl", &url)?;
            toast(app, &format!("Sona {version} est sur l'iPhone"), "Première fois ? Sur l'iPhone : Réglages › Général › VPN et gestion de l'appareil › fais confiance à ton compte Apple.");
        }
        "installFile" => {
            let file = text("file");
            if !file.to_ascii_lowercase().ends_with(".ipa") {
                return Err("Choisis un fichier .ipa.".into());
            }
            install(app, &udid, "ipaPath", &file)?;
        }
        "renew" => {
            let ipa = installed_app(app, &udid)["ipa"].as_str().map(str::to_string);
            let ipa = ipa.ok_or("Le fichier de Sona n'a pas été gardé sur ce PC : réinstalle-la.")?;
            install(app, &udid, "ipaPath", &ipa)?;
            toast(app, "Sona renouvelée", "7 jours de plus sur l'iPhone.");
        }
        "update" => {
            let (version, url) = latest_or_check(app).ok_or("Aucune mise à jour trouvée.")?;
            install(app, &udid, "ipaUrl", &url)?;
            toast(app, &format!("Sona {version} installée"), "L'iPhone est à jour.");
        }
        // La dernière app iPhone dans Téléchargements, pour Sideloadly, AltServer ou SideStore.
        "saveIpa" => {
            let (version, url) = latest_or_check(app).ok_or(no_latest)?;
            let version: String = version.chars().filter(|c| c.is_alphanumeric() || "._-".contains(*c)).collect();
            let file = app.path().download_dir().map_err(|e| e.to_string())?.join(format!("Sona-{version}.ipa"));
            std::fs::write(&file, fetch(&url)?).map_err(|e| format!("Écriture impossible : {e}"))?;
            reveal(&file);
            return Ok(file.to_string_lossy().into_owned().into());
        }
        "forgetApp" => {
            call(app, "app_forget", json!({ "app": APP_ID, "udid": udid }))?;
            refresh(app, false);
        }
        "setAuto" => {
            let on = args["auto"] == true;
            app.state::<App>().settings.set("iphoneAuto", on);
            update(app, json!({ "auto": on }));
            if on {
                let app = app.clone();
                std::thread::spawn(move || auto_pass(&app));
            }
        }
        "logs" => return Ok(log_file(app).map(|f| f.to_string_lossy().into_owned().into()).unwrap_or(Value::Null)),
        _ => return Err("Action inconnue".into()),
    }
    Ok(Value::Null)
}

pub fn show_logs(app: &AppHandle) -> bool {
    log_file(app).inspect(|f| reveal(f)).is_some()
}

// ── Mode automatique ───────────────────────────────────────────────────

/// Pour chaque iPhone suivi, joignable et autorisé : installe la nouvelle
/// version, sinon renouvelle à 2 jours de la fin ; sinon rappel la veille.
fn auto_pass(app: &AppHandle) {
    let iphone = this(app);
    if field(app, "available") != true || iphone.auto_busy.swap(true, Ordering::SeqCst) {
        return;
    }
    refresh(app, true);
    if field(app, "apps").as_array().is_some_and(|a| !a.is_empty()) {
        check_latest(app);
        announce_updates(app);
        if field(app, "auto") == true && field(app, "busy").is_null() && can_install(&field(app, "status")) {
            let reachable = reachable(app);
            let mut apps = field(app, "apps").as_array().cloned().unwrap_or_default();
            apps.sort_by(|a, b| a["expiresAt"].as_f64().unwrap_or(0.0).total_cmp(&b["expiresAt"].as_f64().unwrap_or(0.0)));
            let latest = field(app, "latest");
            for a in apps {
                let Some(udid) = a["udid"].as_str().filter(|u| reachable.contains(*u)) else { continue };
                let place = a["deviceName"].as_str().map(|n| format!("Sur {n}, automatiquement."));
                let due = a["expiresAt"].as_f64().is_some_and(|e| (e - crate::now_ms() as f64) / DAY <= 2.0);
                let new = update_for(&latest, &a).filter(|(v, _)| lock(&iphone.auto_installed).insert(format!("{udid}:{v}")));
                if let Some((version, url)) = new {
                    // Apple a refusé ou l'iPhone est parti : on réessaiera plus tard.
                    if install(app, udid, "ipaUrl", &url).is_err() {
                        break;
                    }
                    toast(app, &format!("Sona {version} installée sur l'iPhone"), place.as_deref().unwrap_or("Automatiquement."));
                } else if let (true, Some(ipa)) = (due, a["ipa"].as_str()) {
                    if install(app, udid, "ipaPath", ipa).is_err() {
                        break;
                    }
                    toast(app, "Sona renouvelée sur l'iPhone", "7 jours de plus, automatiquement.");
                }
            }
        }
        remind_expiring(app);
    }
    iphone.auto_busy.store(false, Ordering::SeqCst);
}

fn reachable(app: &AppHandle) -> HashSet<String> {
    field(app, "devices")
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["trusted"] == true)
        .filter_map(|d| d["udid"].as_str().map(str::to_string))
        .collect()
}

/// Nouvelle version iOS, annoncée une fois (si elle n'est pas installée toute seule).
fn announce_updates(app: &AppHandle) {
    let latest = field(app, "latest");
    let apps = field(app, "apps");
    let Some((version, _)) = apps.as_array().into_iter().flatten().find_map(|a| update_for(&latest, a)) else { return };
    let settings = &app.state::<App>().settings;
    if settings.str("iphoneAnnounced") == version {
        return;
    }
    settings.set("iphoneAnnounced", version.clone());
    if !(field(app, "auto") == true && can_install(&field(app, "status"))) {
        toast(app, &format!("Sona {version} pour iPhone est disponible"), "Ouvre l'onglet iPhone de Sona pour l'installer.");
    }
}

/// Expire dans moins de 24 h sans avoir pu être renouvelée : un rappel par échéance.
fn remind_expiring(app: &AppHandle) {
    let now = crate::now_ms() as f64;
    let settings = &app.state::<App>().settings;
    let mut reminded: Vec<Value> = settings.get("iphoneReminded").as_array().cloned().unwrap_or_default();
    let reachable = reachable(app);
    let mut changed = false;
    for a in field(app, "apps").as_array().into_iter().flatten() {
        let Some(expires) = a["expiresAt"].as_f64().filter(|e| *e > now && *e - now <= DAY) else { continue };
        let udid = a["udid"].as_str().unwrap_or_default();
        let key = Value::from(format!("{udid}:{}", a["expiresAt"]));
        if reminded.contains(&key) {
            continue;
        }
        let hours = ((expires - now) / 3_600_000.0).round().max(1.0);
        let place = a["deviceName"].as_str().unwrap_or("ton iPhone");
        let body = if reachable.contains(udid) {
            "Ouvre l'onglet iPhone de Sona pour la renouveler.".to_string()
        } else {
            format!("Branche {place} (ou mets-le sur le même Wi-Fi que ce PC) pour que Sona la renouvelle.")
        };
        toast(app, &format!("Sona expire dans {hours} h sur {place}"), &body);
        reminded.push(key);
        changed = true;
    }
    if changed {
        let from = reminded.len().saturating_sub(30);
        settings.set("iphoneReminded", reminded.split_off(from));
    }
}

pub fn init(app: &AppHandle) {
    let auto = app.state::<App>().settings.get("iphoneAuto") != false;
    let available = helper_path(app).is_some();
    {
        let mut model = lock(&this(app).model);
        model["auto"] = auto.into();
        model["available"] = available.into();
    }
    if !available {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            auto_pass(&app);
            std::thread::sleep(Duration::from_secs(30 * 60));
        }
    });
}

/// Fermer l'entrée du module le fait s'arrêter.
pub fn stop(app: &AppHandle) {
    lock(&this(app).helper).take();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_sidestore_et_compte() {
        let source = json!({ "apps": [
            { "bundleIdentifier": "autre" },
            { "bundleIdentifier": BUNDLE_ID, "versions": [{ "version": "2.5.234", "downloadURL": "https://x/sona.ipa", "size": 12 }] },
        ] });
        let latest = latest_from(&source);
        assert_eq!(latest["url"], "https://x/sona.ipa");
        assert_eq!(update_for(&latest, &json!({ "version": "2.5.9" })).unwrap().0, "2.5.234");
        assert!(update_for(&latest, &json!({ "version": "2.5.234" })).is_none());
        assert!(latest_from(&json!({})).is_null());
        assert!(can_install(&json!({ "profiles": [{ "active": true, "remembered": true, "pausedFor": null }] })));
        assert!(!can_install(&json!({ "profiles": [{ "active": true, "connected": true, "pausedFor": 600 }] })));
    }
}
