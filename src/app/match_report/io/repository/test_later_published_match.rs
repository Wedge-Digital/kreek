//! Le garde-fou « un match plus récent est publié », sur la vraie base.
//!
//! Les rapports et leurs publications sont posés directement dans les tables :
//! ce qu'on éprouve ici est la requête, pas le chemin d'écriture.

use super::match_report_repository::MatchReportRepository;
use crate::app::match_report::domain::match_report_repository_port::IMatchReportRepository;
use sqlx::PgPool;

const SEASON: &str = "season-later";
const TEAM: &str = "cranes";

/// Un rapport de `home` contre `away`, dans `season`, à la phase donnée.
async fn report(pool: &PgPool, id: &str, season: &str, teams: (&str, &str), phase: &str) {
    sqlx::query(
        "INSERT INTO match_report_proj
            (match_report_id, space_id, competition_id, season_id, round_id,
             home_team_id, away_team_id, created_by, origin, phase, version)
         VALUES ($1, 'space', 'competition', $2, 'round', $3, $4, 'coach', 'Manual', $5, 1)",
    )
    .bind(id)
    .bind(season)
    .bind(teams.0)
    .bind(teams.1)
    .bind(phase)
    .execute(pool)
    .await
    .unwrap();
}

/// Un événement du journal du rapport, daté de `minutes` après une origine
/// commune : l'ordre des publications est ce que la requête compare.
async fn event(pool: &PgPool, id: &str, event_type: &str, version: i64, minutes: i32) {
    sqlx::query(
        "INSERT INTO match_report_event_store
            (match_report_id, event_type, payload, version, occurred_at)
         VALUES ($1, $2, '{}'::jsonb, $3,
                 timestamptz '2026-11-15 12:00:00+00' + make_interval(mins => $4))",
    )
    .bind(id)
    .bind(event_type)
    .bind(version)
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

async fn published(pool: &PgPool, id: &str, teams: (&str, &str), minutes: i32) {
    report(pool, id, SEASON, teams, "Published").await;
    event(pool, id, "MatchReportPublished", 1, minutes).await;
}

async fn later_match(pool: PgPool, match_report_id: &str) -> bool {
    MatchReportRepository::new(pool)
        .has_later_published_match(TEAM, match_report_id)
        .await
        .unwrap()
}

#[sqlx::test]
async fn the_latest_match_of_the_team_has_nothing_after_it(pool: PgPool) {
    published(&pool, "louxor", ("louxor", TEAM), 0).await;
    published(&pool, "renoir", (TEAM, "renoir"), 60).await;

    assert!(!later_match(pool, "renoir").await);
}

#[sqlx::test]
async fn a_match_published_since_blocks_an_earlier_one(pool: PgPool) {
    published(&pool, "louxor", ("louxor", TEAM), 0).await;
    published(&pool, "renoir", (TEAM, "renoir"), 60).await;

    assert!(later_match(pool, "louxor").await);
}

/// Un rapport corrigé puis republié prend la place de son **dernier** envoi :
/// Louxor, republié après Renoir, redevient le dernier match de l'équipe.
#[sqlx::test]
async fn the_last_publication_of_a_report_is_the_one_that_counts(pool: PgPool) {
    report(&pool, "louxor", SEASON, ("louxor", TEAM), "Published").await;
    event(&pool, "louxor", "MatchReportPublished", 1, 0).await;
    published(&pool, "renoir", (TEAM, "renoir"), 60).await;
    event(&pool, "louxor", "MatchReportUnpublished", 2, 90).await;
    event(&pool, "louxor", "MatchReportPublished", 3, 120).await;

    assert!(!later_match(pool.clone(), "louxor").await);
    assert!(later_match(pool, "renoir").await);
}

/// Un rapport en cours de correction n'a plus de ligne au classement : il ne
/// bloque pas la correction d'un match plus ancien.
#[sqlx::test]
async fn a_report_being_corrected_does_not_block(pool: PgPool) {
    published(&pool, "louxor", ("louxor", TEAM), 0).await;
    report(&pool, "renoir", SEASON, (TEAM, "renoir"), "ReadyToPublish").await;
    event(&pool, "renoir", "MatchReportPublished", 1, 60).await;
    event(&pool, "renoir", "MatchReportUnpublished", 2, 90).await;

    assert!(!later_match(pool, "louxor").await);
}

#[sqlx::test]
async fn a_match_of_another_season_does_not_block(pool: PgPool) {
    published(&pool, "louxor", ("louxor", TEAM), 0).await;
    report(&pool, "ailleurs", "season-other", (TEAM, "x"), "Published").await;
    event(&pool, "ailleurs", "MatchReportPublished", 1, 60).await;

    assert!(!later_match(pool, "louxor").await);
}

#[sqlx::test]
async fn a_later_match_between_two_other_teams_does_not_block(pool: PgPool) {
    published(&pool, "louxor", ("louxor", TEAM), 0).await;
    published(&pool, "autre", ("louxor", "renoir"), 60).await;

    assert!(!later_match(pool, "louxor").await);
}
