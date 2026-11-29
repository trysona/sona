//! Connexion d'un appareil sans clavier (TV…) par QR code (`app/services/device_login.py`).
//! En mémoire seulement : une demande dure quelques minutes.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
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
    /// Réseau de l'appareil qui demande (`network_key`) : la demande se propose aux appareils du compte du même réseau.
    pub network: String,
}

impl Request {
    pub fn expired(&self, now: f64) -> bool {
        now - self.created > TTL_SECONDS
    }
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Comptes dont un appareil s'est signalé depuis moins de 2 minutes sur un réseau.
const WATCH_SECONDS: f64 = 120.0;

#[derive(Default)]
pub struct DeviceLogin(Mutex<HashMap<String, Request>>, Mutex<HashMap<String, HashMap<i64, f64>>>);

/// Le « réseau » d'une adresse : l'IPv4 telle quelle (derrière une même box, tous les appareils ont la même), ou le préfixe /64
/// d'une IPv6. Vide si l'adresse est inconnue.
pub fn network_key(ip: &str) -> String {
    match ip.trim().parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.to_string(),
        Ok(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => format!("{}/64", Ipv6Addr::from(u128::from(v6) & (u128::MAX << 64))),
        },
        Err(_) => String::new(),
    }
}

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
    /// Un appareil de ce compte vient de se signaler depuis ce réseau.
    pub fn seen(&self, network: &str, user_id: i64) {
        if !network.is_empty() {
            self.1.lock().unwrap().entry(network.to_owned()).or_default().insert(user_id, now());
        }
    }

    /// Comptes à prévenir d'une demande arrivée de ce réseau.
    pub fn watchers_of(&self, network: &str) -> Vec<i64> {
        let t = now();
        let mut all = self.1.lock().unwrap();
        let Some(found) = all.get_mut(network) else { return Vec::new() };
        found.retain(|_, at| t - *at <= WATCH_SECONDS);
        found.keys().copied().collect()
    }

    /// Demandes en attente venues du même réseau que l'appelant.
    pub fn nearby(&self, network: &str) -> Vec<Request> {
        let mut all = self.0.lock().unwrap();
        Self::purge(&mut all);
        if network.is_empty() {
            return Vec::new();
        }
        all.values().filter(|r| r.network == network && r.session_token.is_none() && !r.denied).cloned().collect()
    }

    pub fn start(&self, name: &str, network: &str) -> Option<Request> {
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
            network: network.to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reseau_et_demandes_a_proximite() {
        assert_eq!((network_key(" 1.2.3.4 "), network_key("::ffff:1.2.3.4"), network_key("x")), ("1.2.3.4".into(), "1.2.3.4".into(), String::new()));
        assert_eq!(network_key("2001:db8:1:2:aaaa::1"), "2001:db8:1:2::/64");
        let d = DeviceLogin::default();
        d.seen("1.2.3.4", 7);
        let request = d.start("Quest", "1.2.3.4").unwrap();
        assert_eq!((d.watchers_of("1.2.3.4"), d.watchers_of("5.6.7.8")), (vec![7], vec![]));
        assert_eq!(d.nearby("1.2.3.4")[0].user_code, request.user_code);
        assert!(d.nearby("5.6.7.8").is_empty() && d.nearby("").is_empty());
    }
}
