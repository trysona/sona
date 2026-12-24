//! Limites des actions lourdes, par compte (`app/api/limits.py`) : le serveur est petit et l'inscription ouverte. En mémoire ;
//! les administrateurs ne sont pas limités.

use std::{
    collections::{HashMap, VecDeque},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use axum::http::StatusCode;

use crate::auth::{ApiError, Caller};

type Hits = HashMap<(&'static str, i64), VecDeque<Instant>>;
static HITS: LazyLock<Mutex<Hits>> = LazyLock::new(Default::default);

pub fn no_guest(c: &Caller) -> Result<(), ApiError> {
    if c.is_guest && !c.is_admin {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Crée un compte pour utiliser cette fonction."));
    }
    Ok(())
}

const TOO_MANY: &str = "Trop de demandes d'affilée : réessaie dans quelques minutes.";

/// Téléchargements d'audio : 40 par tranche de 10 minutes et par compte (les admins ne sont pas limités).
pub fn download(user_id: i64, is_admin: bool) -> Result<(), &'static str> {
    check(&Caller { account: None, user_id, is_admin, is_guest: false }, "download", 40, 600).map_err(|_| TOO_MANY)
}

/// Titres préparés d'avance : 150 par tranche de 10 minutes et par compte ; au-delà, ils attendront simplement qu'on les lance.
pub fn ahead(user_id: i64, is_admin: bool) -> bool {
    check(&Caller { account: None, user_id, is_admin, is_guest: false }, "ahead", 150, 600).is_ok()
}

/// Au plus `maximum` fois par `seconds` secondes pour ce compte ; sinon 429.
fn check(c: &Caller, name: &'static str, maximum: usize, seconds: u64) -> Result<(), ApiError> {
    if c.is_admin {
        return Ok(());
    }
    let mut all = HITS.lock().unwrap();
    let hits = all.entry((name, c.user_id)).or_default();
    while hits.front().is_some_and(|at| at.elapsed() > Duration::from_secs(seconds)) {
        hits.pop_front();
    }
    if hits.len() >= maximum {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, TOO_MANY));
    }
    hits.push_back(Instant::now());
    Ok(())
}

/// Action lourde (`heavy`) : un compte, pas un invité, et pas trop souvent (par tranche de 10 minutes).
pub fn heavy(c: &Caller, name: &'static str, maximum: usize) -> Result<(), ApiError> {
    no_guest(c)?;
    check(c, name, maximum, 600)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites_et_rafales() {
        let mut c = Caller { account: None, user_id: 424_242, is_admin: false, is_guest: false };
        for _ in 0..3 {
            assert!(heavy(&c, "essai", 3).is_ok());
        }
        assert_eq!(heavy(&c, "essai", 3).unwrap_err().0, StatusCode::TOO_MANY_REQUESTS);
        c.is_guest = true;
        assert_eq!(heavy(&c, "autre", 3).unwrap_err().0, StatusCode::FORBIDDEN);
        c.is_admin = true;
        assert!(heavy(&c, "essai", 3).is_ok());
    }
}
