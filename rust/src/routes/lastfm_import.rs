//! Imports depuis Last.fm, en tâche de fond avec un état par compte : l'historique d'écoute (`/stats/import/lastfm`) et les titres
//! aimés (`/library/lastfm-loved/import`).

use std::{collections::HashMap, sync::Mutex, time::Duration};

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use chrono::{SecondsFormat, Utc};
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    app::AppState,
    auth::{ApiError, Approved, Caller},
    import_playlist,
    lastfm::Lastfm,
    models::TrackInfo,
    repo, stats,
};

/// Last.fm tolère ~5 requêtes/s par clé ; on reste nettement en dessous.
const PAGE_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Default, Serialize)]
struct History {
    running: bool,
    page: i64,
    total_pages: i64,
    imported: usize,
    error: Option<String>,
    finished_at: Option<String>,
}

#[derive(Clone, Default, Serialize)]
struct Loved {
    running: bool,
    total: usize,
    done: usize,
    added: usize,
    missing: usize,
    error: Option<String>,
}

/// L'avancement des imports, par utilisateur (en mémoire : un redémarrage les oublie, un nouvel import reprend sans doublon).
#[derive(Default)]
pub(crate) struct LastfmImports {
    history: Mutex<HashMap<i64, History>>,
    loved: Mutex<HashMap<i64, Loved>>,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/stats/import/lastfm", get(history_status).post(start_history))
        .route("/library/lastfm-loved/import", get(loved_status).post(start_loved))
}

/// Le pseudo Last.fm de l'appelant : relié à son compte Sona (le nom interne `sb:…` n'en est pas un), celui de son ancien compte,
/// sinon (ancien jeton unique) `LASTFM_USER`.
async fn username(s: &AppState, c: &Caller) -> Option<String> {
    let Some(a) = &c.account else { return s.settings.lastfm_user.clone().filter(|u| !u.is_empty()) };
    if let (Some(uid), Some(accounts)) = (&a.supabase_uid, &s.accounts) {
        if let (Some(linked), _) = accounts.lastfm_link(uid).await {
            return Some(linked);
        }
    }
    Some(a.lastfm_username.clone()).filter(|u| !u.is_empty() && !u.starts_with("sb:"))
}

fn history_of(s: &AppState, user_id: i64) -> History {
    s.lastfm_imports.history.lock().unwrap().get(&user_id).cloned().unwrap_or_default()
}

fn loved_of(s: &AppState, user_id: i64) -> Loved {
    s.lastfm_imports.loved.lock().unwrap().get(&user_id).cloned().unwrap_or_default()
}

fn update_history(s: &AppState, user_id: i64, change: impl FnOnce(&mut History)) {
    change(s.lastfm_imports.history.lock().unwrap().entry(user_id).or_default());
}

fn update_loved(s: &AppState, user_id: i64, change: impl FnOnce(&mut Loved)) {
    change(s.lastfm_imports.loved.lock().unwrap().entry(user_id).or_default());
}

async fn history_json(s: &AppState, c: &Caller) -> Json<Value> {
    let mut out = json!(history_of(s, c.user_id));
    out["configured"] = json!(s.settings.lastfm_api_key.is_some() && username(s, c).await.is_some());
    Json(out)
}

async fn history_status(State(s): State<AppState>, Approved(c): Approved) -> Json<Value> {
    history_json(&s, &c).await
}

/// Tout la première fois, puis seulement les nouveautés.
async fn start_history(State(s): State<AppState>, Approved(c): Approved) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (Some(key), Some(name)) = (s.settings.lastfm_api_key.clone(), username(&s, &c).await) else {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            json!("Import Last.fm non configuré : renseigne LASTFM_API_KEY (et LASTFM_USER) dans le .env du serveur."),
        ));
    };
    let start = {
        let mut all = s.lastfm_imports.history.lock().unwrap();
        let current = all.entry(c.user_id).or_default();
        let start = !current.running;
        if start {
            *current = History { running: true, total_pages: current.total_pages, finished_at: current.finished_at.take(), ..History::default() };
        }
        start
    };
    if start {
        // Lecture publique : aucune signature, le secret ne sert pas.
        let client = Lastfm::new(&s.settings.lastfm_base, &key, "");
        tokio::spawn(run_history(s.clone(), client, c.user_id, name));
    }
    Ok((StatusCode::ACCEPTED, history_json(&s, &c).await))
}

