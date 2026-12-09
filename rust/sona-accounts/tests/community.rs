//! SonaBox et Sonavis sur un vrai Postgres : anonymat, droits, un avis par personne, modération.

mod common;
use common::{db_message, sqlstate, TestDb, Who};
use serde_json::{json, Value};
use uuid::Uuid;

fn u(id: Uuid) -> Who {
    Who::User(id)
}

async fn call(db: &TestDb, who: Uuid, expr: &str) -> Value {
    db.q(u(who), &format!("select {expr} as v")).await.unwrap_or_else(|e| panic!("{expr} : {e}"))[0]["v"].clone()
}

async fn refused(db: &TestDb, who: Uuid, sql: &str) -> String {
    let e = db.x(u(who), sql).await.expect_err(sql);
    db_message(&e)
}

#[tokio::test]
async fn anonymous_ideas_never_reveal_their_author() {
    let db = db_or_skip!();
    let author = db.named("camille").await;
    let other = db.named("dominique").await;
    let staff = db.named("equipe").await;
    db.make_role(staff, "moderator").await;

    let id = call(&db, author, "public.idea_save(null, '  Un  mode   sommeil ', 'Détail', 'playback', true)").await;
    let id = id.as_str().unwrap().to_string();
    call(&db, author, &format!("public.idea_comment('{id}', 'Je précise', true)")).await;
    call(&db, author, &format!("public.idea_comment('{id}', 'Commentaire signé', false)")).await;

    // Rien de ce que lit un autre compte ne contient l'identifiant ni le pseudo (hors le commentaire signé).
    let list = call(&db, other, "public.ideas_list()").await;
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["title"], "Un mode sommeil");
    assert!(list["items"][0]["author"].is_null() && list["items"][0]["mine"] == false);
    assert!(!list.to_string().contains(&author.to_string()) && !list.to_string().contains("camille"), "{list}");
    let seen = call(&db, other, &format!("public.idea_get('{id}')")).await;
    let thread = seen["thread"].as_array().unwrap();
    assert_eq!((thread[0]["author"].is_null(), thread[0]["op"].as_bool()), (true, Some(true)));
    // Commentaire signé sur sa propre idée anonyme : surtout pas marqué « auteur ».
    assert_eq!((thread[1]["author"]["username"].as_str(), thread[1]["op"].as_bool()), (Some("camille"), Some(false)));

    // Les tables sont fermées.
    for t in ["ideas", "idea_votes", "idea_comments", "track_reviews"] {
        assert_eq!(sqlstate(&db.q(u(other), &format!("select * from public.{t}")).await.unwrap_err()), "42501", "{t}");
    }

    // Signalement : pas de cible, le signalant ne peut pas remonter à l'auteur.
    db.x(u(other), &format!("select public.content_report('idea', '{id}', 'spam', null)")).await.unwrap();
    let mine = db.q(u(other), "select * from public.reports").await.unwrap();
    assert!(mine[0]["target_user_id"].is_null() && !mine.to_string().contains(&author.to_string()), "{mine}");
    let export = call(&db, other, "public.export_my_data()").await;
    assert!(!export.to_string().contains(&author.to_string()), "{export}");
    // L'équipe retrouve l'auteur pour agir, sans le pseudo.
    let content = call(&db, staff, &format!("public.staff_content('idea', '{id}')")).await;
    assert_eq!(content["author_id"], author.to_string());
    assert!(content["author"].is_null());
    assert!(refused(&db, other, &format!("select public.staff_content('idea', '{id}')")).await.contains("forbidden"));
    assert!(refused(&db, author, &format!("select public.content_report('idea', '{id}', 'spam', null)")).await.contains("cannot_report_self"));

    // L'auteur voit les siennes et les exporte.
    assert_eq!(call(&db, author, "public.ideas_list(p_mine => true)").await["total"], 1);
    assert_eq!(call(&db, author, "public.export_my_data()").await["ideas"][0]["title"], "Un mode sommeil");
}

