//! Les statistiques de saison, sur la vraie base (carte 474).
//!
//! Les comptes rendus et leurs actions sont posés directement dans les tables :
//! ce qu'on éprouve ici est la requête, pas le chemin d'écriture.

use super::match_report_repository::MatchReportRepository;
use crate::app::match_report::domain::season_stats_repository_port::{
    ISeasonStatsRepository, TeamSeasonStatsDto,
};
use sqlx::PgPool;

const SEASON: &str = "season-474";

/// Un compte rendu de `home` contre `away`, dans `season`, à la phase donnée.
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

/// Une action du camp `side` (`home` / `away`), `action_json` tel qu'écrit.
async fn action(pool: &PgPool, report_id: &str, side: &str, json: &str, deleted: bool) {
    sqlx::query(
        "INSERT INTO match_report_actions
            (action_id, match_report_id, team_side, turn_number, player_id,
             player_type, action_json, player_display_name, is_deleted)
         VALUES (md5(random()::text || clock_timestamp()::text), $1, $2, 1, 'player', 'regular', $3::jsonb, 'Joueur', $4)",
    )
    .bind(report_id)
    .bind(side)
    .bind(json)
    .bind(deleted)
    .execute(pool)
    .await
    .unwrap();
}

async fn stats_of(pool: PgPool) -> Vec<TeamSeasonStatsDto> {
    let mut rows = MatchReportRepository::new(pool)
        .find_season_team_stats(SEASON)
        .await
        .unwrap();
    rows.sort_by(|a, b| a.team_id.cmp(&b.team_id));
    rows
}

fn team<'a>(rows: &'a [TeamSeasonStatsDto], id: &str) -> &'a TeamSeasonStatsDto {
    rows.iter()
        .find(|r| r.team_id == id)
        .expect("équipe présente")
}

const TD: &str = r#""Touchdown""#;
const CAS: &str = r#""Sortie""#;

#[sqlx::test]
async fn a_report_that_is_not_published_does_not_count(pool: PgPool) {
    for (id, phase) in [("d", "Draft"), ("r", "ReadyToPublish"), ("c", "Cancelled")] {
        report(&pool, id, SEASON, ("a", "b"), phase).await;
        action(&pool, id, "home", TD, false).await;
    }

    assert!(stats_of(pool).await.is_empty());
}

#[sqlx::test]
async fn a_report_from_another_season_does_not_count(pool: PgPool) {
    report(&pool, "other", "season-other", ("a", "b"), "Published").await;
    action(&pool, "other", "home", TD, false).await;

    assert!(stats_of(pool).await.is_empty());
}

#[sqlx::test]
async fn a_deleted_action_does_not_count(pool: PgPool) {
    report(&pool, "m", SEASON, ("a", "b"), "Published").await;
    action(&pool, "m", "home", TD, true).await;
    action(&pool, "m", "home", TD, false).await;

    assert_eq!(team(&stats_of(pool).await, "a").td_for, 1);
}

/// Sans le `UNION ALL`, une équipe ne compterait que l'un de ses deux rôles :
/// des totaux exactement divisés par deux, donc plausibles.
#[sqlx::test]
async fn a_team_counts_its_home_and_away_matches(pool: PgPool) {
    report(&pool, "m1", SEASON, ("a", "b"), "Published").await;
    report(&pool, "m2", SEASON, ("b", "a"), "Published").await;
    action(&pool, "m1", "home", TD, false).await;
    action(&pool, "m2", "away", TD, false).await;

    let rows = stats_of(pool).await;
    assert_eq!(team(&rows, "a").td_for, 2);
    assert_eq!(team(&rows, "b").td_against, 2);
}

#[sqlx::test]
async fn a_team_without_any_action_still_appears(pool: PgPool) {
    report(&pool, "m", SEASON, ("a", "b"), "Published").await;
    action(&pool, "m", "home", TD, false).await;

    let rows = stats_of(pool).await;
    let b = team(&rows, "b");
    assert_eq!((b.td_for, b.cas_for, b.fouls, b.passes), (0, 0, 0, 0));
    assert_eq!(b.td_against, 1);
}

/// Ce qu'une équipe inflige est ce que **son** camp a fait ; ce qu'elle
/// encaisse, ce que le camp adverse a fait.
#[sqlx::test]
async fn casualties_for_are_the_teams_and_against_are_the_opponents(pool: PgPool) {
    report(&pool, "m", SEASON, ("a", "b"), "Published").await;
    for _ in 0..3 {
        action(&pool, "m", "home", CAS, false).await;
    }
    action(&pool, "m", "away", CAS, false).await;

    let rows = stats_of(pool).await;
    assert_eq!(
        (team(&rows, "a").cas_for, team(&rows, "a").cas_against),
        (3, 1)
    );
    assert_eq!(
        (team(&rows, "b").cas_for, team(&rows, "b").cas_against),
        (1, 3)
    );
}

#[sqlx::test]
async fn blesse_and_lancer_are_not_counted(pool: PgPool) {
    report(&pool, "m", SEASON, ("a", "b"), "Published").await;
    action(
        &pool,
        "m",
        "home",
        r#"{"Blesse": {"injury": "Commotion"}}"#,
        false,
    )
    .await;
    action(&pool, "m", "home", r#""Lancer""#, false).await;
    action(&pool, "m", "home", r#""Passe""#, false).await;
    action(&pool, "m", "home", r#""Agression""#, false).await;

    let a = team(&stats_of(pool).await, "a").clone();
    assert_eq!((a.cas_for, a.passes, a.fouls), (0, 1, 1));
}
