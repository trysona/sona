//! Groupe lecture : « Mauvaise version ? », analyse AutoMix, santé et relais vers Python (sans réseau).
//! La parité réelle (YouTube, Deezer, yt-dlp) est décrite dans `docs/RUST_MIGRATION.md`.

use axum::http::StatusCode;

use crate::{
    app::{
        router,
        tests::{call, fake_python, json, state},
    },
    repo,
    repo::AnalysisRow,
};

#[tokio::test]
async fn mauvaise_version_analyse_sante() {
    let st = state(&fake_python().await).await;
    let dir = std::env::temp_dir().join(format!("sona-wv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.m4a");
    std::fs::write(&file, b"x").unwrap();
    repo::stream_cache_set(&st.db, "deezer", "5", "auto", "best", &file.to_string_lossy(), "audio/mp4").await.unwrap();
    repo::stream_source_set(&st.db, "deezer", "5", "VID123").await.unwrap();
    repo::analysis_set(&st.db, "deezer", "5", &AnalysisRow { loudness: -9.5, start: 0.1, mix_out: 190.0, end_time: 200.0, duration: 201.0 }).await.unwrap();
    let app = router(st.clone());

    // Analyse : lue en base (clé `end`, pas `end_time`) ; 404 tant que rien n'est calculé.
    let (s, raw) = call(&app, "GET", "secret", "/analysis/deezer/5", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(json(&raw), serde_json::json!({"loudness": -9.5, "start": 0.1, "mix_out": 190.0, "end": 200.0, "duration": 201.0}));
    let (s, raw) = call(&app, "GET", "secret", "/analysis/deezer/6", None).await;
    assert_eq!((s, json(&raw)["detail"].as_str().map(str::to_owned)), (StatusCode::NOT_FOUND, Some("Analyse pas encore prête.".into())));

    // Santé : sans jeton, `verified` seulement après un succès ; trois pannes de cookies = en panne.
    let (_, raw) = call(&app, "GET", "", "/health", None).await;
    assert_eq!((json(&raw)["streaming"].as_str(), json(&raw)["streaming_verified"].as_bool(), json(&raw)["version"].as_str()), (Some("ok"), Some(false), Some("test")));
    st.playback.health.record(true, None);
    assert_eq!(json(&call(&app, "GET", "", "/health", None).await.1)["streaming_verified"], true);
    for _ in 0..3 {
        st.playback.health.record(false, Some("cookies"));
    }
    let v = json(&call(&app, "GET", "", "/health", None).await.1);
    assert_eq!((v["streaming"].as_str(), v["streaming_cause"].as_str()), (Some("down"), Some("cookies")));

    // Paramètres invalides : 400 avant tout travail.
    assert_eq!(call(&app, "POST", "secret", "/stream/deezer/5/prepare?quality=hifi", None).await.0, StatusCode::BAD_REQUEST);

    // « Mauvaise version ? » : source écartée, fichier et analyse supprimés, ligne de cache oubliée.
    let (s, raw) = call(&app, "POST", "secret", "/stream/deezer/5/wrong-version", None).await;
    assert_eq!((s, json(&raw)["rejected"].as_str().map(str::to_owned)), (StatusCode::OK, Some("VID123".into())));
    assert!(!file.exists());
    assert!(repo::stream_cache_get(&st.db, "deezer", "5", "auto", "best").await.unwrap().is_none());
    assert!(repo::rejected_sources(&st.db, "deezer", "5").await.unwrap().contains("VID123"));
    assert_eq!(call(&app, "GET", "secret", "/analysis/deezer/5", None).await.0, StatusCode::NOT_FOUND);
    // Sans source mémorisée : `null`.
    assert_eq!(json(&call(&app, "POST", "secret", "/stream/deezer/6/wrong-version", None).await.1)["rejected"], serde_json::Value::Null);

    // Réautoriser (admin) : une source de moins écartée.
    let (s, raw) = call(&app, "POST", "secret", "/admin/diagnose/deezer/5/unreject", None).await;
    assert_eq!((s, json(&raw)["unrejected"].as_u64()), (StatusCode::OK, Some(1)));
    assert!(repo::rejected_sources(&st.db, "deezer", "5").await.unwrap().is_empty());
    assert_eq!(call(&app, "POST", "tok-ok", "/admin/diagnose/deezer/5/unreject", None).await.0, StatusCode::FORBIDDEN);

    // Exclusifs, musique locale, source inconnue : Python seul propriétaire (le faux Python n'a pas la route).
    for source in ["exclusive", "local", "inconnue"] {
        let (s, raw) = call(&app, "POST", "secret", &format!("/stream/{source}/x/wrong-version"), None).await;
        assert!(s != StatusCode::OK && !raw.contains("rejected"), "{source} : {s} {raw}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