#[tokio::test]
async fn ideas_votes_status_and_moderation() {
    let db = db_or_skip!();
    let a = db.named("autrice").await;
    let b = db.named("votant").await;
    let staff = db.named("modo").await;
    db.make_role(staff, "moderator").await;

    let id = call(&db, a, "public.idea_save(null, 'Paroles en direct', '', 'app', false)").await.as_str().unwrap().to_string();
    assert_eq!(call(&db, b, &format!("public.idea_vote('{id}', true)")).await, 1);
    assert_eq!(call(&db, b, &format!("public.idea_vote('{id}', true)")).await, 1, "un seul vote par personne");
    assert_eq!(call(&db, b, &format!("public.idea_vote('{id}', false)")).await, 0);

    // Modifier et supprimer : seulement la sienne ; statut : seulement l'équipe.
    assert!(refused(&db, b, &format!("select public.idea_save('{id}', 'Piratée', '', 'app', false)")).await.contains("forbidden"));
    assert!(refused(&db, b, &format!("select public.idea_delete('{id}')")).await.contains("forbidden"));
    assert!(refused(&db, a, &format!("select public.staff_idea_status('{id}', 'done', null)")).await.contains("forbidden"));
    db.x(u(staff), &format!("select public.staff_idea_status('{id}', 'planned', 'Pour bientôt')")).await.unwrap();
    db.x(u(staff), &format!("select public.staff_idea_status('{id}', 'planned', 'Pour bientôt')")).await.unwrap();
    let notes = db.q(u(a), "select kind, payload from public.notifications").await.unwrap();
    assert_eq!(notes.as_array().unwrap().len(), 1, "prévenu une fois : {notes}");
    assert_eq!((notes[0]["kind"].as_str(), notes[0]["payload"]["status"].as_str()), (Some("idea_status"), Some("planned")));
    let planned = call(&db, b, "public.ideas_list(p_status => 'planned', p_search => 'PAROLES', p_category => 'app')").await;
    assert_eq!((planned["total"].as_i64(), planned["items"][0]["official"].as_str()), (Some(1), Some("Pour bientôt")));

    // Masquer : disparaît pour les autres, reste visible de son auteur ; rétablir ; supprimer.
    db.x(u(staff), &format!("select public.staff_content_action('idea', '{id}', 'hide', 'hors sujet')")).await.unwrap();
    assert_eq!(call(&db, b, "public.ideas_list()").await["total"], 0);
    assert!(call(&db, b, &format!("public.idea_get('{id}')")).await.is_null());
    assert_eq!(call(&db, a, "public.ideas_list()").await["items"][0]["hidden"], true);
    assert_eq!(call(&db, staff, "public.staff_community('hidden')").await.as_array().unwrap().len(), 1);
    db.x(u(staff), &format!("select public.staff_content_action('idea', '{id}', 'restore', 'erreur')")).await.unwrap();
    assert_eq!(call(&db, b, "public.ideas_list()").await["total"], 1);
    db.x(u(staff), &format!("select public.staff_content_action('idea', '{id}', 'delete', 'doublon')")).await.unwrap();
    assert_eq!(call(&db, a, "public.ideas_list()").await["total"], 0);

    // Validation et fréquence : 3 idées par heure (une a déjà été créée plus haut).
    assert!(refused(&db, a, "select public.idea_save(null, 'abc', '', 'app', false)").await.contains("bad_title"));
    assert!(refused(&db, a, &format!("select public.idea_save(null, 'Titre correct', '{}', 'app', false)", "x".repeat(2001))).await.contains("too_long"));
    call(&db, a, "public.idea_save(null, 'Deuxième idée', '', 'app', false)").await;
    call(&db, a, "public.idea_save(null, 'Troisième idée', '', 'app', false)").await;
    assert!(refused(&db, a, "select public.idea_save(null, 'Quatrième idée', '', 'app', false)").await.contains("rate_limited"));
}

#[tokio::test]
async fn one_review_per_person_and_no_text_without_stars() {
    let db = db_or_skip!();
    let a = db.named("ana").await;
    let b = db.named("ben").await;
    let c = db.named("chloe").await;
    let save = |rating: &str, body: &str| format!("select public.review_save('deezer:42', 'Titre', 'Artiste', 'https://x/c.jpg', {rating}, '{body}')");

    assert!(refused(&db, a, &save("null", "sans note")).await.contains("rating_required"));
    for bad in ["5.5", "-0.5", "3.2"] {
        assert!(refused(&db, a, &save(bad, "")).await.contains("bad_rating"), "{bad}");
    }
    assert!(refused(&db, a, "select public.review_save('upload:1', 'T', 'A', null, 4, null)").await.contains("bad_track"));
    db.x(u(a), &save("0", "")).await.unwrap();
    db.x(u(a), &save("4.5", "Superbe")).await.unwrap(); // remplace, ne s'ajoute pas
    db.x(u(b), &save("2", "")).await.unwrap();

    let seen = call(&db, c, "public.reviews_for('deezer:42')").await;
    assert_eq!((seen["count"].as_i64(), seen["average"].as_f64()), (Some(2), Some(3.3)));
    assert_eq!(seen["histogram"], json!({"1": 0, "2": 1, "3": 0, "4": 0, "5": 1}));
    assert!(seen["mine"].is_null());
    assert_eq!(seen["items"][0]["body"], "Superbe", "les avis écrits d'abord");
    assert_eq!(call(&db, c, "public.reviews_for('deezer:42', 'worst')").await["items"][0]["rating"].as_f64(), Some(2.0));
    let mine = call(&db, a, "public.reviews_for('deezer:42')").await;
    assert_eq!((mine["mine"]["rating"].as_f64(), mine["items"].as_array().unwrap().len()), (Some(4.5), 1));

    db.x(u(a), "select public.review_delete('deezer:42')").await.unwrap();
    assert_eq!(call(&db, c, "public.reviews_for('deezer:42')").await["count"], 1);
}

#[tokio::test]
async fn guests_and_quarantined_accounts_only_read() {
    let db = db_or_skip!();
    let a = db.named("hote").await;
    let guest = db.user("invite@example.test").await;
    db.su(&format!("update auth.users set is_anonymous = true where id = '{guest}'")).await;
    let id = call(&db, a, "public.idea_save(null, 'Idée visible', '', 'other', false)").await.as_str().unwrap().to_string();

    assert_eq!(call(&db, guest, "public.ideas_list()").await["total"], 1);
    for sql in [
        "select public.idea_save(null, 'Titre assez long', '', 'app', true)".to_string(),
        format!("select public.idea_vote('{id}', true)"),
        format!("select public.idea_comment('{id}', 'salut', true)"),
        "select public.review_save('deezer:1', 'T', 'A', null, 5, null)".to_string(),
        format!("select public.content_report('idea', '{id}', 'spam', null)"),
    ] {
        assert!(refused(&db, guest, &sql).await.contains("guest"), "{sql}");
    }

    db.su(&format!("update public.profiles set status = 'quarantined' where id = '{a}'")).await;
    assert!(refused(&db, a, "select public.idea_save(null, 'Encore une idée', '', 'app', false)").await.contains("forbidden"));
    assert_eq!(call(&db, guest, "public.ideas_list()").await["total"], 0, "invisible des autres");
    db.x(u(a), &format!("select public.idea_delete('{id}')")).await.unwrap();
}
