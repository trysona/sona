//! Artistes privés (`privacy.rs`) : un compte non autorisé n'obtient rien, ni par les listes ni par identifiant direct.

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

use crate::app::{
    AppState, router,
    tests::{befriend, call, fake_python, json, state},
};

const SECRET: &str = "5ec7e70000000001";

/// Max (#8, `tok-ok`) et Adm (#9, `tok-admin`, administrateur) sont amis ; seul l'ancien jeton (`secret`) est propriétaire.
async fn world() -> (Router, AppState) {
    let mut s = state(&fake_python().await).await;
    befriend(&mut s).await;
    std::sync::Arc::get_mut(&mut s.settings).unwrap().owner_uid = Some("u-owner".into());
    for (id, title, artist, source, sid, kind) in [
        (SECRET, "Chambre noire", "Zecki", Some("exclusive"), Some("zecki"), "exclu"),
        ("5ec7e70000000002", "Démo cachée", "ZECKI", None, None, "exclu"),
        ("0000000000000003", "Libre", "Strano", Some("exclusive"), Some("strano"), "exclu"),
        ("0000000000000004", "Pression", "Ziak", Some("deezer"), Some("9"), "titre"),
    ] {
        sqlx::query("INSERT INTO exclusives (id, title, artist, artist_source, artist_source_id, kind, mime, filename, size, chunks, created_at) VALUES (?, ?, ?, ?, ?, ?, 'audio/flac', 'a.flac', 1, '[]', '2026')")
            .bind(id).bind(title).bind(artist).bind(source).bind(sid).bind(kind).execute(&s.db).await.unwrap();
    }
    (router(s.clone()), s)
}

fn clean(text: &str) -> bool {
    let low = text.to_lowercase();
    !["zecki", "chambre noire", "cachée", "5ec7e7"].iter().any(|w| low.contains(w))
}

async fn grant(s: &AppState, uid: &str) {
    sqlx::query("INSERT INTO artist_access (source, source_id, uid) VALUES ('exclusive', 'zecki', ?)").bind(uid).execute(&s.db).await.unwrap();
}

