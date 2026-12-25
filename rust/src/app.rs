use std::sync::Arc;

use axum::{
    Router,
    http::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE},
};
use sqlx::SqlitePool;
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{NotForContentType, Predicate, SizeAbove},
    },
    cors::{Any, CorsLayer},
};

use crate::{config::Settings, proxy, routes};

#[derive(Clone)]
pub struct AppState {
    pub queries: Arc<crate::search::QueryCache>,
    pub suggest: Arc<crate::search::SuggestCache>,
    pub settings: Arc<Settings>,
    pub db: SqlitePool,
    pub http: reqwest::Client,
    pub deezer: Arc<crate::deezer::Deezer>,
    pub apple: Arc<crate::apple::Apple>,
    pub spotify: Arc<crate::spotify::Spotify>,
    pub musicbrainz: Arc<crate::musicbrainz::MusicBrainz>,
    /// Présent seulement si la clé ET le secret Last.fm sont posés.
    pub lastfm: Option<Arc<crate::lastfm::Lastfm>>,
    pub playback: Arc<crate::playback::Playback>,
    pub presence: Arc<crate::presence::Presence>,
    /// Présent seulement si l'adresse ET le secret du service de comptes sont posés.
    pub accounts: Option<Arc<crate::accounts::SonaAccounts>>,
    pub lastfm_imports: Arc<crate::routes::LastfmImports>,
    pub lastfm_sync: Arc<std::sync::Mutex<std::collections::HashMap<i64, crate::routes::LastfmSync>>>,
    pub tastes: Arc<crate::routes::TasteCache>,
    pub photos: Arc<crate::artist_photos::PhotoCache>,
    pub devices: Arc<crate::device_login::DeviceLogin>,
    pub connect: Arc<crate::connect::Connect>,
    pub parties: Arc<crate::party::Parties>,
    pub tv: Arc<crate::tv_cast::TvCast>,
    pub karaoke: Arc<crate::karaoke::Karaoke>,
    pub mixes: Arc<crate::routes::MixCache>,
    pub lyrics: Arc<crate::lyrics::service::LyricsService>,
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        // Les redirections (`/web` → `/web/`…) sont celles de Python, pas les nôtres.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client HTTP")
}

