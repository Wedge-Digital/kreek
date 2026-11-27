//! La page « Moi » (carte 681), par le vrai routeur : elle s'ouvre sur un
//! espace du coach, et se ferme sur un espace dont il n'est pas membre.

use crate::web::routes::Routes;
use crate::web::test_harness::Harnais;
use axum::http::StatusCode;

async fn espace_de_devcoach(pool: &sqlx::PgPool) -> String {
    crate::cli::seed_e2e::execute(pool).await.expect("seed e2e");
    sqlx::query_scalar::<_, String>(
        "SELECT m.space_id FROM spaces__user_space m
         JOIN auth__users u ON u.id = m.coach_id
         WHERE u.coach_name = 'DevCoach'
         LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("un espace E2E dont DevCoach est membre")
}

#[sqlx::test]
async fn la_page_moi_montre_le_coach_dans_son_espace(pool: sqlx::PgPool) {
    let space_id = espace_de_devcoach(&pool).await;
    let app = Harnais::connecte_en_tant_que(pool, "DevCoach").await;

    let page = app.get(&Routes.me(&space_id)).await;

    assert_eq!(page.statut, StatusCode::OK, "{}", page.corps);
    assert!(page.corps.contains(">DevCoach<"), "{}", page.corps);
    assert!(page.corps.contains("Se déconnecter"));
}

#[sqlx::test]
async fn la_page_moi_d_un_espace_etranger_est_un_404(pool: sqlx::PgPool) {
    crate::cli::seed_e2e::execute(&pool)
        .await
        .expect("seed e2e");
    let app = Harnais::connecte_en_tant_que(pool, "DevCoach").await;

    let page = app.get(&Routes.me("01HZY00000000000000000000Z")).await;

    assert_eq!(page.statut, StatusCode::NOT_FOUND);
}
