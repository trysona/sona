//! Tâches de fond : rétention des données (RGPD) et suppression des invités inactifs.

use crate::error::Result;
use crate::music;
use crate::state::AppState;
use uuid::Uuid;

/// Un compte temporaire est supprimé après ce délai sans activité. Fermer l'onglet ou l'app
/// ne se détecte pas de façon fiable : seul un départ explicite supprime tout de suite.
pub const GUEST_IDLE_HOURS: i32 = 24;

/// Supprime un compte temporaire et sa musique. `idle_hours` : seulement s'il est inactif depuis ce délai ;
/// `None` : la personne part d'elle-même. Renvoie `false`, sans toucher à rien, si ce n'est pas (ou plus) un
/// invité. La ligne reste réservée du contrôle à la suppression : il ne peut pas devenir un vrai compte pendant
/// qu'on efface sa musique. Celle-ci part d'abord : en cas d'échec le compte reste, et on réessaie plus tard.
pub async fn delete_guest(s: &AppState, id: Uuid, idle_hours: Option<i32>) -> Result<bool> {
    let mut tx = s.pool.begin().await?;
    let ours: bool = sqlx::query_scalar("select public.service_lock_guest($1, $2)").bind(id).bind(idle_hours).fetch_one(&mut *tx).await?;
    if !ours {
        return Ok(false);
    }
    if music::configured(s) {
        music::call(s, reqwest::Method::DELETE, &format!("/internal/users/{id}"), None).await?;
    }
    let kind = if idle_hours.is_some() { "expired" } else { "left" };
    let deleted: bool = sqlx::query_scalar("select public.service_delete_guest($1, $2)").bind(id).bind(kind).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    s.auth.invalidate(id);
    Ok(deleted)
}

/// Supprime les invités inactifs depuis `hours` heures ; renvoie combien.
pub async fn purge_guests(s: &AppState, hours: i32) -> Result<usize> {
    let ids: Vec<Uuid> = sqlx::query_scalar("select public.service_inactive_guests($1)").bind(hours).fetch_one(&s.pool).await?;
    let mut deleted = 0;
    for id in ids {
        match delete_guest(s, id, Some(hours)).await {
            Ok(done) => deleted += done as usize,
            Err(e) => tracing::warn!(error = ?e.code(), "suppression d'un invité reportée"),
        }
    }
    Ok(deleted)
}

/// Un passage : rétention, détection d'un pic d'inscriptions, invités inactifs.
pub async fn tick(s: &AppState) {
    if let Err(e) = sqlx::query("select public.purge_expired()").execute(&s.pool).await {
        tracing::warn!(error = %e, "purge");
    }
    // Pic anormal d'inscriptions (30 par heure ou plus) : une alerte par heure au plus.
    if let Err(e) = sqlx::query("select private.detect_signup_spike()").execute(&s.pool).await {
        tracing::warn!(error = %e, "détection de pic d'inscriptions");
    }
    match purge_guests(s, GUEST_IDLE_HOURS).await {
        Ok(n) if n > 0 => tracing::info!(deleted = n, "invités inactifs supprimés"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = ?e.code(), "purge des invités"),
    }
}

pub async fn run_daily(s: AppState) {
    loop {
        tick(&s).await;
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
    }
}
