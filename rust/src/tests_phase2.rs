//! Tests de la phase 2 : catalogue Deezer (faux Deezer local) et relais des autres sources.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Json, Router, extract::Path, http::StatusCode, routing::get};
use serde_json::{Value, json};

use crate::{
    app::{
        router,
        tests::{call, fake_python, json, state},
    },
    deezer::Deezer,
};

async fn fake_deezer(hits: Arc<AtomicUsize>) -> String {
    let h = hits.clone();
    let app = Router::new()
        .route("/track/{id}", get(move |Path(id): Path<String>| async move {
            h.fetch_add(1, Ordering::SeqCst);
            Json(match id.as_str() {
                "1" => json!({"id": 1, "title": "Café", "duration": 200, "isrc": "fr123", "disk_number": 2, "track_position": 3,
                    "artist": {"id": 9, "name": "Art"}, "album": {"id": 5, "title": "Alb", "release_date": "2020-01-02", "cover_xl": "http://c/xl"},
                    "contributors": [{"id": 9, "name": "Art", "role": "Main"}, {"id": 8, "name": "Feat", "role": "Featured"}]}),
                _ => json!({"error": {"type": "DataException", "message": "no data", "code": 800}}),
            })
        }))
        .route("/album/5", get(|| async {
            Json(json!({"id": 5, "title": "Alb", "release_date": "2020-01-02", "cover_xl": "x", "nb_tracks": 2, "duration": 400, "label": "Lab", "genres": {"data": [{"name": "Rap"}, {"name": "Pop"}]},
                "artist": {"id": 9, "name": "Art"},
                "tracks": {"data": [{"id": 1, "title": "Café", "artist": {"id": 9, "name": "Art"}}, {"id": 2, "title": "Deux", "artist": {"id": 9, "name": "Art"}}]}}))
        }))
        .route("/artist/9", get(|| async { Json(json!({"id": 9, "name": "Art", "picture_xl": "http://p", "nb_fan": 1234})) }))
        .route("/artist/2/top", get(|| async { Json(json!({"data": [{"id": 21, "title": "Top1", "rank": 5, "artist": {"id": 2, "name": "Ziak"}}, {"id": 22, "title": "Top2", "rank": 9, "artist": {"id": 2, "name": "Ziak"}}]})) }))
        .route("/artist/9/albums", get(|| async {
            Json(json!({"data": [
                {"id": 5, "title": "Alb", "record_type": "album", "release_date": "2020-01-02", "nb_tracks": 2, "cover_xl": "c5"},
                {"id": 6, "title": "Alb (Deluxe)", "record_type": "album", "release_date": "2021-03-04", "nb_tracks": 12},
                {"id": 7, "title": "Un single", "record_type": "single", "release_date": "2019-01-01", "nb_tracks": 1}]}))
        }))
        .route("/artist/9/top", get(|| async {
            Json(json!({"data": [
                {"id": 11, "title": "A", "title_short": "A", "rank": 10, "artist": {"id": 9, "name": "Art"}},
                {"id": 12, "title": "B", "title_short": "B", "rank": 50, "artist": {"id": 9, "name": "Art"}},
                {"id": 13, "title": "A (single)", "title_short": "a", "rank": 99, "artist": {"id": 9, "name": "Art"}}]}))
        }))
        .route("/search/track", get(|axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
            let t = |id: u32, title: &str, artist: &str| json!({"id": id, "title": title, "artist": {"id": 9, "name": artist}, "album": {"id": 5, "title": "Alb"}});
            let index: usize = q.get("index").and_then(|i| i.parse().ok()).unwrap_or(0);
            Json(match q["q"].as_str() {
                "cafe" if index == 0 => json!({"total": 3, "data": [t(1, "Café", "Art"), t(2, "Café - Radio Edit", "Art"), t(3, "Café (Live)", "Art")]}),
                "gonzo" => json!({"total": 1, "data": [t(4, "Gonzo", "FEMTOGO")]}),
                "panne" => json!({"error": {"message": "Quota", "code": 4}}),
                _ => json!({"total": 0, "data": []}),
            })
        }))
        .route("/search/artist", get(|axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
            Json(match q["q"].as_str() {
                "ziak" => json!({"data": [{"id": 1, "name": "Ziak", "nb_fan": 248}, {"id": 2, "name": "ZIAK", "nb_fan": 600000}, {"id": 3, "name": "Zoo", "nb_fan": 5}]}),
                "eiak" => json!({"data": [{"id": 2, "name": "Ziak", "nb_fan": 600000}]}),
                "femtogo" => json!({"data": [{"id": 77, "name": "FEMTOGO"}]}),
                _ => json!({"data": []}),
            })
        }))
        .route("/search/album", get(|| async { Json(json!({"data": [{"id": 5, "title": "Alb", "artist": {"id": 9, "name": "Art"}}, {"id": 6, "title": "Arch", "artist": {"id": 77, "name": "Femtogo"}}]})) }))
        .route("/radio/{id}/tracks", get(|Path(id): Path<String>| async move {
            Json(if id == "55" { json!({"data": [{"id": 31, "title": "R1", "artist": {"id": 9, "name": "Art"}}, {"id": 32, "title": "R2", "artist": {"id": 9, "name": "Art"}}]}) } else { json!({"error": {"message": "no data", "code": 800}}) })
        }))
        .route("/playlist/7", get(|| async {
            Json(json!({"id": 7, "title": "Liste", "creator": {"name": "Moi"}, "picture_xl": "pp",
                "tracks": {"data": [{"id": 1, "title": "Café", "artist": {"id": 9, "name": "Art"}}]}}))
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn catalogue_deezer_et_relais() {
    let hits = Arc::new(AtomicUsize::new(0));
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(hits.clone()).await));
    let db = st.db.clone();
    let app = router(st);

    // Fiche titre : mêmes champs que Python, historique alimenté, fiche gardée en bibliothèque.
    sqlx::query("INSERT INTO library (user_id, kind, source, source_id, title, added_at) VALUES (1, 'track', 'deezer', '1', 'Café', '2026-01-01')")
        .execute(&db).await.unwrap();
    let (s, raw) = call(&app, "GET", "secret", "/tracks/deezer/1", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        raw,
        r#"{"source":"deezer","source_id":"1","title":"Café","artist":"Art","album":"Alb","year":"2020","duration_seconds":200,"cover_url":"http://c/xl","artist_source_id":"9","album_source_id":"5","bpm":null,"disc_number":2,"track_number":3,"artists":[{"name":"Art","source_id":"9","role":"main"},{"name":"Feat","source_id":"8","role":"featured"}],"released":true,"release_date":"2020-01-02"}"#
    );
    let (_, raw) = call(&app, "GET", "secret", "/history", None).await;
    assert_eq!(json(&raw)["items"][0]["subtitle"], "Art • Alb");
    let filled: Option<String> = sqlx::query_scalar("SELECT data FROM library WHERE source_id='1'").fetch_one(&db).await.unwrap();
    assert!(filled.unwrap().contains(r#""title":"Café""#)); // fiche complétée

    // Cache 6 h : un second appel ne redemande rien à Deezer.
    call(&app, "GET", "secret", "/tracks/deezer/1", None).await;
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // Erreur Deezer → 502 avec le message de Python.
    let (s, raw) = call(&app, "GET", "secret", "/tracks/deezer/404", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_GATEWAY, Some("Deezer : no data (code 800)")));
    // Une source inconnue est une demande invalide, pas une panne (comme Python).
    let (s, raw) = call(&app, "GET", "secret", "/albums/upload/abc", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Source inconnue : upload")));

    // Autre source, ou exclu : relayé à Python (le faux Python n'a pas la route → 404 de chez lui).
    for p in ["/tracks/youtube/abc", "/tracks/exclusive/3", "/albums/youtube/1", "/artists/soundcloud/x/radio"] {
        let (s, _) = call(&app, "GET", "secret", p, None).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{p}");
    }
    // La radio d'un artiste YouTube est servie ici (YouTube Music injoignable en test → 502, comme Python).
    let (s, raw) = call(&app, "GET", "secret", "/artists/youtube/x/radio", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_GATEWAY, Some("Artiste YouTube Music introuvable.")));
    // Sans jeton : refus avant toute requête.
    assert_eq!(call(&app, "GET", "nope", "/tracks/spotify/abc", None).await.0, StatusCode::UNAUTHORIZED);

    // Artiste, populaires (tri par rang, doublon de titre écarté), playlist.
    let (_, raw) = call(&app, "GET", "secret", "/artists/deezer/9", None).await;
    assert_eq!(raw, r#"{"source":"deezer","source_id":"9","name":"Art","picture_url":"http://p","fans":1234}"#);
    let (_, raw) = call(&app, "GET", "secret", "/artists/deezer/9/top-tracks", None).await;
    let ids: Vec<Value> = json(&raw).as_array().unwrap().iter().map(|t| t["source_id"].clone()).collect();
    assert_eq!(ids, [json!("13"), json!("12")]);
    let (_, raw) = call(&app, "GET", "secret", "/playlists/deezer/7", None).await;
    let v = json(&raw);
    assert_eq!((v["artist"].as_str(), v["track_count"].as_i64(), v["cover_url"].as_str()), (Some("Moi"), Some(1), Some("pp")));
}


#[tokio::test]
async fn recherche() {
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    let db = st.db.clone();
    let app = router(st);
    let titles = |raw: &str| -> Vec<String> {
        json(raw)["tracks"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_owned()).collect()
    };

    // Première page : doublon (« Radio Edit ») écarté, l'exact devant, version « Live » à part, provider noté.
    let (s, raw) = call(&app, "GET", "secret", "/search?q=cafe", None).await;
    let v = json(&raw);
    assert_eq!((s, v["provider"].as_str(), v["total"].as_i64()), (StatusCode::OK, Some("deezer"), Some(3)));
    assert_eq!(titles(&raw), ["Café", "Café (Live)"]);
    let id = v["query_id"].as_str().unwrap().to_owned();
    assert_eq!(id.len(), 8);
    assert!(raw.starts_with(&format!(r#"{{"query_id":"{id}","provider":"deezer","total":3,"tracks":[{{"source":"deezer""#)), "{raw}");
    assert_eq!(v["tracks"][0]["artists"][0]["name"], "Art"); // artistes lus sur la fiche (feats)

    // Page suivante par query_id : au-delà des résultats, liste vide mais le total de Deezer.
    let (s, raw) = call(&app, "GET", "secret", &format!("/search?query_id={id}&offset=2"), None).await;
    assert_eq!((s, json(&raw)["total"].as_i64(), json(&raw)["tracks"].as_array().unwrap().len()), (StatusCode::OK, Some(0), 0));

    // Zéro résultat ou identifiant inconnu : Python répond (le faux Python n'a pas la route → 404 de chez lui).
    assert_eq!(call(&app, "GET", "secret", "/search?q=vide", None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, "GET", "secret", "/search?query_id=inconnu", None).await.0, StatusCode::NOT_FOUND);
    // Nom d'artiste approchant : ses titres populaires (provider deezer_artist).
    let (_, raw) = call(&app, "GET", "secret", "/search?q=eiak", None).await;
    assert_eq!((json(&raw)["provider"].as_str(), titles(&raw)), (Some("deezer_artist"), vec!["Top2".to_owned(), "Top1".to_owned()]));
    // Deezer en panne : la recherche part chez Python au lieu d'échouer.
    assert_eq!(call(&app, "GET", "secret", "/search?q=panne", None).await.0, StatusCode::NOT_FOUND);

    // Validation : 401 avant tout, 422 pour les entiers, 400 sans texte.
    assert_eq!(call(&app, "GET", "nope", "/search?q=cafe", None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(json(&call(&app, "GET", "secret", "/search?q=cafe&limit=51", None).await.1)["detail"][0]["type"], "less_than_equal");
    let (s, raw) = call(&app, "GET", "secret", "/search", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Paramètre `q` ou `query_id` requis.")));
    assert_eq!(call(&app, "GET", "secret", "/search?q=%20%20", None).await.0, StatusCode::BAD_REQUEST);

    // Artistes d'archive : jamais dans les résultats de Deezer.
    sqlx::query("INSERT INTO artist_personas (source, source_id, name, position) VALUES ('deezer', '77', 'Femtogo', 0)").execute(&db).await.unwrap();
    let (_, raw) = call(&app, "GET", "secret", "/search?q=gonzo", None).await;
    assert_eq!(json(&raw)["tracks"].as_array().unwrap().len(), 0);
    let (_, raw) = call(&app, "GET", "secret", "/search/albums?q=x", None).await;
    let albums: Vec<String> = json(&raw).as_array().unwrap().iter().map(|a| a["title"].as_str().unwrap().to_owned()).collect();
    assert_eq!(albums, ["Alb"]);

    // Artistes : seulement le Ziak suivi, pas son homonyme à 248 fans ni « Zoo » ; vide chez Deezer → Python ; `q` manquant → 422.
    let (_, raw) = call(&app, "GET", "secret", "/search/artists?q=ziak", None).await;
    let ids: Vec<String> = json(&raw).as_array().unwrap().iter().map(|a| a["source_id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(ids, ["2"]);
    assert_eq!(call(&app, "GET", "secret", "/search/artists?q=rien", None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, "GET", "secret", "/search/artists?q=femtogo", None).await.0, StatusCode::OK); // archive filtrée → liste vide
    assert_eq!(json(&call(&app, "GET", "secret", "/search/artists", None).await.1)["detail"][0]["type"], "missing");
    assert_eq!(call(&app, "GET", "secret", "/search/artists?q=%20", None).await.0, StatusCode::BAD_REQUEST);

    // Suggestions : trop court → vide ; artistes puis titres ; nom d'artiste en premier.
    assert_eq!(call(&app, "GET", "secret", "/search/suggest?q=a", None).await.1, "[]");
    let (_, raw) = call(&app, "GET", "secret", "/search/suggest?q=ziak", None).await;
    let v = json(&raw);
    assert_eq!((v[0]["kind"].as_str(), v[0]["subtitle"].as_str(), v[0]["artist_source_id"].is_null()), (Some("artist"), Some("Artiste"), true));
}

#[tokio::test]
async fn paroles_depuis_le_cache() {
    let st = state(&fake_python().await).await;
    let db = st.db.clone();
    let app = router(st);
    let put = |key: &'static str, payload: Option<&'static str>, expires: &'static str| {
        let db = db.clone();
        async move {
            sqlx::query("INSERT INTO lyrics_cache (cache_key, payload, source, language, fetched_at, expires_at) VALUES (?, ?, 'lrclib', 'fr', 'x', ?)")
                .bind(key).bind(payload).bind(expires).execute(&db).await.unwrap();
        }
    };
    let future = "2999-01-01T00:00:00+00:00";
    put("v2|titre|art|200", Some(r#"{"synced":true,"instrumental":false,"approximate":false,"lines":[
        {"time":1,"end":null,"text":"Un","words":[{"time":1,"end":1.5,"text":"Un"}]},{"time":2.5,"end":null,"text":"Deux","words":null}]}"#), future).await;
    put("v2|vide|art|", None, future).await;
    put("v2|vieux|art|", Some(r#"{"synced":false,"lines":[{"time":null,"text":"x"}]}"#), "2000-01-01T00:00:00+00:00").await;

    // Entrée valable : même JSON que Python (entiers rendus en flottants, `sync` calculé).
    let (s, raw) = call(&app, "GET", "secret", "/lyrics?title=Titre%20(feat.%20X)&artist=Art%2C%20Autre&duration=200", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(raw, r#"{"synced":true,"instrumental":false,"lines":[{"time":1.0,"text":"Un","words":[{"time":1.0,"text":"Un","end":1.5}],"end":null},{"time":2.5,"text":"Deux","words":null,"end":null}],"sync":"word","source":"lrclib","language":"fr","approximate":false}"#);
    // Absence connue : 404 sans rien demander à Python.
    let (s, raw) = call(&app, "GET", "secret", "/lyrics?title=Vide&artist=Art", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Pas de paroles connues pour ce morceau.")));
    // Périmée : l'ancienne est servie tout de suite (de meilleures se cherchent en arrière-plan).
    let (s, raw) = call(&app, "GET", "secret", "/lyrics?title=Vieux&artist=Art", None).await;
    assert_eq!((s, json(&raw)["lines"][0]["text"].as_str()), (StatusCode::OK, Some("x")));
    // Absente du cache, ou `refresh` : les sources sont interrogées (ici injoignables) → 502 comme Python quand aucune ne répond.
    for p in ["/lyrics?title=Inconnu&artist=Art", "/lyrics?title=Titre&artist=Art&duration=200&refresh=true"] {
        let (s, raw) = call(&app, "GET", "secret", p, None).await;
        assert_eq!(s, StatusCode::BAD_GATEWAY, "{p}");
        assert!(json(&raw)["detail"].as_str().unwrap().starts_with("lrclib : LRCLIB"), "{raw}");
    }
    // Validation FastAPI : toutes les erreurs ensemble.
    let (s, raw) = call(&app, "GET", "secret", "/lyrics?title=&duration=0&refresh=peutetre", None).await;
    let kinds: Vec<(String, String)> = json(&raw)["detail"].as_array().unwrap().iter()
        .map(|e| (e["loc"][1].as_str().unwrap().to_owned(), e["type"].as_str().unwrap().to_owned())).collect();
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(kinds, [("title", "string_too_short"), ("artist", "missing"), ("duration", "greater_than_equal"), ("refresh", "bool_parsing")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!(call(&app, "GET", "nope", "/lyrics?title=a&artist=b", None).await.0, StatusCode::UNAUTHORIZED);
    // Le préchauffage : rien à faire, ou une validation FastAPI.
    let (s, raw) = call(&app, "POST", "secret", "/lyrics/prefetch", Some("{}")).await;
    assert_eq!((s, raw.as_str()), (StatusCode::ACCEPTED, r#"{"queued":0}"#));
    assert_eq!(call(&app, "POST", "secret", "/lyrics/prefetch", Some(r#"{"tracks":[{"title":"","artist":"a"}]}"#)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

async fn fake_apple() -> String {
    use axum::extract::Query;
    use std::collections::HashMap;
    let song = |id: u64, title: &str| json!({"wrapperType": "track", "trackId": id, "trackName": title, "artistName": "Ärt", "artistId": 300,
        "collectionName": "Alb", "collectionId": 200, "releaseDate": "2019-05-01T07:00:00Z", "trackTimeMillis": 215999,
        "artworkUrl100": "http://a/100x100bb.jpg", "previewUrl": "http://p", "discNumber": 1, "trackNumber": 2});
    let app = Router::new()
        .route("/lookup", get(move |Query(q): Query<HashMap<String, String>>| {
            let song = song.clone();
            async move {
                let (id, fr) = (q["id"].as_str(), q.get("country").map(String::as_str) == Some("fr"));
                Json(match id {
                    "100" => json!({"results": [song(100, "Titre")]}),
                    "101" if !fr => json!({"results": [song(101, "Américain")]}), // absent du catalogue français
                    "200" => json!({"results": [{"wrapperType": "collection", "collectionId": 200, "collectionName": "Alb", "artistName": "Ärt", "artistId": 300,
                        "releaseDate": "2019-05-01T07:00:00Z", "artworkUrl100": "http://a/100x100bb.jpg", "trackCount": 2}, song(100, "Titre"), song(102, "Deux")]}),
                    "300" => json!({"results": [song(100, "Titre"), song(102, "Deux")]}),
                    _ => json!({"results": []}),
                })
            }
        }))
        .route("/search", get(|Query(q): Query<HashMap<String, String>>| async move {
            let t = |id: u64| json!({"trackId": id, "trackName": format!("S{id}"), "artistName": "Ärt"});
            Json(if q["term"] == "applesong" { json!({"results": [t(1), t(2), {"noId": true}, t(3)]}) } else { json!({"results": []}) })
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn apple_et_cascade() {
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    st.apple = Arc::new(crate::apple::Apple::new(&fake_apple().await));
    let app = router(st);

    // Titre : durée tronquée, pochette en 1000 px, année, identifiants ; repli sur le catalogue par défaut.
    let (s, raw) = call(&app, "GET", "secret", "/tracks/apple/100", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(raw, r#"{"source":"apple","source_id":"100","title":"Titre","artist":"Ärt","album":"Alb","year":"2019","duration_seconds":215,"cover_url":"http://a/1000x1000bb.jpg","artist_source_id":"300","album_source_id":"200","bpm":null,"disc_number":1,"track_number":2,"artists":[],"released":true,"release_date":null}"#);
    assert_eq!(call(&app, "GET", "secret", "/tracks/apple/101", None).await.0, StatusCode::OK);
    let (s, raw) = call(&app, "GET", "secret", "/tracks/apple/999", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_GATEWAY, Some("Morceau introuvable sur Apple Music.")));

    // Artiste, populaires, proches (toujours vides) ; les fiches album sont à Python.
    assert_eq!(call(&app, "GET", "secret", "/artists/apple/300", None).await.1, r#"{"source":"apple","source_id":"300","name":"Ärt","picture_url":null,"fans":null}"#);
    assert_eq!(json(&call(&app, "GET", "secret", "/artists/apple/300/top-tracks", None).await.1).as_array().unwrap().len(), 2);
    assert_eq!(call(&app, "GET", "secret", "/artists/apple/300/related", None).await.1, "[]");
    let (s, raw) = call(&app, "GET", "secret", "/artists/apple/404", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_GATEWAY, Some("Artiste introuvable sur Apple Music.")));

    // Recherche : Deezer ne trouve rien → iTunes (lot paginé, entrée sans identifiant écartée).
    let (_, raw) = call(&app, "GET", "secret", "/search?q=applesong&limit=2", None).await;
    let v = json(&raw);
    assert_eq!((v["provider"].as_str(), v["total"].as_i64(), v["tracks"].as_array().unwrap().len()), (Some("apple"), Some(3), 2));
    let id = v["query_id"].as_str().unwrap();
    let (_, raw) = call(&app, "GET", "secret", &format!("/search?query_id={id}&offset=2&limit=2"), None).await;
    assert_eq!((json(&raw)["tracks"].as_array().unwrap().len(), json(&raw)["provider"].as_str()), (1, Some("apple")));
    let (_, raw) = call(&app, "GET", "secret", &format!("/search?query_id={id}&offset=9"), None).await;
    assert_eq!((json(&raw)["tracks"].as_array().unwrap().len(), json(&raw)["total"].as_i64()), (0, Some(3)));
}

#[tokio::test]
async fn spotify_sans_identifiants() {
    let spotify = Router::new()
        .route("/oembed", get(|| async { Json(json!({"title": "oEmbed titre", "thumbnail_url": "http://thumb"})) }))
        .route("/track/{id}", get(|Path(id): Path<String>| async move {
            if id == "nopage" {
                return (StatusCode::NOT_FOUND, String::new());
            }
            (StatusCode::OK, r#"<head><meta property="og:title" content="Titre"><meta property="og:description" content="Art &middot; Alb · Song · 2020"><meta property="music:duration" content="187"></head>"#.to_owned())
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, spotify).await.unwrap() });

    let mut st = state(&fake_python().await).await;
    st.spotify = Arc::new(crate::spotify::Spotify::new(&url));
    let app = router(st.clone());

    // Titre : page publique ; « &middot; » est décodé en « · », la description est bien formée.
    let (s, raw) = call(&app, "GET", "secret", "/tracks/spotify/abc", None).await;
    let v = json(&raw);
    assert_eq!((s, v["title"].as_str(), v["artist"].as_str(), v["duration_seconds"].as_i64(), v["cover_url"].as_str()), (StatusCode::OK, Some("Titre"), Some("Art"), Some(187), Some("http://thumb")));
    // Sans la page : titre et pochette d'oEmbed seulement.
    let (_, raw) = call(&app, "GET", "secret", "/tracks/spotify/nopage", None).await;
    assert_eq!((json(&raw)["title"].as_str(), json(&raw)["artist"].as_str()), (Some("oEmbed titre"), Some("Artiste inconnu")));
    // Artistes, populaires, radio : l'API n'est pas configurée ; proches : liste vide.
    for p in ["/artists/spotify/x", "/artists/spotify/x/top-tracks", "/artists/spotify/x/radio"] {
        let (s, raw) = call(&app, "GET", "secret", p, None).await;
        assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_GATEWAY, Some("Identifiants de l'API Spotify absents")), "{p}");
    }
    assert_eq!(call(&app, "GET", "secret", "/artists/spotify/x/related", None).await.1, "[]");

    // Avec identifiants configurés : tout Spotify part chez Python (le faux n'a pas la route).
    let mut configured = (*st.settings).clone();
    configured.spotify_configured = true;
    st.settings = Arc::new(configured);
    let app = router(st);
    assert_eq!(call(&app, "GET", "secret", "/tracks/spotify/abc", None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn connexion_lastfm() {
    use axum::extract::{Form, Query, State};
    use std::{collections::HashMap, sync::Mutex};

    // Faux Last.fm : refuse toute requête signée dont l'empreinte ne colle pas à celle de `sign`.
    let lastfm = Router::new().route("/", get(|Query(q): Query<HashMap<String, String>>| async move {
        let mut signed: std::collections::BTreeMap<String, String> = q.clone().into_iter().collect();
        let sig = signed.remove("api_sig");
        if let Some(sig) = sig {
            if crate::lastfm::sign(&signed, "S") != sig {
                return Json(json!({"error": 13, "message": "Invalid method signature supplied"}));
            }
        }
        assert_eq!(q["format"], "json");
        Json(match (q["method"].as_str(), q.get("token").map(String::as_str)) {
            ("auth.getToken", _) => json!({"token": "TOK"}),
            ("auth.getSession", Some("neuf")) => json!({"session": {"name": "Newbie", "key": "SK1"}}),
            ("auth.getSession", Some("boss")) => json!({"session": {"name": "BOSS", "key": "SK2"}}),
            ("auth.getSession", Some("vide")) => json!({"session": {}}),
            ("auth.getSession", _) => json!({"error": 4, "message": "Invalid authentication token supplied"}),
            ("user.getInfo", _) if q["user"] == "Newbie" => json!({"user": {"realname": " Réel ", "image": [
                {"#text": "http://a/s.png"}, {"#text": "http://x/2a96cbd8b46e442fc41c2b86b821562f.png"}, {"#text": "http://a/xl.png"}]}}),
            ("user.getInfo", _) => json!({"error": 6, "message": "User not found"}),
            _ => json!({"error": 3, "message": "Invalid Method"}),
        })
    }));
    let sent: Arc<Mutex<Vec<(String, HashMap<String, String>)>>> = Arc::default();
    let log = sent.clone();
    let telegram = Router::new()
        .route("/{bot}/sendMessage", axum::routing::post(|State(log): State<Arc<Mutex<Vec<(String, HashMap<String, String>)>>>>, Path(bot): Path<String>, Form(f): Form<HashMap<String, String>>| async move {
            log.lock().unwrap().push((bot, f));
            "{}"
        }))
        .with_state(log);
    let serve = |app: Router| async move {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        url
    };
    let (lastfm_url, telegram_url) = (serve(lastfm).await, serve(telegram).await);

    let mut st = state(&fake_python().await).await;
    let db = st.db.clone();
    let app = router(st.clone());
    // Non configuré : 503 aux deux routes.
    let (s, raw) = call(&app, "POST", "x", "/auth/lastfm/token", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("Connexion Last.fm non configurée sur le serveur.")));
    let (s, raw) = call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"neuf"}"#)).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("Connexion Last.fm non configurée : LASTFM_API_KEY et LASTFM_API_SECRET dans le .env du serveur.")));

    let mut cfg = (*st.settings).clone();
    cfg.bot_token = Some("123:BOT".into());
    cfg.telegram_base = telegram_url;
    st.settings = Arc::new(cfg);
    st.lastfm = Some(Arc::new(crate::lastfm::Lastfm::new(&format!("{lastfm_url}/"), "K", "S")));
    let app = router(st);
    sqlx::query("INSERT INTO allowed_users (user_id, is_admin, added_at) VALUES (555, 1, 'a'), (556, 0, 'b'), (557, 1, 'c')").execute(&db).await.unwrap();

    let (s, raw) = call(&app, "POST", "x", "/auth/lastfm/token", None).await;
    assert_eq!((s, raw.as_str()), (StatusCode::OK, r#"{"token":"TOK","auth_url":"https://www.last.fm/api/auth/?api_key=K&token=TOK"}"#));

    // Nouveau compte : en attente, profil lu (dernière image qui n'est pas l'image par défaut), session utilisable.
    let (s, raw) = call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"neuf"}"#)).await;
    let v = json(&raw);
    assert_eq!((s, v["account"]["username"].as_str(), v["account"]["status"].as_str(), v["account"]["display_name"].as_str(), v["account"]["avatar_url"].as_str()),
        (StatusCode::OK, Some("Newbie"), Some("pending"), Some("Réel"), Some("http://a/xl.png")));
    assert_eq!(v["session_token"].as_str().unwrap().len(), 43);
    let tok = v["session_token"].as_str().unwrap();
    assert_eq!(json(&call(&app, "GET", tok, "/auth/me", None).await.1)["status"], "pending");
    let id = v["account"]["id"].as_i64().unwrap();
    let user_id: i64 = sqlx::query_scalar("SELECT user_id FROM app_accounts WHERE id=?").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(user_id, 100_000_000_000 + id);

    // Plus de bot Telegram : personne n'est prévenu d'une demande d'accès.
    let (_, raw) = call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"neuf"}"#)).await;
    assert_eq!(json(&raw)["account"]["id"].as_i64(), Some(id)); // même compte, rien de nouveau
    assert!(sent.lock().unwrap().is_empty());
    // Rattaché à un compte Sona : la connexion Last.fm ne l'ouvre plus.
    sqlx::query("INSERT INTO supabase_links (uid, account_id, created_at) VALUES ('u-1', ?, 'x')").bind(id).execute(&db).await.unwrap();
    assert_eq!(call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"neuf"}"#)).await.0, StatusCode::FORBIDDEN);

    // Pseudo admin : accepté d'office, il reprend les données de l'ancien jeton unique (espace 1).
    let (_, raw) = call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"boss"}"#)).await;
    let v = json(&raw);
    assert_eq!((v["account"]["status"].as_str(), v["account"]["is_admin"].as_bool()), (Some("approved"), Some(true)));
    let user_id: i64 = sqlx::query_scalar("SELECT user_id FROM app_accounts WHERE lastfm_username='BOSS'").fetch_one(&db).await.unwrap();
    assert_eq!(user_id, 1);

    // Erreurs : jeton refusé → 401 ; session vide → 401 ; corps invalide → 422.
    let (s, raw) = call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"mauvais"}"#)).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::UNAUTHORIZED, Some("Last.fm : Invalid authentication token supplied")));
    let (_, raw) = call(&app, "POST", "x", "/auth/lastfm", Some(r#"{"token":"vide"}"#)).await;
    assert_eq!(json(&raw)["detail"], "Last.fm : session invalide.");
    assert_eq!(json(&call(&app, "POST", "x", "/auth/lastfm", Some("{}")).await.1)["detail"][0]["loc"][1], "token");
}

#[tokio::test]
async fn autres_editions_d_un_album() {
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    let app = router(st);
    let (_, raw) = call(&app, "GET", "secret", "/albums/deezer/5/versions", None).await;
    assert_eq!(json(&raw).as_array().unwrap().iter().map(|a| a["source_id"].as_str().unwrap()).collect::<Vec<_>>(), ["6"]);
    // La fiche album et la liste d'albums d'un artiste sont servies ici.
    for p in ["/albums/deezer/5", "/artists/deezer/9/albums"] {
        assert_eq!(call(&app, "GET", "secret", p, None).await.0, StatusCode::OK, "{p}");
    }
    assert_eq!(call(&app, "GET", "secret", "/albums/deezer/5/motion/autre.mp4", None).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn liens_de_partage() {
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    let db = st.db.clone();
    let app = router(st);
    macro_rules! post {
        ($body:expr) => {
            call(&app, "POST", "secret", "/me/shares", Some($body))
        };
    }

    // Titre Deezer : lien aléatoire de 22 caractères, adresse bâtie sur l'en-tête Host (schéma du reverse proxy).
    let req = axum::http::Request::post("/me/shares")
        .header("authorization", "Bearer secret").header("content-type", "application/json")
        .header("host", "sona.test").header("x-forwarded-proto", "https")
        .body(axum::body::Body::from(r#"{"kind":"track","id":"1"}"#)).unwrap();
    let resp = tower::ServiceExt::oneshot(app.clone(), req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let v = json(&String::from_utf8(axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap());
    let token = v["token"].as_str().unwrap().to_owned();
    assert_eq!(token.len(), 22);
    assert_eq!((v["url"].as_str(), v["title"].as_str(), v["subtitle"].as_str(), v["active"].as_bool(), v["views"].as_i64()),
        (Some(format!("https://sona.test/s/{token}").as_str()), Some("Café"), Some("Art"), Some(true), Some(0)));
    assert_eq!((v["source"].as_str(), v["id"].as_str(), v["expires_at"].is_null()), (Some("deezer"), Some("1"), true));

    // Le lien permanent déjà créé est redonné ; un lien qui expire est toujours un nouveau lien.
    let (s, raw) = post!(r#"{"kind":"track","id":"1"}"#).await;
    assert_eq!((s, json(&raw)["token"].as_str()), (StatusCode::CREATED, Some(token.as_str())));
    let (_, raw) = post!(r#"{"kind":"track","id":"1","expires_in_hours":24}"#).await;
    let temp = json(&raw);
    assert_ne!(temp["token"].as_str(), Some(token.as_str()));
    assert!(temp["expires_at"].as_str().unwrap().starts_with("20"));

    // Playlist : source forcée à « sona », sous-titre « Playlist de … · n titres », accès contrôlé.
    let (_, raw) = call(&app, "POST", "tok-ok", "/me/playlists", Some(r#"{"name":"Ma liste","tracks":[{"source":"deezer","source_id":"1","title":"T","artist":"A"}]}"#)).await;
    let pid = json(&raw)["id"].as_i64().unwrap();
    let (s, raw) = call(&app, "POST", "tok-ok", "/me/shares", Some(&format!(r#"{{"kind":"playlist","source":"deezer","id":"{pid}"}}"#))).await;
    let v = json(&raw);
    assert_eq!((s, v["source"].as_str(), v["subtitle"].as_str(), v["title"].as_str()), (StatusCode::CREATED, Some("sona"), Some("Playlist de Max · 1 titre"), Some("Ma liste")));
    let (s, raw) = post!(&format!(r#"{{"kind":"playlist","id":"{pid}"}}"#)).await; // privée d'un autre compte
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Playlist introuvable.")));

    // Refus : contenu introuvable chez Deezer, genre inconnu, source non portée → Python (404 du faux).
    let (s, raw) = post!(r#"{"kind":"track","id":"404"}"#).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Contenu introuvable : impossible de le partager.")));
    let (s, raw) = post!(r#"{"kind":"clip","id":"1"}"#).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("On ne partage qu'un titre, un album ou une playlist.")));
    assert_eq!(post!(r#"{"kind":"track","source":"youtube","id":"abc"}"#).await.0, StatusCode::NOT_FOUND);
    // Validation FastAPI.
    assert_eq!(json(&post!(r#"{"kind":"track","id":"1","expires_in_hours":0}"#).await.1)["detail"][0]["type"], "greater_than_equal");
    assert_eq!(json(&post!(r#"{"kind":"track","id":"1","expires_in_hours":9999}"#).await.1)["detail"][0]["type"], "less_than_equal");
    assert_eq!(json(&post!(r#"{"kind":"track","id":""}"#).await.1)["detail"][0]["type"], "string_too_short");
    assert_eq!(json(&post!(r#"{"id":"1"}"#).await.1)["detail"][0]["loc"][1], "kind");

    // Liste (les plus récents d'abord, seulement les siens) ; ouverture ; révocation.
    let (_, raw) = call(&app, "GET", "secret", "/me/shares", None).await;
    assert_eq!(json(&raw).as_array().unwrap().len(), 2);
    let (_, raw) = call(&app, "GET", "secret", &format!("/shares/{token}"), None).await;
    let v = json(&raw);
    assert_eq!((v["kind"].as_str(), v["tracks"].as_array().unwrap().len(), v["tracks"][0]["title"].as_str()), (Some("track"), 1, Some("Café")));
    let (s, raw) = call(&app, "GET", "secret", "/shares/trop-court", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Ce lien n'existe pas, a expiré ou a été révoqué.")));
    assert_eq!(call(&app, "DELETE", "tok-ok", &format!("/me/shares/{token}"), None).await.0, StatusCode::NOT_FOUND); // pas le sien
    assert_eq!(call(&app, "DELETE", "secret", &format!("/me/shares/{token}"), None).await, (StatusCode::NO_CONTENT, String::new()));
    let (s, raw) = call(&app, "DELETE", "secret", &format!("/me/shares/{token}"), None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Lien introuvable.")));
    assert_eq!(call(&app, "GET", "secret", &format!("/shares/{token}"), None).await.0, StatusCode::NOT_FOUND);
    let (_, raw) = call(&app, "GET", "secret", "/me/shares", None).await;
    assert_eq!(json(&raw).as_array().unwrap().len(), 1);
    // Un lien expiré n'est plus ouvrable.
    sqlx::query("UPDATE share_links SET expires_at='2000-01-01T00:00:00+00:00' WHERE token=?").bind(temp["token"].as_str().unwrap()).execute(&db).await.unwrap();
    assert_eq!(call(&app, "GET", "secret", &format!("/shares/{}", temp["token"].as_str().unwrap()), None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn json_illisible_comme_python() {
    let app = router(state(&fake_python().await).await);
    for (body, error) in [
        ("{bad", "Expecting property name enclosed in double quotes"),
        (r#"{"a": 1"#, "Expecting ',' delimiter"),
        ("{} x", "Extra data"),
        ("[", "Expecting value"),
        ("{", "Expecting property name enclosed in double quotes"),
        (r#"{"a":"#, "Expecting value"),
        ("[1,", "Expecting value"),
    ] {
        let (s, raw) = call(&app, "POST", "secret", "/me/playlists", Some(body)).await;
        let pos = json(&raw)["detail"][0]["loc"][1].as_i64();
        assert_eq!(pos, Some(body.len() as i64).filter(|_| body.len() > 1 && !body.starts_with("{b") && !body.starts_with("{}")).or(pos), "{body}");
        assert_eq!((s, json(&raw)["detail"][0]["ctx"]["error"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(error)), "{body}");
    }
}

#[tokio::test]
async fn credits_d_un_titre() {
    use axum::extract::Query;
    use std::collections::HashMap;
    let seen: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let log = seen.clone();
    let mb = Router::new()
        .route("/isrc/{isrc}", get(move |Path(isrc): Path<String>, Query(q): Query<HashMap<String, String>>| {
            let log = log.clone();
            async move {
                assert!(!q.contains_key("inc"), "inc=recordings est refusé par MusicBrainz");
                log.lock().unwrap().push(format!("isrc {isrc} {}", q["fmt"]));
                Json(json!({"recordings": [{"id": "rec1"}]}))
            }
        }))
        .route("/recording/{id}", get(|Query(q): Query<HashMap<String, String>>| async move {
            assert_eq!(q["inc"], "artist-rels+work-rels+work-level-rels");
            Json(json!({"relations": [{"type": "producer", "target-type": "artist", "artist": {"name": "Prod"}}]}))
        }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, mb).await.unwrap() });

    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    st.musicbrainz = Arc::new(crate::musicbrainz::MusicBrainz::new(&url));
    let app = router(st);

    let (s, raw) = call(&app, "GET", "secret", "/tracks/deezer/1/credits", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(raw, r#"{"artists":[{"name":"Art","source_id":"9","role":"main"},{"name":"Feat","source_id":"8","role":"featured"}],"credits":[{"role":"Producteur","names":["Prod"]}],"album":"Alb","label":"Lab","release_date":"2020-01-02","genres":["Rap","Pop"],"isrc":"fr123","disc_number":2,"track_number":3,"duration_seconds":200}"#);
    assert_eq!(seen.lock().unwrap().as_slice(), ["isrc FR123 json"]); // ISRC en majuscules, format json
    // Deuxième demande : MusicBrainz n'est pas rappelé (cache).
    call(&app, "GET", "secret", "/tracks/deezer/1/credits", None).await;
    assert_eq!(seen.lock().unwrap().len(), 1);
    // Sans détails : artistes seulement, rien demandé à MusicBrainz ni aux albums.
    let (_, raw) = call(&app, "GET", "secret", "/tracks/deezer/1/credits?details=false", None).await;
    let v = json(&raw);
    assert_eq!((v["credits"].as_array().unwrap().len(), v["label"].is_null(), v["release_date"].as_str()), (0, true, Some("2020")));
    let (s, raw) = call(&app, "GET", "secret", "/tracks/deezer/1/credits?details=peutetre", None).await;
    assert_eq!((s, json(&raw)["detail"][0]["type"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("bool_parsing")));
    assert_eq!(call(&app, "GET", "secret", "/tracks/deezer/404/credits", None).await.0, StatusCode::BAD_GATEWAY);
    assert_eq!(call(&app, "GET", "secret", "/tracks/youtube/x/credits", None).await.0, StatusCode::NOT_FOUND); // Python
}

#[tokio::test]
async fn favoris_et_coeur_lastfm() {
    use axum::{extract::{Form, State}, routing::post};
    use std::{collections::HashMap, sync::Mutex};
    type Log = Arc<Mutex<Vec<HashMap<String, String>>>>;
    let log: Log = Arc::default();
    let lastfm = Router::new()
        .route("/", post(|State(log): State<Log>, Form(f): Form<HashMap<String, String>>| async move {
            let mut signed: std::collections::BTreeMap<String, String> = f.clone().into_iter().collect();
            let sig = signed.remove("api_sig").unwrap_or_default();
            assert_eq!(crate::lastfm::sign(&signed, "S"), sig); // empreinte valable, corps en formulaire
            log.lock().unwrap().push(f);
            Json(json!({}))
        }))
        .with_state(log.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, lastfm).await.unwrap() });

    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    st.lastfm = Some(Arc::new(crate::lastfm::Lastfm::new(&url, "K", "S")));
    let db = st.db.clone();
    sqlx::query("UPDATE app_accounts SET lastfm_session_key='SKX' WHERE id=8").execute(&db).await.unwrap();
    let app = router(st);
    let body = |id: &str| format!(r#"{{"source":"deezer","source_id":"{id}"}}"#);

    // Ajout d'un titre : fiche gardée, ♥ envoyé une seule fois (le deuxième ajout n'ajoute rien).
    assert_eq!(call(&app, "POST", "tok-ok", "/library/track", Some(&body("1"))).await, (StatusCode::NO_CONTENT, String::new()));
    assert_eq!(call(&app, "POST", "tok-ok", "/library/track", Some(&body("1"))).await.0, StatusCode::NO_CONTENT);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    {
        let got = log.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0]["method"].as_str(), got[0]["sk"].as_str(), got[0]["track"].as_str(), got[0]["artist"].as_str()), ("track.love", "SKX", "Café", "Art"));
    }
    let (_, raw) = call(&app, "GET", "tok-ok", "/library/track", None).await;
    let v = json(&raw);
    assert_eq!((v["total"].as_i64(), v["items"][0]["subtitle"].as_str(), v["items"][0]["track"]["title"].as_str()), (Some(1), Some("Art • Alb"), Some("Café")));
    // Album et artiste : sans ♥ ; fiche de titre seulement pour les titres.
    assert_eq!(call(&app, "POST", "tok-ok", "/library/album", Some(&body("5"))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&app, "POST", "tok-ok", "/library/artist", Some(&body("9"))).await.0, StatusCode::NO_CONTENT);
    let (_, raw) = call(&app, "GET", "tok-ok", "/library/artist", None).await;
    assert_eq!((json(&raw)["items"][0]["title"].as_str(), json(&raw)["items"][0]["subtitle"].is_null(), json(&raw)["items"][0]["cover_url"].as_str()), (Some("Art"), true, Some("http://p")));
    assert_eq!(log.lock().unwrap().len(), 1);

    // Retrait : « non ♥ » avec l'artiste lu dans le sous-titre ; retirer l'inconnu ne casse rien.
    assert_eq!(call(&app, "DELETE", "tok-ok", "/library/track/deezer/1", None).await, (StatusCode::NO_CONTENT, String::new()));
    assert_eq!(call(&app, "DELETE", "tok-ok", "/library/track/deezer/1", None).await.0, StatusCode::NO_CONTENT);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let got = log.lock().unwrap();
    assert_eq!((got.len(), got[1]["method"].as_str(), got[1]["artist"].as_str()), (2, "track.unlove", "Art"));
    drop(got);

    // Un exclu se range aussi dans la bibliothèque, avec sa fiche du jour ; inconnu : 404 ; supprimé, il en sort.
    sqlx::query("INSERT INTO exclusives (id, title, artist, artist_source, artist_source_id, kind, mime, filename, size, chunks, created_at) VALUES ('ex1', 'Inconnu', 'Zeu', 'deezer', '42', 'inedit', 'audio/flac', 'a.flac', 1, '[]', '2026')").execute(&db).await.unwrap();
    let ex = |id: &str| format!(r#"{{"source":"exclusive","source_id":"{id}"}}"#);
    assert_eq!(call(&app, "POST", "tok-ok", "/library/track", Some(&ex("ex1"))).await.0, StatusCode::NO_CONTENT);
    let v = json(&call(&app, "GET", "tok-ok", "/library/track", None).await.1);
    let t = &v["items"][0]["track"];
    assert_eq!((v["items"][0]["source"].as_str(), t["title"].as_str(), t["tag"].as_str(), t["artist_source"].as_str()), (Some("exclusive"), Some("Inconnu"), Some("Inédit"), Some("deezer")));
    let (s, raw) = call(&app, "POST", "tok-ok", "/library/track", Some(&ex("fantome"))).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Exclu inconnu.")));
    crate::repo::exclusive_delete(&db, "ex1").await.unwrap();
    assert_eq!(json(&call(&app, "GET", "tok-ok", "/library/track", None).await.1)["total"], 0);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    log.lock().unwrap().truncate(2); // le ♥ de l'exclu, hors du décompte qui suit

    // Sans compte Last.fm (ancien jeton) : aucun ♥. Erreurs : genre inconnu, Deezer, source non portée → Python.
    assert_eq!(call(&app, "POST", "secret", "/library/track", Some(&body("1"))).await.0, StatusCode::NO_CONTENT);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(log.lock().unwrap().len(), 2);
    let (s, raw) = call(&app, "POST", "tok-ok", "/library/disque", Some(&body("1"))).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Type inconnu : disque (attendu : ('track', 'album', 'artist'))")));
    let (s, raw) = call(&app, "POST", "tok-ok", "/library/track", Some(&body("404"))).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_GATEWAY, Some("Deezer : no data (code 800)")));
    assert_eq!(call(&app, "POST", "tok-ok", "/library/track", Some(r#"{"source":"youtube","source_id":"x"}"#)).await, (StatusCode::OK, "py".to_owned())); // relayé : le faux Python répond
    assert_eq!(json(&call(&app, "POST", "tok-ok", "/library/track", Some(r#"{"source":"deezer"}"#)).await.1)["detail"][0]["loc"][1], "source_id");
}

#[tokio::test]
async fn radios_et_moments() {
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    crate::app::tests::befriend(&mut st).await;
    let app = router(st);

    // Moments : posés par soi, vus avec ses amis ; texte blanc → null ; seuls les siens se retirent.
    let (s, raw) = call(&app, "POST", "tok-ok", "/moments/deezer/1", Some(r#"{"position":12.5,"emoji":"🔥","text":"  ce drop  "}"#)).await;
    assert_eq!((s, raw.as_str()), (StatusCode::OK, r#"{"id":1}"#));
    call(&app, "POST", "tok-admin", "/moments/deezer/1", Some(r#"{"position":3,"emoji":"❤️","text":"   "}"#)).await;
    let (_, raw) = call(&app, "GET", "tok-ok", "/moments/deezer/1", None).await;
    assert_eq!(raw, r#"[{"id":2,"position":3.0,"emoji":"❤️","text":null,"name":"Adm","avatar_url":null,"is_me":false},{"id":1,"position":12.5,"emoji":"🔥","text":"ce drop","name":"Toi","avatar_url":null,"is_me":true}]"#);
    let (_, raw) = call(&app, "GET", "secret", "/moments/deezer/1", None).await; // l'ancien jeton n'a pas d'amis
    assert_eq!(raw, "[]");
    assert_eq!(call(&app, "DELETE", "tok-ok", "/moments/2", None).await.1, r#"{"deleted":true}"#); // pas le sien : rien ne change
    assert_eq!(json(&call(&app, "GET", "tok-ok", "/moments/deezer/1", None).await.1).as_array().unwrap().len(), 2);
    call(&app, "DELETE", "tok-ok", "/moments/1", None).await;
    assert_eq!(json(&call(&app, "GET", "tok-ok", "/moments/deezer/1", None).await.1).as_array().unwrap().len(), 1);
    // Validation FastAPI.
    for (body, kind) in [(r#"{"position":-1,"emoji":"x"}"#, "greater_than_equal"), (r#"{"position":7201,"emoji":"x"}"#, "less_than_equal"), (r#"{"position":1,"emoji":""}"#, "string_too_short"), (r#"{"position":1,"emoji":"x","text":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#, "string_too_long")] {
        assert_eq!(json(&call(&app, "POST", "tok-ok", "/moments/deezer/1", Some(body)).await.1)["detail"][0]["type"], kind, "{body}");
    }
    assert_eq!(json(&call(&app, "DELETE", "tok-ok", "/moments/abc", None).await.1)["detail"][0]["loc"][1], "moment_id");
}

#[tokio::test]
async fn resolution_de_liens() {
    let mut st = state(&fake_python().await).await;
    st.deezer = Arc::new(Deezer::new(&fake_deezer(Arc::new(AtomicUsize::new(0))).await));
    st.apple = Arc::new(crate::apple::Apple::new(&fake_apple().await));
    let app = router(st);
    macro_rules! resolve {
        ($text:expr) => {
            call(&app, "POST", "secret", "/resolve", Some(&json!({ "text": $text }).to_string()))
        };
    }

    // Titre, album, artiste, playlist Deezer : le lien est lu au milieu d'un texte libre.
    let (s, raw) = resolve!("regarde ça https://www.deezer.com/fr/track/1 stp").await;
    let v = json(&raw);
    assert_eq!((s, v["kind"].as_str(), v["track"]["title"].as_str(), v["album"].is_null(), v["artist"].is_null()), (StatusCode::OK, Some("track"), Some("Café"), true, true));
    assert!(raw.starts_with(r#"{"kind":"track","track":{"source":"deezer""#) && raw.ends_with(r#","album":null,"artist":null}"#), "{raw}");
    assert_eq!(json(&resolve!("https://deezer.com/album/5").await.1)["album"]["title"], "Alb");
    assert_eq!(json(&resolve!("https://deezer.com/artist/9").await.1)["artist"]["name"], "Art");
    let v = json(&resolve!("https://deezer.com/playlist/7").await.1);
    assert_eq!((v["kind"].as_str(), v["album"]["artist"].as_str()), (Some("playlist"), Some("Moi")));
    // Apple : titre (?i=), album ; une playlist Apple ou Spotify n'est pas supportée ici.
    assert_eq!(json(&resolve!("https://music.apple.com/fr/album/foo/200?i=100").await.1)["track"]["source_id"], "100");
    assert_eq!(json(&resolve!("https://music.apple.com/us/album/foo/200").await.1)["album"]["track_count"], 2);
    let (s, raw) = resolve!("https://music.apple.com/fr/playlist/mix/pl.u-abc").await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Type de contenu non supporté pour apple.")));
    let (s, raw) = resolve!("https://open.spotify.com/playlist/37i9dQ").await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Type de contenu non supporté pour spotify.")));
    // Rien de reconnu → 400 ; erreur du fournisseur → 502 ; YouTube sans yt-dlp → Python.
    for text in ["pas de lien", "https://example.com/x", "https://soundcloud.com/discover"] {
        let (s, raw) = resolve!(text).await;
        assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Aucun lien reconnu dans ce texte.")), "{text}");
    }
    assert_eq!(resolve!("https://www.deezer.com/track/404").await.0, StatusCode::BAD_GATEWAY);
    assert_eq!(resolve!("https://youtu.be/abcdefg").await.0, StatusCode::NOT_FOUND); // le faux Python n'a pas la route
    assert_eq!(resolve!("https://soundcloud.com/user/track").await.0, StatusCode::BAD_GATEWAY); // SoundCloud injoignable ici
    let (s, raw) = resolve!("https://soundcloud.com/user/sets/mix").await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Type de contenu non supporté pour soundcloud.")));
    assert_eq!(json(&call(&app, "POST", "secret", "/resolve", Some("{}")).await.1)["detail"][0]["loc"][1], "text");
}

#[tokio::test]
async fn flux_depuis_le_cache() {
    use axum::{body::{Body, to_bytes}, http::{Request, header}};
    let dir = std::env::temp_dir().join(format!("sona-stream-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Café été.m4a");
    let data: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&file, &data).unwrap();

    let st = state(&fake_python().await).await;
    for (src, id, fmt, q, path) in [("deezer", "1", "auto", "best", file.to_str().unwrap()), ("deezer", "2", "auto", "best", "/nexiste/pas.mp3")] {
        sqlx::query("INSERT INTO stream_cache VALUES (?, ?, ?, ?, ?, 'audio/mp4', 'x')").bind(src).bind(id).bind(fmt).bind(q).bind(path).execute(&st.db).await.unwrap();
    }
    let app = router(st);
    let get = |path: &str, range: Option<&str>, extra: Option<(&str, &str)>| {
        let mut r = Request::get(path).header(header::AUTHORIZATION, "Bearer secret");
        if let Some(v) = range { r = r.header(header::RANGE, v); }
        if let Some((k, v)) = extra { r = r.header(k, v); }
        tower::ServiceExt::oneshot(app.clone(), r.body(Body::empty()).unwrap())
    };

    // Fichier entier : mêmes en-têtes que FileResponse (nom encodé, étiquette, Accept-Ranges).
    let resp = get("/stream/deezer/1", None, None).await.unwrap();
    let h = resp.headers().clone();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!((h["content-type"].to_str().unwrap(), h["content-length"].to_str().unwrap(), h["accept-ranges"].to_str().unwrap()), ("audio/mp4", "1000", "bytes"));
    assert_eq!(h["content-disposition"], "attachment; filename*=utf-8''Caf%C3%A9%20%C3%A9t%C3%A9.m4a");
    assert!(h["etag"].to_str().unwrap().starts_with('"') && h["last-modified"].to_str().unwrap().ends_with(" GMT"));
    assert_eq!(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()[..], &data[..]);
    let etag = h["etag"].to_str().unwrap().to_owned();

    // Intervalles : début-fin, ouvert, fin de fichier (-n), borne au-delà de la taille.
    for (range, (a, b)) in [("bytes=0-9", (0, 10)), ("bytes=990-", (990, 1000)), ("bytes=-5", (995, 1000)), ("bytes=10-5000", (10, 1000))] {
        let resp = get("/stream/deezer/1", Some(range), None).await.unwrap();
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT, "{range}");
        assert_eq!(resp.headers()["content-range"].to_str().unwrap(), format!("bytes {a}-{}/1000", b - 1), "{range}");
        assert_eq!(resp.headers()["content-length"].to_str().unwrap(), (b - a).to_string());
        assert_eq!(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()[..], &data[a..b], "{range}");
    }
    // `If-Range` qui ne correspond pas : fichier entier. NB : chaque lecture « touche » le fichier (comme Python),
    // donc l'étiquette de la réponse précédente est déjà périmée à la lecture suivante, ici comme chez Python.
    assert_eq!(get("/stream/deezer/1", Some("bytes=0-9"), Some(("if-range", "\"autre\""))).await.unwrap().status(), StatusCode::OK);
    let _ = etag;

    // Tout ce qui n'est pas un cas simple part chez Python (le faux Python n'a pas la route → 404).
    for (p, range) in [("/stream/deezer/1", Some("bytes=0-1,5-6")), ("/stream/deezer/1", Some("bytes=5000-")), ("/stream/deezer/1", Some("octets=0-1")),
        ("/stream/deezer/2", None), ("/stream/deezer/9", None), ("/stream/exclusive/x", None), ("/stream/local/x", None), ("/stream/deezer/1?format=mp3", None)] {
        assert_eq!(get(p, range, None).await.unwrap().status(), StatusCode::NOT_FOUND, "{p} {range:?}");
    }
    // Validation FastAPI, jeton dans l'adresse pour une balise <audio>, sans jeton.
    let (s, raw) = call(&app, "GET", "secret", "/stream/deezer/1?quality=hifi", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Qualité inconnue : hifi")));
    let (_, raw) = call(&app, "GET", "secret", "/stream/deezer/1?format=ogg", None).await;
    assert_eq!(json(&raw)["detail"], "Format inconnu : ogg");
    assert_eq!(call(&app, "GET", "secret", "/stream/deezer/1?live=zz", None).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let resp = tower::ServiceExt::oneshot(app.clone(), Request::get("/stream/deezer/1?token=secret").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = tower::ServiceExt::oneshot(app.clone(), Request::get("/stream/deezer/1").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Titres annoncés d'avance : réponse immédiate, même pour un exclu inconnu ou une source qu'on ne sait pas préparer.
    let ahead = r#"{"tracks":[{"source":"deezer","source_id":"1"},{"source":"exclusive","source_id":"x"},{"source":"local","source_id":"x"}]}"#;
    assert_eq!(call(&app, "POST", "secret", "/stream/ahead", Some(ahead)).await.0, StatusCode::ACCEPTED);
    assert_eq!(call(&app, "POST", "secret", "/stream/ahead?quality=hifi", Some(ahead)).await.0, StatusCode::BAD_REQUEST);
    std::fs::remove_dir_all(&dir).ok();
}

/// Une personne qui zappe : seuls les deux derniers titres comptent encore comme écoutés.
#[tokio::test]
async fn titres_passes_oublies() {
    let st = state(&fake_python().await).await;
    let k = |i: usize| crate::playback::key("deezer", &i.to_string(), "auto", "best");
    for i in 0..30 {
        st.playback.opened(7, &k(i));
    }
    st.playback.opened(7, &k(29)); // reprise du même titre (saut dans le morceau)
    st.playback.opened(8, &k(3));
    let on: Vec<usize> = (0..30).filter(|i| st.playback.still_on(7, &k(*i))).collect();
    assert_eq!(on, [28, 29]);
    assert!(st.playback.still_on(8, &k(3)));
}