#[tokio::test]
async fn zecki_est_prive_des_le_schema() {
    let (app, s) = world().await;
    let titles = |raw: String| json(&raw)["tracks"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(titles(call(&app, "GET", "secret", "/exclusives", None).await.1).len(), 3);
    // Ni un ami, ni un autre administrateur.
    for token in ["tok-ok", "tok-admin"] {
        let (code, raw) = call(&app, "GET", token, "/exclusives", None).await;
        assert_eq!((code, titles(raw.clone())), (StatusCode::OK, vec!["Libre".to_owned()]));
        assert!(clean(&raw));
        // L'artiste qui n'a que des titres d'album est rendu à part.
        assert_eq!(json(&raw)["album_tracks"][0]["title"], "Pression");
    }
    // Compte choisi : tout s'ouvre, avec des pochettes signées.
    grant(&s, "u-8").await;
    let (_, raw) = call(&app, "GET", "tok-ok", "/exclusives", None).await;
    let cover = json(&raw)["tracks"].as_array().unwrap().iter().find(|t| t["source_id"] == SECRET).unwrap()["cover_url"].as_str().unwrap().to_owned();
    assert!(cover.contains("&k="), "{cover}");
    let path = &cover[cover.find("/exclusives").unwrap()..];
    let open = |p: String| { let app = app.clone(); async move { app.oneshot(Request::get(p).body(Body::empty()).unwrap()).await.unwrap() } };
    let resp = open(path.to_owned()).await;
    assert_eq!((resp.status(), resp.headers()[header::CACHE_CONTROL].to_str().unwrap()), (StatusCode::OK, "private, max-age=3600"));
    assert_eq!(open(format!("/exclusives/cover/{SECRET}")).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(open(format!("/exclusives/cover/{SECRET}?k=")).await.status(), StatusCode::NOT_FOUND);
    // Réglage changé : l'ancienne adresse est morte.
    sqlx::query("UPDATE artist_privacy SET rev=rev+1").execute(&s.db).await.unwrap();
    assert_eq!(open(path.to_owned()).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(open("/exclusives/cover/0000000000000003".into()).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn rien_par_identifiant_direct() {
    let (app, s) = world().await;
    let gets = [
        format!("/stream/exclusive/{SECRET}"), format!("/stream/exclusive/{SECRET}?token=tok-ok"), format!("/stream/exclusive/%35{}", &SECRET[1..]), format!("/tracks/exclusive/{SECRET}"),
        format!("/tracks/exclusive/{SECRET}/credits"), format!("/exclusives/{SECRET}/versions"), format!("/analysis/exclusive/{SECRET}"), format!("/karaoke/exclusive/{SECRET}"),
        format!("/stream/exclusive/{SECRET}/karaoke/vocals"), format!("/moments/exclusive/{SECRET}"), format!("/instrumental/exclusive/{SECRET}"), "/artists/exclusive/zecki/exclusives".into(),
        "/artists/%65xclusive/zecki/discography".into(), "/artists/exclusive/zecki/personas".into(), "/lyrics?artist=Zecki&title=x".into(),
    ];
    for path in &gets {
        let (code, raw) = call(&app, "GET", "tok-ok", path, None).await;
        assert_eq!(code, StatusCode::NOT_FOUND, "{path}");
        assert!(clean(&raw), "{path} {raw}");
    }
    let track = format!(r#"{{"source":"exclusive","source_id":"{SECRET}","title":"t","artist":"a"}}"#);
    let sneaky = format!(r#"{{"name":"x","tracks":[{{"source":"exclusive","source_id":"\u0035{}","title":"t","artist":"a"}}]}}"#, &SECRET[1..]);
    for (path, body) in [(format!("/stream/exclusive/{SECRET}/prepare"), None), ("/me/playlists".into(), Some(sneaky)), ("/stream/ahead".into(), Some(format!(r#"{{"tracks":[{track}]}}"#)))] {
        assert_eq!(call(&app, "POST", "tok-ok", &path, body.as_deref()).await.0, StatusCode::NOT_FOUND, "{path}");
    }
    assert_eq!(call(&app, "PATCH", "tok-admin", &format!("/exclusives/{SECRET}"), Some(r#"{"title":"volé"}"#)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, "DELETE", "tok-admin", &format!("/exclusives/{SECRET}"), None).await.0, StatusCode::NOT_FOUND);
    // Sans compte valable : reconnexion demandée, comme partout.
    assert_eq!(call(&app, "GET", "faux", &gets[0], None).await.0, StatusCode::UNAUTHORIZED);
    // Autorisé : la fiche s'ouvre.
    grant(&s, "u-8").await;
    assert_eq!(call(&app, "GET", "tok-ok", &format!("/tracks/exclusive/{SECRET}"), None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn aucune_reponse_ne_le_mentionne() {
    let (app, s) = world().await;
    let cover = format!("http://sona.test/exclusives/cover/{SECRET}?v=0");
    let track = format!(r#"{{"source":"exclusive","source_id":"{SECRET}","title":"Chambre noire","artist":"Zecki","album":"Disque","cover_url":"{cover}","artist_source_id":"zecki","duration_seconds":120}}"#);
    // L'administrateur, autorisé, écoute, range, partage et invite ; Max a d'anciennes traces d'avant le passage en privé.
    grant(&s, "u-9").await;
    for user in [80, 90] {
        sqlx::query("INSERT INTO plays (user_id, played_at, title, artist, album, source, source_id, artist_source_id, cover_url, duration_seconds, listened_seconds, origin) VALUES (?, ?, 'Chambre noire', 'Zecki', 'Disque', 'exclusive', ?, 'zecki', ?, 120, 120, 'sona')")
            .bind(user).bind(chrono::Utc::now().to_rfc3339()).bind(SECRET).bind(&cover).execute(&s.db).await.unwrap();
        for table in ["INSERT INTO history (user_id, source, source_id, title, subtitle, cover_url, viewed_at) VALUES (?, 'exclusive', ?, 'Chambre noire', 'Zecki • Disque', ?, '2026-01-01T00:00:00+00:00')",
                      "INSERT INTO library (user_id, kind, source, source_id, title, subtitle, cover_url, added_at) VALUES (?, 'track', 'exclusive', ?, 'Chambre noire', 'Zecki • Disque', ?, '2026-01-01T00:00:00+00:00')"] {
            sqlx::query(table).bind(user).bind(SECRET).bind(&cover).execute(&s.db).await.unwrap();
        }
    }
    sqlx::query("INSERT INTO library (user_id, kind, source, source_id, title, subtitle, cover_url, added_at) VALUES (80, 'artist', 'exclusive', 'zecki', 'Zecki', NULL, NULL, '2026-01-01T00:00:00+00:00')").execute(&s.db).await.unwrap();
    let boss = "tok-admin";
    assert!(call(&app, "POST", boss, "/plays/now", Some(&track)).await.0.is_success());
    let (code, raw) = call(&app, "POST", boss, "/me/playlists", Some(&format!(r#"{{"name":"Partagée","tracks":[{track},{{"source":"deezer","source_id":"1","title":"Grabba","artist":"Ziak"}}]}}"#))).await;
    assert!(code.is_success(), "{raw}");
    let playlist = json(&raw)["id"].as_i64().unwrap();
    sqlx::query("UPDATE playlists SET visibility='friends' WHERE id=?").bind(playlist).execute(&s.db).await.unwrap();
    let share = json(&call(&app, "POST", boss, "/me/shares", Some(&format!(r#"{{"kind":"playlist","id":"{playlist}"}}"#))).await.1)["token"].as_str().unwrap().to_owned();
    let link = json(&call(&app, "POST", boss, "/me/public-link", None).await.1)["token"].as_str().unwrap().to_owned();
    let code = json(&call(&app, "POST", boss, "/party", Some(r#"{"name":"Soirée"}"#)).await.1)["code"].as_str().unwrap().to_owned();
    let (st, raw) = call(&app, "POST", boss, &format!("/party/{code}/state"), Some(&format!(r#"{{"track":{track},"position":0,"paused":false,"queue":[{track}]}}"#))).await;
    assert!(st.is_success(), "{raw}");
    call(&app, "POST", "tok-ok", &format!("/party/{code}/join"), Some("{}")).await;

    let mut paths: Vec<String> = ["/exclusives", "/history", "/library/track", "/library/artist", "/library/album", "/plays/recent", "/stats", "/stats/live", "/stats/recap", "/stats/sonadump", "/map", "/home/mixes",
        "/smart", "/friends", "/friends/9", "/friends/9/blend", "/me/playlists", "/me/shares", "/party/active", "/party/invites", "/stations", "/stations/PNL", "/stations/PNL/catalog", "/soirees",
        "/connect/saved", "/tv", "/karaoke/queue", "/artists/deezer/42/exclusives?name=z%65cki", "/settings", "/prefs", "/auth/me"].map(String::from).into();
    paths.extend([format!("/me/playlists/{playlist}"), format!("/shares/{share}"), format!("/s/{share}"), format!("/p/{link}/now"), format!("/party/{code}")]);
    let mut answered = 0;
    for path in &paths {
        let (code, raw) = call(&app, "GET", "tok-ok", path, None).await;
        answered += usize::from(code == StatusCode::OK);
        assert!(clean(&raw), "{path} → {raw}");
        let resp = app.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
        assert!(clean(&String::from_utf8_lossy(&to_bytes(resp.into_body(), usize::MAX).await.unwrap())), "{path} sans compte");
    }
    assert!(answered > 20, "{answered}");
    let text = |p: String, t: &'static str| { let app = app.clone(); async move { call(&app, "GET", t, &p, None).await.1 } };
    let friends = json(&text("/friends".into(), "tok-ok").await);
    assert_eq!((friends.as_array().unwrap().len(), friends[0]["now_playing"].is_null()), (1, true), "l'ami reste, pas son titre");
    let entries = json(&text(format!("/me/playlists/{playlist}"), "tok-ok").await);
    assert_eq!((entries["entries"].as_array().unwrap().len(), entries["entries"][0]["track"]["title"].as_str()), (1, Some("Grabba")));
    assert!(text(format!("/party/{code}"), "tok-ok").await.contains("Titre privé"));
    // Le propriétaire et le compte autorisé, eux, voient tout.
    assert!(text(format!("/me/playlists/{playlist}"), "tok-admin").await.contains("Chambre noire"));
}
