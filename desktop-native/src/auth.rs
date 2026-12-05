//! Connexion au compte, comme l'app web dans Windows : le navigateur du système fait la connexion,
//! puis `sona://auth/callback?handoff=…` rend la main (docs/AUTH_SETUP.md). Aucun mot de passe ici.
//! La session est un jeton Supabase renouvelable ; seul le jeton de renouvellement est gardé sur disque,
//! protégé par Windows (DPAPI : lisible seulement par cet utilisateur de ce PC).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::api::{config, http};

#[derive(Clone, Debug)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    pub expires: Instant,
}

#[derive(Deserialize)]
struct SessionJson {
    access_token: String,
    refresh_token: String,
    #[serde(default)]
    expires_in: u64,
}

impl From<SessionJson> for Session {
    fn from(s: SessionJson) -> Self {
        Session { access_token: s.access_token, refresh_token: s.refresh_token, expires: Instant::now() + Duration::from_secs(s.expires_in.max(60)) }
    }
}

impl Session {
    /// Connu seulement par son jeton de renouvellement (lancement) : à renouveler au premier besoin.
    pub fn pending(refresh_token: String) -> Session {
        Session { access_token: String::new(), refresh_token, expires: Instant::now() }
    }

    /// À renouveler dans la minute qui vient.
    pub fn stale(&self) -> bool {
        self.expires <= Instant::now() + Duration::from_secs(60)
    }
}

fn secret_file(dir: &std::path::Path) -> PathBuf {
    dir.join("session.bin")
}

pub fn app_secret_file(dir: &std::path::Path) -> PathBuf {
    dir.join("connexion.txt")
}

// ── Connexion par le navigateur ─────────────────────────────────────────

fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("générateur aléatoire de Windows");
    URL_SAFE_NO_PAD.encode(bytes)
}

fn challenge(secret: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(secret.as_bytes()))
}

/// Ouvre le site dans le navigateur. Le secret reste ici, le site n'en voit que l'empreinte :
/// un code intercepté ne sert à rien, et aucun jeton de session ne passe dans une adresse.
pub fn start_login(dir: &std::path::Path) -> Result<(), String> {
    let secret = random_secret();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(app_secret_file(dir), &secret).map_err(|e| e.to_string())?;
    let url = format!("{}/?connexion&app={}", config().site, challenge(&secret));
    open::that_detached(url).map_err(|e| format!("Impossible d'ouvrir le navigateur : {e}"))
}

/// `sona://auth/callback?handoff=…` → session.
pub async fn finish_login(dir: &std::path::Path, link: &str) -> Result<Session, String> {
    let url = query(link);
    let code = url.get("handoff").ok_or_else(|| url.get("error_description").cloned().unwrap_or_else(|| "Connexion annulée.".into()))?;
    let verifier = std::fs::read_to_string(app_secret_file(dir)).map_err(|_| "Aucune connexion demandée depuis cette application : recommence.".to_string())?;
    let net = |e: reqwest::Error| format!("Connexion impossible : {e}");
    let exchange: serde_json::Value = http()
        .post(format!("{}/app-link/exchange", config().accounts))
        .json(&json!({ "code": code, "verifier": verifier.trim() }))
        .send()
        .await
        .map_err(net)?
        .error_for_status()
        .map_err(|e| format!("Le site a refusé la connexion ({}). Recommence.", e.status().map_or(0, |s| s.as_u16())))?
        .json()
        .await
        .map_err(net)?;
    let token_hash = exchange["token_hash"].as_str().ok_or("Réponse du site illisible.")?;
    let kind = exchange["type"].as_str().unwrap_or("email");
    let session: SessionJson = http()
        .post(format!("{}/auth/v1/verify", config().supabase_url))
        .header("apikey", &config().supabase_key)
        .json(&json!({ "token_hash": token_hash, "type": kind }))
        .send()
        .await
        .map_err(net)?
        .error_for_status()
        .map_err(|e| format!("Connexion refusée ({}).", e.status().map_or(0, |s| s.as_u16())))?
        .json()
        .await
        .map_err(net)?;
    let _ = std::fs::remove_file(app_secret_file(dir));
    Ok(session.into())
}

/// Renouvelle la session avec le jeton de renouvellement. `None` : il n'est plus bon, il faut se reconnecter.
pub async fn refresh(refresh_token: &str) -> Result<Option<Session>, String> {
    let response = http()
        .post(format!("{}/auth/v1/token?grant_type=refresh_token", config().supabase_url))
        .header("apikey", &config().supabase_key)
        .json(&json!({ "refresh_token": refresh_token }))
        .send()
        .await
        .map_err(|e| format!("Serveur injoignable : {e}"))?;
    if rejected(response.status().as_u16()) {
        return Ok(None);
    }
    let session: SessionJson = response.error_for_status().map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    Ok(Some(session.into()))
}

/// Seuls ces refus disent que le jeton n'est plus bon ; « trop de demandes » ou une panne se réessaient.
fn rejected(status: u16) -> bool {
    matches!(status, 400 | 401 | 403)
}

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn deconnexion_seulement_sur_refus() {
        assert!([400, 401, 403].into_iter().all(rejected));
        assert!([408, 429, 500, 503].into_iter().all(|s| !rejected(s)));
        let waiting = Session::pending("r".into());
        assert!(waiting.stale() && waiting.access_token.is_empty());
    }
}

/// Paramètres d'une adresse `sona://…?a=b&c=d` (décodés).
fn query(link: &str) -> std::collections::HashMap<String, String> {
    let query = link.split_once('?').map_or("", |(_, q)| q).split('#').next().unwrap_or_default();
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_string(), percent_decode(v)))
        .collect()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ── Jeton de renouvellement protégé par Windows ────────────────────────

pub fn save_refresh_token(dir: &std::path::Path, token: &str) {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    let mut input = CRYPT_INTEGER_BLOB { cbData: token.len() as u32, pbData: token.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptProtectData(&mut input, None, None, None, None, 0, &mut output).is_ok() {
            let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(secret_file(dir), bytes);
            let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        }
    }
}

pub fn load_refresh_token(dir: &std::path::Path) -> Option<String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    let bytes = std::fs::read(secret_file(dir)).ok()?;
    let mut input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&mut input, None, None, None, None, 0, &mut output).ok()?;
        let text = String::from_utf8(std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec()).ok();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        text
    }
}

pub fn forget(dir: &std::path::Path) {
    let _ = std::fs::remove_file(secret_file(dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empreinte_du_secret_comme_la_page_web() {
        // La page : base64url(SHA-256(texte du secret)) — valeur de référence calculée avec `crypto.subtle`.
        assert_eq!(challenge("abc"), "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0");
        assert_ne!(random_secret(), random_secret());
        assert_eq!(random_secret().len(), 43);
    }

    #[test]
    fn retour_du_navigateur() {
        let q = query("sona://auth/callback?handoff=a%2Bb&x=1");
        assert_eq!(q["handoff"], "a+b");
        assert!(query("sona://auth/callback").is_empty());
    }

    #[test]
    fn jeton_protege_par_windows() {
        let dir = std::env::temp_dir().join(format!("sona-native-test-{}", std::process::id()));
        save_refresh_token(&dir, "jeton-de-renouvellement");
        let raw = std::fs::read(secret_file(&dir)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("jeton-de"));
        assert_eq!(load_refresh_token(&dir).as_deref(), Some("jeton-de-renouvellement"));
        forget(&dir);
        assert!(load_refresh_token(&dir).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
