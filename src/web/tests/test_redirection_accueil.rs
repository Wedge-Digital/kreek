//! La racine et le formulaire de connexion aiguillent selon la session.
//!
//! `/` renvoyait toujours vers `/auth` puis `/auth/login`, et le formulaire
//! s'affichait même à un coach connecté : taper l'adresse du site le ramenait
//! à l'écran de connexion au lieu de son espace.

use axum::http::StatusCode;

use crate::app::auth::routes::path as auth_path;
use crate::web::routes::path::APP_LAYOUT;
use crate::web::test_harness::Harnais;

const COACH: &str = "DevCoach";

async fn connecte(pool: sqlx::PgPool) -> Harnais {
    crate::cli::seed_e2e::execute(&pool)
        .await
        .expect("seed e2e");
    Harnais::connecte_en_tant_que(pool, COACH).await
}

/// Le même navigateur, avec un cookie qui ne retrouve aucune session.
async fn anonyme(pool: sqlx::PgPool) -> Harnais {
    connecte(pool).await.with_session_cookie("inconnu")
}

fn est_accueil_espace(location: Option<&str>) -> bool {
    location.is_some_and(|l| l.starts_with("/app/") && l.ends_with("/home"))
}

#[sqlx::test]
async fn la_racine_mene_un_coach_connecte_a_son_espace(pool: sqlx::PgPool) {
    let reponse = connecte(pool).await.get("/").await;
    assert_eq!(reponse.statut, StatusCode::SEE_OTHER);
    assert!(
        est_accueil_espace(reponse.entete("location")),
        "location : {:?}",
        reponse.entete("location")
    );
}

#[sqlx::test]
async fn la_racine_mene_un_anonyme_a_la_connexion(pool: sqlx::PgPool) {
    let reponse = anonyme(pool).await.get("/").await;
    assert_eq!(reponse.statut, StatusCode::SEE_OTHER);
    assert_eq!(reponse.entete("location"), Some(auth_path::LOGIN));
}

#[sqlx::test]
async fn le_formulaire_renvoie_un_coach_connecte_vers_l_accueil(pool: sqlx::PgPool) {
    let reponse = connecte(pool).await.get(auth_path::LOGIN).await;
    assert_eq!(reponse.statut, StatusCode::SEE_OTHER);
    assert_eq!(reponse.entete("location"), Some(APP_LAYOUT));
}

#[sqlx::test]
async fn le_formulaire_htmx_redirige_par_hx_redirect(pool: sqlx::PgPool) {
    let reponse = connecte(pool)
        .await
        .get_avec(auth_path::LOGIN, &[("hx-request", "true")])
        .await;
    assert_eq!(reponse.statut, StatusCode::OK);
    assert_eq!(reponse.entete("hx-redirect"), Some(APP_LAYOUT));
}

#[sqlx::test]
async fn le_formulaire_s_affiche_a_un_anonyme(pool: sqlx::PgPool) {
    let reponse = anonyme(pool).await.get(auth_path::LOGIN).await;
    assert_eq!(reponse.statut, StatusCode::OK);
    assert!(reponse.entete("location").is_none());
}
