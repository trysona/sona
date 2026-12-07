//! Vérifie que les cookies YouTube ouvrent encore une session connectée (`app/services/youtube_session.py`) : on demande à YouTube
//! lui-même (sa page d'accueil dit `"LOGGED_IN": true|false`). Utile après avoir renvoyé de nouveaux cookies depuis l'app.

use std::{
    path::Path,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use regex::Regex;

use crate::{app::AppState, playback::notify_admins};

const HOME_URL: &str = "https://www.youtube.com/";
/// Le marqueur arrive dans les ~60 premiers Ko d'une page d'environ 1 Mo.
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;
/// Rappel tant que l'état ne change pas : assez espacé pour ne pas harceler, assez fréquent pour qu'une session morte ne passe pas un week-end.
const REMINDER: Duration = Duration::from_secs(12 * 60 * 60);
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:130.0) Gecko/20100101 Firefox/130.0";

static LOGGED_IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""LOGGED_IN"\s*:\s*(true|false)"#).unwrap());

struct State {
    /// Dernier état connu (`None` : jamais vérifié).
    last_known: Option<bool>,
    last_alert: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { last_known: None, last_alert: None });

pub fn last_known() -> Option<bool> {
    STATE.lock().unwrap().last_known
}

const HOW_TO_REEXPORT: &str = "À refaire depuis le PC :\n1. Ouvre une fenêtre de navigation privée et connecte-toi sur youtube.com avec le compte du bot.\n2. Dans cette fenêtre, avec l'extension « Get cookies.txt LOCALLY », exporte les cookies de ce site uniquement — pas « Export All Cookies ».\n3. Ferme la fenêtre privée tout de suite, et ne la rouvre jamais : si un navigateur continue à se servir de cette session, Google fait tourner ses cookies et l'export est mort à son tour.\n4. Depuis le PC, installe le fichier sur le serveur (data/cookies.txt), puis redémarre Sona.\n\nMarche à suivre détaillée : README, section « Cookies YouTube ».";
const SESSION_BACK: &str = "✅ Session YouTube de nouveau connectée : les téléchargements repartent.";

fn session_lost(reminder: bool) -> String {
    let titre = if reminder { "⚠️ Cookies YouTube toujours expirés" } else { "⚠️ Cookies YouTube expirés" };
    format!("{titre}\n\nLa session Google de Sona est déconnectée : les téléchargements vont buter sur « Sign in to confirm you're not a bot » et les morceaux paraîtront indisponibles.\n\n{HOW_TO_REEXPORT}")
}

/// Message à envoyer aux admins après une vérification, ou `None` ; met à jour l'état retenu au passage.
pub fn session_alert(logged_in: Option<bool>, now: Instant) -> Option<String> {
    // Vérification impossible ou page inattendue : ça ne prouve pas que la session est morte.
    let logged_in = logged_in?;
    let mut st = STATE.lock().unwrap();
    let previous = st.last_known.replace(logged_in);
    if logged_in {
        st.last_alert = None;
        // Rien à annoncer si la session n'avait jamais été vue déconnectée.
        return (previous == Some(false)).then(|| SESSION_BACK.to_owned());
    }
    if previous != Some(false) {
        st.last_alert = Some(now);
        return Some(session_lost(false));
    }
    if st.last_alert.is_none_or(|t| now.duration_since(t) >= REMINDER) {
        st.last_alert = Some(now);
        return Some(session_lost(true));
    }
    None
}

/// Le booléen `"LOGGED_IN"` de la configuration embarquée ; `None` quand il est absent (page de consentement…).
pub fn parse_logged_in(html: &str) -> Option<bool> {
    LOGGED_IN.captures(html).map(|c| &c[1] == "true")
}