pub fn router(state: AppState) -> Router {
    // Même CORS que `app/api/main.py`, mais seulement sur les routes natives :
    // les réponses relayées portent déjà celui de Python (pas d'en-tête en double).
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers([CONTENT_LENGTH, CONTENT_RANGE, ACCEPT_RANGES]);
    // gzip des réponses natives, comme `GZipExceptStream` de Python (JSON ≥ 1 Ko) : jamais l'audio, dont les requêtes `Range`
    // exigent les octets tels quels. Les réponses relayées arrivent déjà compressées (ou non) de Python et ne sont pas touchées.
    let gzip = CompressionLayer::new().gzip(true).compress_when(SizeAbove::new(1024).and(NotForContentType::new("audio/")).and(NotForContentType::IMAGES));
    routes::router()
        // Au plus près des routes : artistes privés (lit les réponses avant leur compression).
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), crate::privacy::guard))
        .route_layer(cors)
        .route_layer(gzip)
        .fallback(proxy::fallback)
        // Chemin porté pour certaines méthodes seulement : les autres restent à Python.
        .method_not_allowed_fallback(proxy::fallback)
        .with_state(state)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::{Json, routing::get};
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
        response::IntoResponse,
    };
    use sha2::{Digest, Sha256};
    use sqlx::sqlite::SqlitePoolOptions;
    use tower::ServiceExt;

    /// Max (8) et Adm (9) deviennent des comptes Sona amis, vus par un faux service de comptes.
    pub(crate) async fn befriend(state: &mut AppState) {
        use axum::{extract::Path, routing::post};
        use serde_json::{Value, json};
        let profiles = post(|Json(b): Json<Value>| async move {
            Json(json!({"profiles": b["ids"].as_array().unwrap().iter().map(|id| json!({"id": id})).collect::<Vec<_>>()}))
        });
        let friends = get(|Path(uid): Path<String>| async move { let others: Vec<&str> = ["u-8", "u-9"].into_iter().filter(|u| *u != uid).collect(); Json(json!({ "friends": others })) });
        let relations = post(|Json(b): Json<Value>| async move {
            let all = json!({"friend": true, "blocked": false, "visible": true, "presence": true, "history": true, "stats": true, "playlists": true, "profile": true});
            Json(Value::Object(b["others"].as_array().unwrap().iter().map(|u| (u.as_str().unwrap().to_owned(), all.clone())).collect()))
        });
        let app = Router::new().route("/internal/profiles", profiles).route("/internal/friends/{uid}", friends).route("/internal/relations", relations);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for id in [8, 9] {
            sqlx::query("INSERT INTO supabase_links (uid, account_id, created_at) VALUES (?, ?, 'x')").bind(format!("u-{id}")).bind(id).execute(&state.db).await.unwrap();
        }
        state.accounts = Some(std::sync::Arc::new(crate::accounts::SonaAccounts::new(&url, "s")));
    }

    pub(crate) async fn state(upstream: &str) -> AppState {
        // Une seule connexion : chaque connexion `:memory:` est une base à part.
        let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../app/db/schema.sql")).execute(&db).await.unwrap();
        // Colonnes ajoutées par les migrations de `app/db/database.py`.
        sqlx::raw_sql("ALTER TABLE plays ADD COLUMN lat REAL; ALTER TABLE plays ADD COLUMN lon REAL; ALTER TABLE exclusives ADD COLUMN persona TEXT; ALTER TABLE exclusives ADD COLUMN album TEXT; ALTER TABLE exclusives ADD COLUMN album_kind TEXT; ALTER TABLE exclusives ADD COLUMN track_number INTEGER; ALTER TABLE exclusives ADD COLUMN release_order INTEGER; ALTER TABLE track_analysis ADD COLUMN bpm REAL; ALTER TABLE track_analysis ADD COLUMN beat_offset REAL; ALTER TABLE track_analysis ADD COLUMN downbeat REAL; ALTER TABLE track_analysis ADD COLUMN key_camelot TEXT; ALTER TABLE track_analysis ADD COLUMN key_name TEXT; ALTER TABLE track_analysis ADD COLUMN key_confidence REAL; ALTER TABLE track_analysis ADD COLUMN tempo_confidence REAL; ALTER TABLE track_analysis ADD COLUMN version INTEGER NOT NULL DEFAULT 1; ALTER TABLE users ADD COLUMN sosie_enabled INTEGER NOT NULL DEFAULT 0; ALTER TABLE users ADD COLUMN sosie_show_location INTEGER NOT NULL DEFAULT 0;").execute(&db).await.unwrap();
        sqlx::query(
            "INSERT INTO app_accounts (id, lastfm_username, status, user_id, created_at)
             VALUES (7, 'Lola', 'pending', 70, '2026-01-01T00:00:00')",
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO app_sessions VALUES (?, 7, 'x', 'x')")
            .bind(hex::encode(Sha256::digest(b"tok-pending")))
            .execute(&db)
            .await
            .unwrap();
        sqlx::raw_sql(SEED).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO app_sessions VALUES (?, 8, 'x', 'x')")
            .bind(hex::encode(Sha256::digest(b"tok-ok")))
            .execute(&db)
            .await
            .unwrap();
        for (account, token) in [(8, "tok-out"), (9, "tok-admin")] {
            sqlx::query("INSERT INTO app_sessions VALUES (?, ?, 'x', 'x')")
                .bind(hex::encode(Sha256::digest(token.as_bytes())))
                .bind(account)
                .execute(&db)
                .await
                .unwrap();
        }
        let settings = Settings {
            api_token: Some("secret".into()),
            api_user_id: 1,
            sonadump_open_from: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            lastfm_user: None,
            sona_accounts_url: None,
            sona_internal_secret: None,
            owner_uid: None,
            storage_key: None,
            uploads_dir: std::env::temp_dir().join("sona-test-uploads"),
            upload_quota_mb: 1024,
            models_dir: "models".into(),
            karaoke_cache_max_mb: 1500,
            karaoke_threads: 1,
            supabase_url: None,
            supabase_anon_key: None,
            google_client_id: None,
            spotify_configured: false,
            local_music_dir: None,
            share_base_url: None,
            bot_token: None,
            admin_lastfm_users: vec!["boss".into()],
            lastfm_base: "http://127.0.0.1:1/".into(),
            telegram_base: "http://127.0.0.1:1".into(),
            lastfm_api_key: Some("K".into()),
            lastfm_api_secret: Some("S".into()),
            root: concat!(env!("CARGO_MANIFEST_DIR"), "/..").into(),
            database_path: ":memory:".into(),
            downloads_dir: std::env::temp_dir().join("sona-test-cache"),
            stream_cache_dir: std::env::temp_dir().join("sona-test-stream"),
            exclusives_cache_dir: std::env::temp_dir().join("sona-test-exclusives"),
            backup_dir: std::env::temp_dir().join("sona-test-backups"),
            stream_cache_max_mb: 2048,
            karaoke_dir: std::env::temp_dir().join("sona-test-karaoke"),
            ffmpeg_path: "ffmpeg".into(),
            youtube_cookies_file: None,
            audio_vault: false,
            audio_vault_backfill: false,
            vault_webhook: None,
            exclusives_webhook: None,
            lyrics_extra_sources: false,
            musixmatch_token: None,
            web_app_url: None,
            host: "127.0.0.1".into(),
            port: 0,
            upstream: upstream.into(),
        };
        AppState { karaoke: Default::default(), tv: Default::default(), parties: Default::default(), devices: Default::default(), connect: Default::default(), queries: Default::default(), suggest: Default::default(), settings: Arc::new(settings), db: db.clone(), http: http_client(), deezer: Arc::new(crate::deezer::Deezer::new("http://127.0.0.1:1")), apple: Arc::new(crate::apple::Apple::new("http://127.0.0.1:1")), spotify: Arc::new(crate::spotify::Spotify::new("http://127.0.0.1:1")), musicbrainz: Arc::new(crate::musicbrainz::MusicBrainz::new("http://127.0.0.1:1")), lastfm: None, playback: Arc::new(crate::playback::Playback::new(None, crate::ytmusic::YtMusic::new("http://127.0.0.1:1"), crate::media::Soundcloud::with_bases("http://127.0.0.1:1", "http://127.0.0.1:1"), crate::vault::Vault::new(db.clone(), None, false, false), "test".into())), presence: Default::default(), lastfm_sync: Default::default(), lastfm_imports: Default::default(), accounts: None, tastes: Default::default(), photos: Default::default(), mixes: Default::default(), lyrics: crate::lyrics::build(db.clone(), false, None, &|_| Some("http://127.0.0.1:1".to_owned())) }
    }

    async fn get_json(app: &Router, token: Option<&str>, path: &str) -> (StatusCode, serde_json::Value, axum::http::HeaderMap) {
        let mut req = Request::get(path);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let resp = app.clone().oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
        let (status, headers) = (resp.status(), resp.headers().clone());
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default(), headers)
    }

    #[tokio::test]
    async fn auth_me_session_et_jeton_unique() {
        let app = router(state("http://127.0.0.1:1").await);

        let (s, body, headers) = get_json(&app, Some("tok-pending"), "/auth/me").await;
        assert_eq!(s, StatusCode::OK); // accessible même en attente
        assert_eq!((body["username"].as_str(), body["status"].as_str()), (Some("Lola"), Some("pending")));
        assert_eq!(body["id"], 7);
        assert_eq!(headers["access-control-expose-headers"], "content-length,content-range,accept-ranges");

        let (s, body, _) = get_json(&app, Some("secret"), "/auth/me").await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!((body["id"].is_null(), body["is_admin"].as_bool(), body["username"].as_str()), (true, Some(true), Some("admin")));

        let (s, body, _) = get_json(&app, Some("faux"), "/auth/me").await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        assert_eq!(body["detail"], "Session expirée ou invalide : reconnecte-toi.");

        let (s, body, _) = get_json(&app, None, "/auth/me").await;
        assert_eq!((s, body["detail"].as_str()), (StatusCode::UNAUTHORIZED, Some("Connexion requise.")));
    }

    #[test]
    fn jeton_en_adresse_seulement_pour_lire_un_flux() {
        let parts = |method: &str, uri: &str| Request::builder().method(method).uri(uri).body(()).unwrap().into_parts().0;
        let get = |p: &str| crate::auth::bearer_token(&parts("GET", p)).ok();
        assert_eq!(get("/stream/deezer/1?token=abc&x=1").as_deref(), Some("abc"));
        assert_eq!(get("/search?token=abc"), None);
        assert_eq!(crate::auth::bearer_token(&parts("POST", "/stream/deezer/1?token=abc")).ok(), None);
    }

    /// Faux Python : renvoie ce qu'il a reçu, une redirection, et un 206 si `Range`.
    pub(crate) async fn fake_python() -> String {
        let app = Router::new()
            .route("/echo", axum::routing::any(|req: Request<Body>| async move {
                let (p, body) = req.into_parts();
                let body = to_bytes(body, usize::MAX).await.unwrap();
                let host = p.headers.get("host").and_then(|h| h.to_str().ok()).unwrap_or("").to_owned();
                Json(serde_json::json!({
                    "method": p.method.as_str(), "query": p.uri.query(), "host": host,
                    "auth": p.headers.get("authorization").and_then(|h| h.to_str().ok()),
                    "body": String::from_utf8_lossy(&body),
                }))
            }))
            .route("/redir", get(|| async { (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, "/web/")]).into_response() }))
            .route("/library/track", axum::routing::post(|| async { "py" }))
            .route("/audio", get(|req: Request<Body>| async move {
                match req.headers().get(header::RANGE) {
                    Some(_) => (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_RANGE, "bytes 0-3/10")], "abcd").into_response(),
                    None => "0123456789".into_response(),
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn le_reste_part_vers_python() {
        let app = router(state(&fake_python().await).await);

        // Méthode, requête, corps, Host et Authorization traversent sans changement.
        let resp = app.clone().oneshot(
            Request::post("/echo?a=1").header("host", "sona.test").header("authorization", "Bearer t")
                .body(Body::from("salut")).unwrap(),
        ).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!((v["method"].as_str(), v["query"].as_str(), v["host"].as_str()), (Some("POST"), Some("a=1"), Some("sona.test")));
        assert_eq!((v["auth"].as_str(), v["body"].as_str()), (Some("Bearer t"), Some("salut")));

        // Les redirections de Python sont renvoyées au client, pas suivies.
        let resp = app.clone().oneshot(Request::get("/redir").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!((resp.status(), resp.headers()[header::LOCATION].to_str().unwrap()), (StatusCode::TEMPORARY_REDIRECT, "/web/"));

        // `Range` : le 206 et `Content-Range` reviennent intacts.
        let resp = app.clone().oneshot(Request::get("/audio").header(header::RANGE, "bytes=0-3").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!((resp.status(), resp.headers()[header::CONTENT_RANGE].to_str().unwrap()), (StatusCode::PARTIAL_CONTENT, "bytes 0-3/10"));
        assert_eq!(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()[..], b"abcd");

        // Python éteint : 502 au format de l'API, pas de panique.
        let down = router(state("http://127.0.0.1:1").await);
        let resp = down.oneshot(Request::get("/echo").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
    }

    // Compte accepté #8 (jeton `tok-ok`, espace 80) ; les données sont celles de
    // l'ancien jeton unique (espace 1). Le titre C a une fiche illisible (champ inconnu).
    const SEED: &str = r#"
        INSERT INTO app_accounts (id, lastfm_username, status, user_id, created_at)
          VALUES (8, 'Max', 'approved', 80, '2026-01-02T00:00:00');
        INSERT INTO app_accounts (id, lastfm_username, status, is_admin, user_id, created_at)
          VALUES (9, 'Adm', 'approved', 1, 90, '2026-01-03T00:00:00');
        INSERT INTO library (user_id, kind, source, source_id, title, subtitle, cover_url, added_at, data) VALUES
          (1, 'track', 'deezer', 'A', 'Titre A', 'Art • Alb', NULL, '2026-03-03T00:00:00+00:00',
           '{"source":"deezer","source_id":"A","title":"Titre A","artist":"Art","album":"Alb","year":"2020","duration_seconds":200,"cover_url":null,"artist_source_id":"9","album_source_id":null,"preview_url":"u","isrc":"X","bpm":120.0,"disc_number":1,"track_number":2,"artists":[{"name":"Art","source_id":"9","role":"main"}]}'),
          (1, 'track', 'deezer', 'B', 'Titre B', NULL, NULL, '2026-02-02T00:00:00+00:00', NULL),
          (1, 'track', 'deezer', 'C', 'Titre C', NULL, NULL, '2026-01-01T00:00:00+00:00', '{"source":"deezer","inconnu":1}'),
          (1, 'album', 'deezer', 'D', 'Album D', 'Art', NULL, '2026-01-01T00:00:00+00:00', NULL);
        INSERT INTO history (user_id, source, source_id, title, subtitle, cover_url, viewed_at) VALUES
          (1, 'deezer', '1', 'Un', NULL, NULL, '2026-03-01T00:00:00+00:00'),
          (1, 'deezer', '2', 'Deux', 'Art', 'http://c', '2026-03-02T00:00:00+00:00'),
          (1, 'deezer', '3', 'Trois', NULL, NULL, '2026-03-03T00:00:00+00:00');
    "#;

    pub(crate) async fn call(app: &Router, method: &str, token: &str, path: &str, body: Option<&str>) -> (StatusCode, String) {
        let mut req = Request::builder().method(method).uri(path).header(header::AUTHORIZATION, format!("Bearer {token}"));
        if body.is_some() {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let resp = app.clone().oneshot(req.body(Body::from(body.unwrap_or("").to_owned())).unwrap()).await.unwrap();
        let status = resp.status();
        (status, String::from_utf8(to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap())
    }

    pub(crate) fn json(s: &str) -> serde_json::Value {
        serde_json::from_str(s).unwrap_or_default()
    }

    #[tokio::test]
    async fn bibliotheque_historique_et_reglages() {
        let app = router(state(&fake_python().await).await);

        // Bibliothèque : tri récent d'abord, fiche complète quand elle se relit, `null` sinon.
        let (s, raw) = call(&app, "GET", "secret", "/library/track?limit=2", None).await;
        assert_eq!(s, StatusCode::OK);
        let v = json(&raw);
        assert_eq!((v["total"].as_i64(), v["items"].as_array().unwrap().len()), (Some(3), 2));
        assert_eq!(v["items"][0]["title"], "Titre A");
        assert_eq!(v["items"][0]["track"]["bpm"], 120.0);
        assert_eq!(v["items"][0]["track"]["artists"][0]["role"], "main");
        assert!(v["items"][0]["track"].get("isrc").is_none()); // jamais exposé
        assert!(v["items"][1]["track"].is_null());
        // Ordre des clés identique à pydantic (total avant items, kind en tête).
        assert!(raw.starts_with(r#"{"total":3,"items":[{"kind":"track","source":"deezer","source_id":"A""#), "{raw}");
        let (_, raw) = call(&app, "GET", "secret", "/library/track?offset=2", None).await;
        assert!(json(&raw)["items"][0]["track"].is_null()); // fiche illisible ignorée
        let (s, raw) = call(&app, "GET", "secret", "/library/disque", None).await;
        assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Type inconnu : disque (attendu : ('track', 'album', 'artist'))")));
        // Chaque compte ne voit que ses données.
        assert_eq!(json(&call(&app, "GET", "tok-ok", "/library/track", None).await.1)["total"], 0);
        // L'écriture reste à Python : un GET natif n'avale pas le POST du même chemin.
        let (s, raw) = call(&app, "POST", "secret", "/library/track", Some(r#"{"source":"youtube","source_id":"x"}"#)).await;
        assert_eq!((s, raw.as_str()), (StatusCode::OK, "py"));

        // Historique : pagination et 422 au format FastAPI.
        let v = json(&call(&app, "GET", "secret", "/history?limit=1&offset=1", None).await.1);
        assert_eq!((v["total"].as_i64(), v["items"][0]["title"].as_str()), (Some(3), Some("Deux")));
        assert_eq!(v["items"][0]["cover_url"], "http://c");
        let (s, raw) = call(&app, "GET", "secret", "/history?limit=0", None).await;
        let e = &json(&raw)["detail"][0];
        assert_eq!((s, e["type"].as_str(), e["ctx"]["ge"].as_i64()), (StatusCode::UNPROCESSABLE_ENTITY, Some("greater_than_equal"), Some(1)));
        assert_eq!(json(&call(&app, "GET", "secret", "/history?limit=101", None).await.1)["detail"][0]["type"], "less_than_equal");
        assert_eq!(json(&call(&app, "GET", "secret", "/history?offset=abc", None).await.1)["detail"][0]["type"], "int_parsing");
        // Compte en attente : 403 ; sans jeton : 401 (avant toute validation).
        let (s, raw) = call(&app, "GET", "tok-pending", "/history", None).await;
        assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::FORBIDDEN, Some("Ce type de compte n'est plus ouvert aux nouveaux venus : crée un compte Sona.")));
        assert_eq!(call(&app, "GET", "faux", "/history?limit=0", None).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "DELETE", "secret", "/history", None).await, (StatusCode::NO_CONTENT, String::new()));
        assert_eq!(json(&call(&app, "GET", "secret", "/history", None).await.1)["total"], 0);

        // Réglages : défauts créés à la volée, validation, enregistrement partiel comme Python.
        assert_eq!(call(&app, "GET", "tok-ok", "/settings", None).await.1, r#"{"quality":"best","format":"auto","autoplay":true,"sosie_enabled":false,"sosie_show_location":false}"#);
        let (s, raw) = call(&app, "PUT", "tok-ok", "/settings", Some(r#"{"quality":"nope","format":"mp3"}"#)).await;
        assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Qualité inconnue : nope")));
        let (s, raw) = call(&app, "PUT", "tok-ok", "/settings", Some(r#"{"quality":"lossless","format":"x"}"#)).await;
        assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Format inconnu : x")));
        let (s, raw) = call(&app, "PUT", "tok-ok", "/settings", Some(r#"{"format":"mp3","autoplay":false,"sosie_enabled":false,"sosie_show_location":false}"#)).await;
        assert_eq!((s, raw.as_str()), (StatusCode::OK, r#"{"quality":"lossless","format":"mp3","autoplay":false,"sosie_enabled":false,"sosie_show_location":false}"#));
        // Préférences du compte : la dernière écriture gagne, l'horodatage avance toujours, une clé inconnue est refusée.
        assert_eq!(call(&app, "GET", "tok-ok", "/prefs", None).await.1, r#"{"prefs":{}}"#);
        let (s1, a) = call(&app, "PUT", "tok-ok", "/prefs/pins", Some(r#"{"value":[{"kind":"album","id":"1"}]}"#)).await;
        let (s2, b) = call(&app, "PUT", "tok-ok", "/prefs/pins", Some(r#"{"value":[]}"#)).await;
        assert_eq!((s1, s2), (StatusCode::OK, StatusCode::OK));
        assert!(json(&b)["updated_at"].as_i64() > json(&a)["updated_at"].as_i64());
        assert_eq!(json(&call(&app, "GET", "tok-ok", "/prefs", None).await.1)["prefs"]["pins"]["value"], serde_json::json!([]));
        assert_eq!(call(&app, "GET", "secret", "/prefs", None).await.1, r#"{"prefs":{}}"#);
        assert_eq!(call(&app, "PUT", "tok-ok", "/prefs/autre", Some(r#"{"value":1}"#)).await.0, StatusCode::NOT_FOUND);
        // Un autre espace de données n'est pas touché.
        assert_eq!(call(&app, "GET", "secret", "/settings", None).await.1, r#"{"quality":"best","format":"auto","autoplay":true,"sosie_enabled":false,"sosie_show_location":false}"#);
    }
}
