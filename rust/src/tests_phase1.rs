//! Tests de la phase 1 : comptes, administration, lien public, playlists.
//! Jeux d'essai (voir `app::tests::SEED`) : `secret` = ancien jeton unique (espace 1),
//! `tok-ok` = compte Max (espace 80), `tok-admin` = admin, `tok-pending` = compte en attente.

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

use crate::app::{
    router,
    tests::{call, fake_python, json, state},
};

#[tokio::test]
async fn comptes_admin_et_lien_public() {
    let app = router(state(&fake_python().await).await);

    // Config publique et retour Last.fm : adresses encodées comme httpx le fait.
    let (s, raw) = call(&app, "GET", "x", "/auth/config", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        raw,
        r#"{"lastfm_enabled":true,"auth_url":"https://www.last.fm/api/auth/?api_key=K&cb=encre%3A%2F%2Flastfm","api_key":"K","supabase_url":null,"supabase_anon_key":null,"google_client_id":null}"#
    );
    let resp = app
        .clone()
        .oneshot(Request::get("/auth/lastfm/callback?token=a%20b").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(
        (resp.status(), resp.headers()[header::LOCATION].to_str().unwrap()),
        (StatusCode::FOUND, "encre://lastfm?token=a%20b")
    );
    let (s, raw) = call(&app, "GET", "x", "/auth/lastfm/callback", None).await;
    assert_eq!((s, json(&raw)["detail"][0]["type"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("missing")));

    // Déconnexion : le jeton cesse de marcher ; sans en-tête, 401.
    assert_eq!(call(&app, "POST", "tok-out", "/auth/logout", None).await, (StatusCode::NO_CONTENT, String::new()));
    assert_eq!(call(&app, "GET", "tok-out", "/auth/me", None).await.0, StatusCode::UNAUTHORIZED);
    let resp = app.clone().oneshot(Request::post("/auth/logout").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Administration : réservée aux admins ; en attente d'abord, puis les plus récents.
    let (s, raw) = call(&app, "GET", "tok-ok", "/admin/accounts", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::FORBIDDEN, Some("Réservé aux administrateurs.")));
    let names: Vec<String> = json(&call(&app, "GET", "secret", "/admin/accounts", None).await.1)
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["username"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["Lola", "Adm", "Max"]);
    let (s, raw) = call(&app, "POST", "tok-admin", "/admin/accounts/9/demote", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Impossible de te retirer ton propre accès.")));
    let (s, raw) = call(&app, "POST", "tok-admin", "/admin/accounts/7/approve", None).await;
    assert_eq!((s, json(&raw)["status"].as_str()), (StatusCode::OK, Some("approved")));
    assert_eq!(call(&app, "GET", "tok-pending", "/history", None).await.0, StatusCode::OK); // session gardée
    let (_, raw) = call(&app, "POST", "tok-admin", "/admin/accounts/7/promote", None).await;
    assert_eq!(json(&raw)["is_admin"], true);
    assert_eq!(call(&app, "POST", "tok-admin", "/admin/accounts/7/reject", None).await.0, StatusCode::OK);
    assert_eq!(call(&app, "GET", "tok-pending", "/auth/me", None).await.0, StatusCode::UNAUTHORIZED); // sessions fermées
    let (s, raw) = call(&app, "POST", "tok-admin", "/admin/accounts/7/zzz", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Action inconnue : zzz")));
    let (s, raw) = call(&app, "POST", "tok-admin", "/admin/accounts/99/approve", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Compte introuvable.")));
    assert_eq!(json(&call(&app, "POST", "tok-admin", "/admin/accounts/abc/approve", None).await.1)["detail"][0]["loc"][1], "account_id");

    // Lien public : créé, relu, changé (l'ancien meurt), page servie, supprimé.
    assert_eq!(call(&app, "GET", "tok-ok", "/me/public-link", None).await.1, r#"{"token":null}"#);
    let t1 = json(&call(&app, "POST", "tok-ok", "/me/public-link", None).await.1)["token"].as_str().unwrap().to_owned();
    assert_eq!(t1.len(), 16);
    assert_eq!(json(&call(&app, "GET", "tok-ok", "/me/public-link", None).await.1)["token"], t1.as_str());
    let t2 = json(&call(&app, "POST", "tok-ok", "/me/public-link", None).await.1)["token"].as_str().unwrap().to_owned();
    assert_ne!(t1, t2);
    let page = |t: &str| Request::get(format!("/p/{t}")).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(page(&t2)).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["x-robots-tag"], "noindex");
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(app.clone().oneshot(page(&t1)).await.unwrap().status(), StatusCode::NOT_FOUND);
    assert_eq!(app.clone().oneshot(page("court")).await.unwrap().status(), StatusCode::NOT_FOUND);
    assert_eq!(call(&app, "DELETE", "tok-ok", "/me/public-link", None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&app, "GET", "tok-ok", "/me/public-link", None).await.1, r#"{"token":null}"#);
    assert_eq!(app.clone().oneshot(page(&t2)).await.unwrap().status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn playlists() {
    let mut st = state(&fake_python().await).await;
    crate::app::tests::befriend(&mut st).await;
    let db = st.db.clone();
    let app = router(st);
    // Propriétaire : Max (`tok-ok`). Son ami : Adm (`tok-admin`).
    let (own, other) = ("tok-ok", "tok-admin");
    let tr = |id: &str, src: &str| {
        format!(
            r#"{{"source":"{src}","source_id":"{id}","title":"T{id}","artist":"Art","duration_seconds":100,"cover_url":"http://c/{id}","bpm":99.0,"artists":[{{"name":"x"}}]}}"#
        )
    };

    // Création : nom blanc → nom par défaut ; champs que la playlist ne garde pas : ignorés.
    let body = format!(r#"{{"name":"  ","tracks":[{},{}]}}"#, tr("1", "deezer"), tr("2", "spotify"));
    let (s, raw) = call(&app, "POST", own, "/me/playlists", Some(&body)).await;
    let v = json(&raw);
    assert_eq!(
        (s, v["name"].as_str(), v["track_count"].as_i64(), v["duration_seconds"].as_i64()),
        (StatusCode::CREATED, Some("Nouvelle playlist"), Some(2), Some(200))
    );
    assert_eq!((v["is_owner"].as_bool(), v["can_edit"].as_bool(), v["covers"].as_array().unwrap().len()), (Some(true), Some(true), 2));
    assert!(v["entries"][0]["track"]["bpm"].is_null() && v["entries"][0]["track"]["artists"].as_array().unwrap().is_empty());
    assert!(
        raw.starts_with(r#"{"id":1,"name":"Nouvelle playlist","description":null,"cover_url":null,"covers":["http://c/1","http://c/2"],"origin":null,"track_count":2,"#),
        "{raw}"
    );
    let id = v["id"].as_i64().unwrap();
    let path = format!("/me/playlists/{id}");
    // « Mes fichiers » : seuls les siens.
    let (s, raw) = call(&app, "POST", own, "/me/playlists", Some(&format!(r#"{{"name":"f","tracks":[{}]}}"#, tr("absent", "upload")))).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Fichier introuvable.")));
    // Exclus : acceptés avec leur fiche complète ; un inconnu est refusé ; supprimé, il quitte la playlist.
    sqlx::query("INSERT INTO exclusives (id, title, artist, artist_source, artist_source_id, kind, mime, filename, size, chunks, created_at) VALUES ('ex1', 'Nom du jour', 'FEMTOGO', 'deezer', '42', 'inedit', 'audio/flac', 'a.flac', 1, '[]', '2026')").execute(&db).await.unwrap();
    let (s, raw) = call(&app, "POST", own, "/me/playlists", Some(&format!(r#"{{"name":"e","tracks":[{},{}]}}"#, tr("ex1", "exclusive"), tr("9", "deezer")))).await;
    assert_eq!(s, StatusCode::CREATED, "{raw}");
    let x = json(&raw);
    let t = &x["entries"][0]["track"];
    assert_eq!((t["title"].as_str(), t["tag"].as_str(), t["exclusive"].as_bool(), t["artist_source"].as_str(), t["quality"].as_str()), (Some("Nom du jour"), Some("Inédit"), Some(true), Some("deezer"), Some("FLAC")));
    assert!(t["cover_url"].as_str().unwrap().contains("/exclusives/cover/ex1") && x["entries"][1]["track"].get("tag").is_none());
    let (s, raw) = call(&app, "POST", own, "/me/playlists", Some(&format!(r#"{{"name":"f","tracks":[{}]}}"#, tr("fantome", "exclusive")))).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::NOT_FOUND, Some("Exclu inconnu.")));
    crate::repo::exclusive_delete(&db, "ex1").await.unwrap();
    let extra = format!("/me/playlists/{}", x["id"]);
    assert_eq!(json(&call(&app, "GET", own, &extra, None).await.1)["entries"].as_array().unwrap().len(), 1);
    assert_eq!(call(&app, "DELETE", own, &extra, None).await.0, StatusCode::NO_CONTENT);
    let (e1, e2) = (v["entries"][0]["entry_id"].as_i64().unwrap(), v["entries"][1]["entry_id"].as_i64().unwrap());

    // Validation : 422 (longueur) avant 400 (source inconnue) ; listes bornées.
    let (s, raw) = call(&app, "POST", own, "/me/playlists", Some(r#"{"name":""}"#)).await;
    assert_eq!((s, json(&raw)["detail"][0]["type"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("string_too_short")));
    let bad = format!(r#"{{"name":"x","tracks":[{},{},{}]}}"#, tr("1", "zeta"), tr("2", "alpha"), tr("3", "deezer"));
    let (s, raw) = call(&app, "POST", own, "/me/playlists", Some(&bad)).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Source inconnue : alpha, zeta")));
    let (s, raw) = call(&app, "POST", own, &format!("{path}/tracks"), Some(r#"{"tracks":[]}"#)).await;
    assert_eq!((s, json(&raw)["detail"][0]["type"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("too_short")));

    // Ajout, ordre (inconnus et doublons écartés, absents à la suite), retrait.
    let add = |n: &str| format!(r#"{{"tracks":[{}]}}"#, tr(n, "deezer"));
    let (_, raw) = call(&app, "POST", own, &format!("{path}/tracks"), Some(&add("3"))).await;
    let e3 = json(&raw)["entries"][2]["entry_id"].as_i64().unwrap();
    let order_body = format!(r#"{{"entry_ids":[{e3},999,{e3},{e2}]}}"#);
    let (_, raw) = call(&app, "PUT", own, &format!("{path}/order"), Some(&order_body)).await;
    let order: Vec<i64> = json(&raw)["entries"].as_array().unwrap().iter().map(|e| e["entry_id"].as_i64().unwrap()).collect();
    assert_eq!(order, [e3, e2, e1]);
    let (_, raw) = call(&app, "DELETE", own, &format!("{path}/tracks/{e2}"), None).await;
    assert_eq!(json(&raw)["track_count"], 2);

    // Modification : `null` ≠ absent, comme `exclude_unset`.
    let (_, raw) = call(&app, "PATCH", own, &path, Some(r#"{"name":"Ma liste","description":"d"}"#)).await;
    assert_eq!((json(&raw)["name"].as_str(), json(&raw)["description"].as_str()), (Some("Ma liste"), Some("d")));
    let (_, raw) = call(&app, "PATCH", own, &path, Some(r#"{"description":null}"#)).await;
    assert_eq!((json(&raw)["name"].as_str(), json(&raw)["description"].is_null()), (Some("Ma liste"), true));
    let (_, raw) = call(&app, "PATCH", own, &path, Some(r#"{"name":null}"#)).await;
    assert_eq!(json(&raw)["name"], "Nouvelle playlist");
    let (s, raw) = call(&app, "PATCH", own, &path, Some(r#"{"visibility":"public"}"#)).await;
    assert_eq!(
        (s, json(&raw)["detail"].as_str()),
        (StatusCode::BAD_REQUEST, Some("Visibilité inconnue (attendu : private, friends, collaborative)"))
    );
    assert_eq!(call(&app, "PATCH", own, &path, Some(r#"{"visibility":null}"#)).await.0, StatusCode::BAD_REQUEST);

    // Droits : privée = invisible (404) ; « amis » lisible ; « à plusieurs » modifiable.
    assert_eq!(call(&app, "GET", other, &path, None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, "DELETE", other, &path, None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(json(&call(&app, "GET", other, "/me/playlists", None).await.1).as_array().unwrap().len(), 0);
    call(&app, "PATCH", own, &path, Some(r#"{"visibility":"friends"}"#)).await;
    assert_eq!(call(&app, "GET", other, &path, None).await.0, StatusCode::OK);
    assert_eq!(call(&app, "POST", other, &format!("{path}/tracks"), Some(&add("4"))).await.0, StatusCode::NOT_FOUND);
    call(&app, "PATCH", own, &path, Some(r#"{"visibility":"collaborative"}"#)).await;
    let (s, raw) = call(&app, "POST", other, &format!("{path}/tracks"), Some(&add("4"))).await;
    let v = json(&raw);
    assert_eq!((s, v["track_count"].as_i64(), v["is_owner"].as_bool(), v["can_edit"].as_bool()), (StatusCode::OK, Some(3), Some(false), Some(true)));
    assert_eq!(v["owner_name"], "Max");
    assert!(v["origin_url"].is_null());
    let (_, raw) = call(&app, "GET", other, "/me/playlists", None).await; // « à plusieurs » : dans la liste de l'autre
    assert_eq!(json(&raw).as_array().unwrap().len(), 1);

    // Suppression ; identifiant non entier → 422 ; un lien qui n'est pas une playlist est refusé.
    assert_eq!(call(&app, "DELETE", own, &path, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&app, "GET", own, &path, None).await.0, StatusCode::NOT_FOUND);
    let (s, raw) = call(&app, "GET", own, "/me/playlists/abc", None).await;
    assert_eq!((s, json(&raw)["detail"][0]["loc"][1].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("playlist_id")));
    assert_eq!(call(&app, "POST", own, "/me/playlists/import", Some("{}")).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(call(&app, "POST", own, "/me/playlists/import", Some(r#"{"url":"sans lien"}"#)).await.0, StatusCode::BAD_REQUEST);
    let (s, raw) = call(&app, "POST", own, "/me/playlists/import", Some(r#"{"url":"https://youtu.be/abcdefg"}"#)).await;
    assert_eq!((s, json(&raw)["detail"].as_str()), (StatusCode::BAD_REQUEST, Some("Ce lien n'est pas celui d'une playlist.")));
}