/// Page par page ; relançable sans risque, les écoutes déjà présentes sont ignorées.
async fn run_history(s: AppState, client: Lastfm, user_id: i64, name: String) {
    let result: Result<(), String> = async {
        let db_error = |e: sqlx::Error| format!("Import impossible : {e}");
        let latest = repo::plays_latest(&s.db, user_id, "lastfm").await.map_err(db_error)?;
        // Écoutes faites dans l'app puis envoyées à Last.fm : elles reviennent avec le même horodatage, déjà comptées.
        let own = repo::plays_timestamps(&s.db, user_id, "sona").await.map_err(db_error)?;
        let since = latest.map(|l| stats::parse_iso(&l).timestamp() + 1);
        let mut page = 1;
        loop {
            let (mut plays, total_pages) = client.recent_tracks(&name, page, since).await.map_err(|e| e.0)?;
            update_history(&s, user_id, |h| (h.page, h.total_pages) = (page, total_pages));
            let empty = plays.is_empty();
            plays.retain(|p| !own.contains(&p.played_at));
            let added = repo::plays_add(&s.db, user_id, &plays).await.map_err(db_error)?.len();
            update_history(&s, user_id, |h| h.imported += added);
            if page >= total_pages || empty {
                return Ok(());
            }
            page += 1;
            tokio::time::sleep(PAGE_DELAY).await;
        }
    }
    .await;
    if let Err(e) = &result {
        tracing::warn!("Import Last.fm interrompu : {e}");
    }
    update_history(&s, user_id, |h| {
        h.running = false;
        h.error = result.err();
        h.finished_at = Some(Utc::now().to_rfc3339_opts(SecondsFormat::Micros, false));
    });
}

async fn loved_status(State(s): State<AppState>, Approved(c): Approved) -> Json<Value> {
    Json(json!(loved_of(&s, c.user_id)))
}

async fn start_loved(State(s): State<AppState>, Approved(c): Approved) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (Some(name), Some(client)) = (username(&s, &c).await, s.lastfm.clone()) else {
        return Err(ApiError(StatusCode::BAD_REQUEST, json!("Aucun compte Last.fm relié.")));
    };
    let start = {
        let mut all = s.lastfm_imports.loved.lock().unwrap();
        let current = all.entry(c.user_id).or_default();
        let start = !current.running;
        if start {
            *current = Loved { running: true, ..Loved::default() };
        }
        start
    };
    let out = json!(loved_of(&s, c.user_id));
    if start {
        let (s, user_id) = (s.clone(), c.user_id);
        tokio::spawn(async move { run_loved(s, &client, user_id, name).await });
    }
    Ok((StatusCode::ACCEPTED, Json(out)))
}

/// Ajoute à la bibliothèque les titres aimés, retrouvés sur Deezer, en gardant leur date de ♥ (l'ordre de la bibliothèque suit).
async fn run_loved(s: AppState, client: &Lastfm, user_id: i64, name: String) {
    match client.loved_tracks(&name).await {
        Err(e) => update_loved(&s, user_id, |l| l.error = Some(e.0)),
        Ok(loved) => {
            update_loved(&s, user_id, |l| l.total = loved.len());
            let (throttle, concurrency) = import_playlist::deezer_pace();
            futures_util::stream::iter(loved)
                .for_each_concurrent(concurrency, |(title, artist, loved_at)| {
                    let (s, throttle) = (&s, &throttle);
                    async move {
                        match add_loved(s, throttle, user_id, &title, &artist, loved_at).await {
                            Ok(Some(true)) => update_loved(s, user_id, |l| l.added += 1),
                            Ok(Some(false)) => {}
                            // Un titre raté ne doit pas arrêter l'import.
                            Ok(None) => update_loved(s, user_id, |l| l.missing += 1),
                            Err(e) => {
                                tracing::info!("Titre aimé « {title} » introuvable : {e}");
                                update_loved(s, user_id, |l| l.missing += 1);
                            }
                        }
                        update_loved(s, user_id, |l| l.done += 1);
                    }
                })
                .await;
        }
    }
    update_loved(&s, user_id, |l| l.running = false);
}