/// En-tête `Cookie` pour youtube.com d'après un fichier « cookies.txt » (format Netscape) : domaine, chemin, expiration.
fn cookie_header(file: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut pairs: Vec<String> = Vec::new();
    for raw in file.lines() {
        let line = raw.trim();
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 7 {
            continue;
        }
        let domain = f[0].trim_start_matches('.');
        let host_ok = "www.youtube.com" == domain || "www.youtube.com".ends_with(&format!(".{domain}"));
        let expires: u64 = f[4].parse().unwrap_or(0);
        if host_ok && "/".starts_with(f[2]) && (expires == 0 || expires > now) {
            pairs.push(format!("{}={}", f[5], f[6]));
        }
    }
    pairs.join("; ")
}

/// Récupère youtube.com avec ces cookies et lit `"LOGGED_IN"`. Le fichier n'est jamais modifié.
pub async fn probe(s: &AppState, cookies_file: &Path) -> Result<Option<bool>, String> {
    let content = tokio::fs::read_to_string(cookies_file).await.map_err(|e| e.to_string())?;
    let resp = s
        .playback
        .follow
        .get(HOME_URL)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", USER_AGENT)
        .header("Accept-Language", "en-us,en;q=0.5")
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Cookie", cookie_header(&content))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let head = &bytes[..bytes.len().min(MAX_PAGE_BYTES)];
    Ok(parse_logged_in(&String::from_utf8_lossy(head)))
}

/// Une vérification au démarrage, puis au plus une par quart d'heure quand les téléchargements échouent en rafale : inutile de marteler youtube.com.
const COOLDOWN: Duration = Duration::from_secs(15 * 60);
static LAST_CHECK: Mutex<Option<Instant>> = Mutex::new(None);

/// Lance la vérification en tâche de fond ; sans effet si une vérification a déjà été lancée il y a moins d'un quart d'heure.
pub fn schedule_check(s: &AppState, reason: &'static str) {
    let Some(file) = s.playback.cookies() else { return };
    {
        let mut last = LAST_CHECK.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < COOLDOWN) {
            return;
        }
        *last = Some(Instant::now());
    }
    let s = s.clone();
    tokio::spawn(async move {
        check_session(&s, &file, reason).await;
    });
}

/// Vérifie la session, journalise le verdict (jamais une valeur de cookie) et prévient les admins quand l'état change.
pub async fn check_session(s: &AppState, cookies_file: &Path, reason: &str) -> Option<bool> {
    let logged_in = match probe(s, cookies_file).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("Vérification de la session YouTube impossible ({reason}) : {e}");
            return None;
        }
    };
    match logged_in {
        Some(true) => tracing::info!("Session YouTube active ({reason}) : les cookies de {} sont connectés", cookies_file.display()),
        Some(false) => tracing::warn!("Cookies YouTube déconnectés ({reason}) : youtube.com répond \"LOGGED_IN\": false avec {}. La session Google est morte.", cookies_file.display()),
        None => tracing::warn!("Session YouTube indéterminée ({reason}) : \"LOGGED_IN\" absent de la page d'accueil (page de consentement ?)"),
    }
    if let Some(message) = session_alert(logged_in, Instant::now()) {
        notify_admins(s, &message).await;
    }
    logged_in
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marqueur_et_cookies() {
        assert_eq!(parse_logged_in(r#"x "LOGGED_IN" : true y"#), Some(true));
        assert_eq!(parse_logged_in(r#""LOGGED_IN":false"#), Some(false));
        assert_eq!(parse_logged_in("rien"), None);
        let file = ".youtube.com\tTRUE\t/\tTRUE\t0\tSID\tabc\n#HttpOnly_.google.com\tTRUE\t/\tTRUE\t4102444800\tHSID\tdef\n.youtube.com\tTRUE\t/\tTRUE\t5\tVieux\tx\n.example.com\tTRUE\t/\tTRUE\t0\tAutre\ty\n# commentaire\n";
        // `google.com` ne couvre pas www.youtube.com ; le cookie expiré et celui d'un autre site sont écartés.
        assert_eq!(cookie_header(file), "SID=abc");
    }
}
