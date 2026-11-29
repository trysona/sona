//! Qui voit quoi (`app/services/social.py`) : le cercle d'une personne, calculé par le service de comptes (jamais recodé ici). Ami
//! seulement après une demande acceptée, et chaque information suit le réglage de la personne, les blocages et son état de compte.
//! Sans service de comptes, ou pour un ancien compte pas encore rattaché, le cercle est vide.

use std::collections::{HashMap, HashSet};

use crate::{accounts::Relation, app::AppState, auth::Account, repo};

#[derive(Clone, Copy)]
pub enum Permission {
    Presence,
    Stats,
    Playlists,
    Profile,
}

fn allows(r: &Relation, permission: Permission) -> bool {
    match permission {
        Permission::Presence => r.presence,
        Permission::Stats => r.stats,
        Permission::Playlists => r.playlists,
        Permission::Profile => r.profile,
    }
}

/// Amis acceptés, visibles, et qui accordent `permission` à l'appelant. Service injoignable : on ne montre RIEN plutôt que trop.
pub async fn circle(s: &AppState, me: Option<&Account>, permission: Permission) -> Vec<(Account, Relation)> {
    let (Some(accounts), Some(me)) = (&s.accounts, me) else { return Vec::new() };
    let Some(uid) = me.supabase_uid.as_deref() else { return Vec::new() };
    let found = async {
        let uids = accounts.friend_ids(uid).await?;
        let relations = accounts.relations(uid, &uids).await?;
        Ok::<_, String>((uids, relations))
    }
    .await;
    let (uids, relations): (Vec<String>, HashMap<String, Relation>) = match found {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("Cercle d'amis indisponible : {e}");
            return Vec::new();
        }
    };
    let allowed: Vec<(String, Relation)> =
        uids.into_iter().filter_map(|u| relations.get(&u).filter(|r| r.friend && !r.blocked && r.visible && allows(r, permission)).map(|r| (u.clone(), r.clone()))).collect();
    let mut found = Vec::new();
    for (uid, relation) in allowed {
        match repo::account_for_uid(&s.db, &uid).await {
            Ok(Some(a)) if a.user_id != me.user_id => found.push((a, relation)),
            Ok(_) => {}
            Err(e) => tracing::warn!("Compte d'un ami illisible : {e}"),
        }
    }
    found
}

pub async fn friend_accounts(s: &AppState, me: Option<&Account>, permission: Permission) -> Vec<Account> {
    circle(s, me, permission).await.into_iter().map(|(a, _)| a).collect()
}

/// Comptes (`user_id`) dont les playlists « amis » et « à plusieurs » sont ouvertes à l'appelant.
pub async fn playlist_owners(s: &AppState, me: Option<&Account>) -> HashSet<i64> {
    friend_accounts(s, me, Permission::Playlists).await.into_iter().map(|a| a.user_id).collect()
}
