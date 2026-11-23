//! Connexion d'un appareil sans clavier (TV…) par QR code (`app/services/device_login.py`).
//! En mémoire seulement : une demande dure quelques minutes.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngExt;

use crate::auth::Account;

pub const TTL_SECONDS: f64 = 600.0;
pub const POLL_INTERVAL: i64 = 3;
const MAX_PENDING: usize = 200;
/// Sans I ni O (confondus avec 1 et 0).
const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";

#[derive(Clone)]
pub struct Request {
    pub device_code: String,
    pub user_code: String,
    pub name: String,
    pub created: f64,
    pub session_token: Option<String>,
    pub account: Option<Account>,
    pub denied: bool,
}

impl Request {
    pub fn expired(&self, now: f64) -> bool {
        now - self.created > TTL_SECONDS
    }
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

#[derive(Default)]
pub struct DeviceLogin(Mutex<HashMap<String, Request>>);

/// « abcd efgh », « ABCD-EFGH »… → « ABCD-EFGH ».
pub fn normalize(user_code: &str) -> String {
    let letters: Vec<char> = user_code.to_uppercase().chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() >= 8 {
        format!("{}-{}", letters[..4].iter().collect::<String>(), letters[4..8].iter().collect::<String>())
    } else {
        letters.iter().collect()
    }
}

impl DeviceLogin {
    fn purge(all: &mut HashMap<String, Request>) {
        let t = now();
        all.retain(|_, r| !r.expired(t));
    }

    /// Nouvelle demande, ou `None` si trop de demandes sont en attente.
    pub fn start(&self, name: &str) -> Option<Request> {
        let mut all = self.0.lock().unwrap();
        Self::purge(&mut all);
        if all.len() >= MAX_PENDING {
            return None;
        }
        let mut rng = rand::rng();
        let code: String = (0..8).map(|_| LETTERS[rng.random_range(0..LETTERS.len())] as char).collect();
        let mut bytes = [0u8; 24];
        rng.fill(&mut bytes);
        let name: String = name.trim().chars().take(60).collect();
        let request = Request {
            device_code: URL_SAFE_NO_PAD.encode(bytes),
            user_code: format!("{}-{}", &code[..4], &code[4..]),
            name: if name.is_empty() { "Appareil".into() } else { name },
            created: now(),
            session_token: None,
            account: None,
            denied: false,
        };
        all.insert(request.device_code.clone(), request.clone());
        Some(request)
    }

    pub fn by_user_code(&self, user_code: &str) -> Option<Request> {
        let mut all = self.0.lock().unwrap();
        Self::purge(&mut all);
        let wanted = normalize(user_code);
        all.values().find(|r| r.user_code == wanted && r.session_token.is_none() && !r.denied).cloned()
    }

    pub fn by_device_code(&self, device_code: &str) -> Option<Request> {
        let mut all = self.0.lock().unwrap();
        Self::purge(&mut all);
        all.get(device_code).cloned()
    }

    pub fn consume(&self, device_code: &str) {
        self.0.lock().unwrap().remove(device_code);
    }

    /// Modifie la demande (autorisation, refus) ; `false` si elle a disparu entre-temps.
    pub fn update(&self, device_code: &str, f: impl FnOnce(&mut Request)) -> bool {
        self.0.lock().unwrap().get_mut(device_code).map(f).is_some()
    }
}