/// `Some(true)` ajouté, `Some(false)` déjà là, `None` introuvable sur Deezer.
async fn add_loved(s: &AppState, throttle: &import_playlist::Throttle, user_id: i64, title: &str, artist: &str, loved_at: Option<i64>) -> Result<Option<bool>, String> {
    if repo::library_has_title(&s.db, user_id, title, artist).await.map_err(|e| e.to_string())? {
        return Ok(Some(false));
    }
    let wanted = TrackInfo { release_date: None, popularity: None,
        source: "lastfm".into(),
        source_id: String::new(),
        title: title.to_owned(),
        artist: artist.to_owned(),
        album: None,
        year: None,
        duration_seconds: None,
        cover_url: None,
        artist_source_id: None,
        album_source_id: None,
        preview_url: None,
        isrc: None,
        bpm: None,
        disc_number: None,
        track_number: None,
        artists: Vec::new(),
    };
    let Some(found) = import_playlist::match_on_deezer(s, &wanted, throttle).await.map_err(|e| e.to_string())? else { return Ok(None) };
    let when = loved_at.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|t| stats::to_utc_iso(&t));
    repo::library_add_at(&s.db, user_id, "track", &repo::NewItem::Track(found), when.as_deref()).await.map(Some).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::Query;
    use std::sync::Arc;

    async fn fake() -> String {
        let lastfm = |Query(q): Query<HashMap<String, String>>| async move {
            Json(match q["method"].as_str() {
                "user.getrecenttracks" => json!({"recenttracks": {"@attr": {"totalPages": "1"}, "track": [
                    {"@attr": {"nowplaying": "true"}, "name": "En cours", "artist": {"#text": "A"}},
                    {"name": "Un", "artist": {"#text": "A"}, "album": {"#text": ""}, "date": {"uts": "1700000000"}},
                    {"name": "Deux", "artist": {"#text": "B"}, "date": {"uts": "1700000100"}},
                ]}}),
                _ => json!({"lovedtracks": {"@attr": {"totalPages": "1"}, "track": [
                    {"name": "Layla", "artist": {"name": "PNL"}, "date": {"uts": "1600000000"}},
                    {"name": "Rien", "artist": {"name": "Personne"}},
                ]}}),
            })
        };
        let search = |Query(q): Query<HashMap<String, String>>| async move {
            let data = if q["q"].contains("Layla") {
                json!([{"id": 5, "title": "Layla", "duration": 200, "artist": {"id": 1, "name": "PNL"}, "album": {"id": 2, "title": "X"}}])
            } else {
                json!([])
            };
            Json(json!({"data": data, "total": 1}))
        };
        let app = Router::new().route("/2.0/", get(lastfm)).route("/search/track", get(search)).route("/search", get(search));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    #[tokio::test]
    async fn historique_et_titres_aimes() {
        let base = fake().await;
        let mut s = crate::app::tests::state("http://127.0.0.1:1").await;
        s.deezer = Arc::new(crate::deezer::Deezer::new(&base));
        let client = || Lastfm::new(&format!("{base}/2.0/"), "K", "S");

        // Un second import n'ajoute rien.
        for expected in [2, 0] {
            update_history(&s, 1, |h| *h = History { running: true, ..History::default() });
            run_history(s.clone(), client(), 1, "lola".into()).await;
            let h = history_of(&s, 1);
            assert_eq!((h.running, h.imported, h.page, h.error), (false, expected, 1, None));
        }

        for added in [1, 0] {
            update_loved(&s, 1, |l| *l = Loved { running: true, ..Loved::default() });
            run_loved(s.clone(), &client(), 1, "lola".into()).await;
            let l = loved_of(&s, 1);
            assert_eq!((l.running, l.total, l.done, l.added, l.missing), (false, 2, 2, added, 1));
        }
        let when: String = sqlx::query_scalar("SELECT added_at FROM library WHERE user_id=1 AND title='Layla'").fetch_one(&s.db).await.unwrap();
        assert_eq!(when, "2020-09-13T12:26:40+00:00");
    }
}
