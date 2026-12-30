//! Carte 690 — reconstruire les classements dont les cumuls ont été cassés.
//!
//! # Ce qu'elle répare
//!
//! Une ligne de classement est **cumulative** : elle porte les totaux de
//! l'équipe après le match. Dépublier un rapport efface ses lignes en
//! supposant qu'elles sont les dernières de chaque équipe. Jusqu'à la carte
//! 690, rien ne le garantissait : un match publié depuis gardait dans ses
//! totaux le match retiré, et la republication le comptait une seconde fois.
//!
//! Vécu à Libourne, saison 6 : Les Crânes Sanglants affichaient 8 matchs pour
//! 6 joués — Louxor compté deux fois, et la première version du match contre
//! les Elfes de Renoir (un 0-0, corrigé en 1-0) restée dans les totaux.
//!
//! # Comment elle reconnaît une équipe touchée
//!
//! Par la chaîne elle-même : chaque ligne compte **un** match de plus que la
//! précédente de la même équipe. La première ligne qui saute — ou qui recule —
//! marque la casse. Aucun identifiant n'est écrit ici : la production peut
//! porter des cas que la copie locale ne montrait pas.
//!
//! # Ce qu'elle reconstruit, et ce qu'elle garde
//!
//! Les lignes **avant** la casse sont justes : elles restent telles quelles.
//! Les rejouer avec le barème d'aujourd'hui pourrait changer des points que
//! personne ne conteste, si le barème a bougé depuis.
//!
//! À partir de la casse, chaque ligne est refaite depuis le **rapport publié**
//! qu'elle désigne, relu dans l'event store, dans l'ordre des lignes : même
//! payload que celui qu'a reçu le listener, même comptage, même
//! `RankingLine::record_match`. Les lignes des adversaires ne sont pas
//! touchées : elles n'ont jamais compté le match fantôme.
//!
//! # Elle échoue plutôt que de deviner
//!
//! Une ligne qui désigne un rapport non publié, ou une saison sans barème,
//! arrête la migration — donc le démarrage — sans rien écrire. Un classement
//! faux remplacé par un autre classement faux ne répare rien.

use crate::app::match_report::domain::match_report_state::MatchReportState;
use crate::app::match_report::io::app_events::app_event_publisher::build_published_payload;
use crate::app::ranking::domain::ranking_line::{CumulativeTotals, RankingLine, RankingRules};
use crate::app::ranking::io::app_events::match_report_published_listener::command_from_payload;
use crate::app::ranking::io::repository::ranking_repository::insert_line_in_tx;
use crate::app::ranking::ports::RankingLineRow;
use crate::app::ranking::use_cases::recompute_season_ranking_use_case::totaux;
use crate::app::ranking::use_cases::record_match_ranking_use_case::{
    record_away, record_home, to_domain_rules, RecordMatchRankingCommand,
};
use crate::app::ranking::use_cases::standings_service::to_totals;
use crate::app::shared_kernel::bloodbowl::team::TeamId;
use crate::infrastructure::data_migrations::DataMigration;
use crate::state::AppState;
use async_trait::async_trait;
use sqlx::{Postgres, Row, Transaction};

pub struct RebuildBrokenRankingChains;

/// Une équipe dont la chaîne casse, et où.
#[derive(Debug, PartialEq, Eq)]
struct BrokenChain {
    season_id: String,
    team_id: String,
    /// La première ligne fausse : elle et les suivantes sont refaites.
    from_sequence: i64,
}

#[async_trait]
impl DataMigration for RebuildBrokenRankingChains {
    fn nom(&self) -> &'static str {
        "690-classement-cumuls-casses"
    }

    async fn executer(
        &self,
        state: &AppState,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<usize, String> {
        let chains = find_broken_chains(tx).await?;
        for chain in &chains {
            rebuild(state, tx, chain).await?;
            tracing::info!(
                season_id = chain.season_id,
                team_id = chain.team_id,
                "classement reconstruit à partir de la première ligne cassée"
            );
        }
        Ok(chains.len())
    }
}

/// Les équipes dont une ligne ne compte pas exactement un match de plus que la
/// précédente, avec la première ligne fautive.
async fn find_broken_chains(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Vec<BrokenChain>, String> {
    let rows = sqlx::query(
        "WITH chain AS (
             SELECT season_id, team_id, sequence, matches_played,
                    lag(matches_played) OVER (
                        PARTITION BY season_id, team_id ORDER BY sequence
                    ) AS previous
             FROM ranking_lines
         )
         SELECT season_id, team_id, min(sequence) AS from_sequence
         FROM chain
         WHERE matches_played <> coalesce(previous, 0) + 1
         GROUP BY season_id, team_id
         ORDER BY season_id, team_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;

    Ok(rows
        .iter()
        .map(|r| BrokenChain {
            season_id: r.get("season_id"),
            team_id: r.get("team_id"),
            from_sequence: r.get("from_sequence"),
        })
        .collect())
}

async fn rebuild(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    chain: &BrokenChain,
) -> Result<(), String> {
    let rules = ranking_rules(state, &chain.season_id).await?;
    let previous = last_sound_totals(tx, chain).await?;

    let mut commands = Vec::new();
    for match_report_id in reports_to_replay(tx, chain).await? {
        commands.push(published_command(state, &match_report_id).await?);
    }
    let lines = chain_lines(&chain.team_id, previous, &commands, &rules)?;

    sqlx::query(
        "DELETE FROM ranking_lines WHERE season_id = $1 AND team_id = $2 AND sequence >= $3",
    )
    .bind(&chain.season_id)
    .bind(&chain.team_id)
    .bind(chain.from_sequence)
    .execute(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;

    for line in &lines {
        insert_line_in_tx(tx, line)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Enchaîne les lignes de `team_id` sur ces matchs, dans l'ordre donné, en
/// partant de `previous`. Le cœur de la migration, sans base : c'est ce que
/// les tests éprouvent.
fn chain_lines(
    team_id: &str,
    mut previous: Option<CumulativeTotals>,
    commands: &[RecordMatchRankingCommand],
    rules: &RankingRules,
) -> Result<Vec<RankingLine>, String> {
    let mut lines = Vec::with_capacity(commands.len());
    for cmd in commands {
        let line = if cmd.home_team_id.to_string() == team_id {
            record_home(cmd, previous, rules)
        } else if cmd.away_team_id.to_string() == team_id {
            record_away(cmd, previous, rules)
        } else {
            return Err(format!(
                "le rapport {} n'oppose pas l'équipe {team_id}",
                cmd.match_report_id
            ));
        };
        previous = Some(totaux(&line));
        lines.push(line);
    }
    Ok(lines)
}

async fn ranking_rules(state: &AppState, season_id: &str) -> Result<RankingRules, String> {
    state
        .ranking
        .competition_port
        .find_ranking_rules(season_id)
        .await
        .map(to_domain_rules)
        .ok_or_else(|| format!("saison {season_id} sans barème : rien avec quoi rejouer"))
}

/// Les totaux de la dernière ligne avant la casse, `None` si la casse est dès
/// la première ligne.
async fn last_sound_totals(
    tx: &mut Transaction<'_, Postgres>,
    chain: &BrokenChain,
) -> Result<Option<CumulativeTotals>, String> {
    let row = sqlx::query(
        "SELECT team_id, matches_played, wins, draws, losses, ranking_points, bonus_points,
                td_for, td_against, casualties, fouls, completions
         FROM ranking_lines
         WHERE season_id = $1 AND team_id = $2 AND sequence < $3
         ORDER BY sequence DESC
         LIMIT 1",
    )
    .bind(&chain.season_id)
    .bind(&chain.team_id)
    .bind(chain.from_sequence)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;

    row.map(|r| line_row(&r).map(to_totals)).transpose()
}

fn line_row(r: &sqlx::postgres::PgRow) -> Result<RankingLineRow, String> {
    let team_id: String = r.get("team_id");
    let count = |column: &str| r.get::<i32, _>(column) as u32;
    Ok(RankingLineRow {
        team_id: TeamId::try_new(&team_id).map_err(|e| format!("team_id « {team_id} » : {e}"))?,
        matches_played: count("matches_played"),
        wins: count("wins"),
        draws: count("draws"),
        losses: count("losses"),
        ranking_points: count("ranking_points"),
        bonus_points: count("bonus_points"),
        td_for: count("td_for"),
        td_against: count("td_against"),
        casualties: count("casualties"),
        fouls: count("fouls"),
        completions: count("completions"),
    })
}

/// Les rapports des lignes à refaire, dans l'ordre des lignes — celui où le
/// listener les a enregistrés. Un rapport republié n'a qu'une ligne par
/// équipe : la contrainte `(match_report_id, team_id)` l'impose.
async fn reports_to_replay(
    tx: &mut Transaction<'_, Postgres>,
    chain: &BrokenChain,
) -> Result<Vec<String>, String> {
    let rows = sqlx::query(
        "SELECT match_report_id
         FROM ranking_lines
         WHERE season_id = $1 AND team_id = $2 AND sequence >= $3
         ORDER BY sequence",
    )
    .bind(&chain.season_id)
    .bind(&chain.team_id)
    .bind(chain.from_sequence)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;

    Ok(rows.iter().map(|r| r.get("match_report_id")).collect())
}

/// La commande que le listener a reçue pour ce rapport, rebâtie depuis le
/// rapport publié tel que l'event store le rejoue.
async fn published_command(
    state: &AppState,
    match_report_id: &str,
) -> Result<RecordMatchRankingCommand, String> {
    let report = state
        .match_report
        .match_report_repo
        .find_by_id(match_report_id)
        .await
        .map_err(|e| format!("rapport {match_report_id} illisible : {e}"))?;
    let Some(MatchReportState::Published(published)) = report else {
        return Err(format!(
            "la ligne du rapport {match_report_id} désigne un rapport qui n'est pas publié"
        ));
    };
    command_from_payload(build_published_payload(&published))
        .ok_or_else(|| format!("rapport {match_report_id} : identifiant illisible"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ranking::domain::ranking_line::{
        CasualtiesInflicted, CasualtiesTotal, CompletionsMade, DrawCount, FoulsCommitted,
        LossCount, MatchScore, MatchesPlayed, RankingPoints, TdAgainst, TdFor, WinCount,
    };
    use crate::app::ranking::ports::{BonusRuleInfo, RankingRulesInfo};
    use crate::app::ranking::use_cases::record_match_ranking_use_case::TeamMatchStats;
    use crate::app::shared_kernel::bloodbowl::ids::{
        CompetitionId, MatchReportId, RoundId, SeasonId,
    };
    use crate::infrastructure::data_migrations::appliquer;

    /// Le barème de Libourne, saison 6 : 3 / 1 / 0, bonus offensif à 3 TD,
    /// défensif à 0 TD encaissé, agressif au-delà de 2 sorties.
    fn libourne_rules() -> RankingRules {
        let bonus = |threshold| BonusRuleInfo {
            activated: true,
            threshold,
            points: 1,
        };
        to_domain_rules(RankingRulesInfo {
            win_points: 3,
            draw_points: 1,
            lose_points: 0,
            offensive: bonus(3),
            defensive: bonus(0),
            aggressive: bonus(2),
            tiebreakers: vec![],
        })
    }

    fn side(score: u8, casualties: u32) -> TeamMatchStats {
        TeamMatchStats {
            score: MatchScore(score),
            casualties: CasualtiesInflicted(casualties),
            fouls: FoulsCommitted(0),
            completions: CompletionsMade(0),
        }
    }

    fn command(
        home: &TeamId,
        away: &TeamId,
        home_side: TeamMatchStats,
        away_side: TeamMatchStats,
    ) -> RecordMatchRankingCommand {
        RecordMatchRankingCommand {
            competition_id: CompetitionId::new(),
            season_id: SeasonId::new(),
            round_id: RoundId::new(),
            match_report_id: MatchReportId::new(),
            home_team_id: home.clone(),
            away_team_id: away.clone(),
            home: home_side,
            away: away_side,
            published_at: chrono::Utc::now(),
        }
    }

    /// Les totaux de la dernière ligne juste des Crânes : trois défaites,
    /// 0 TD marqué, 8 encaissés, 2 sorties, 0 point.
    fn after_three_losses() -> CumulativeTotals {
        CumulativeTotals {
            matches_played: MatchesPlayed(3),
            wins: WinCount(0),
            draws: DrawCount(0),
            losses: LossCount(3),
            ranking_points: RankingPoints(0),
            bonus_points: RankingPoints(0),
            td_for: TdFor(0),
            td_against: TdAgainst(8),
            casualties: CasualtiesTotal(2),
            fouls: FoulsCommitted(0),
            completions: CompletionsMade(0),
        }
    }

    /// Le cas qui a ouvert la carte : Louxor, Renoir puis les Shinnies,
    /// rejoués sur les trois premières lignes. Le décompte attendu est celui
    /// fait à la main par l'admin de la ligue.
    #[test]
    fn replaying_the_cranes_gives_the_hand_counted_record() {
        let cranes = TeamId::new();
        let commands = [
            command(&TeamId::new(), &cranes, side(1, 2), side(0, 5)),
            command(&cranes, &TeamId::new(), side(1, 3), side(0, 0)),
            command(&TeamId::new(), &cranes, side(2, 1), side(2, 1)),
        ];

        let lines = chain_lines(
            &cranes.to_string(),
            Some(after_three_losses()),
            &commands,
            &libourne_rules(),
        )
        .unwrap();

        let last = lines.last().unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(last.matches_played, MatchesPlayed(6));
        assert_eq!(
            (last.wins, last.draws, last.losses),
            (WinCount(1), DrawCount(1), LossCount(4))
        );
        assert_eq!((last.td_for, last.td_against), (TdFor(3), TdAgainst(11)));
        assert_eq!(last.casualties, CasualtiesTotal(11));
        assert_eq!(last.ranking_points, RankingPoints(7));
    }

    /// Chaque ligne compte un match de plus que la précédente : c'est le
    /// critère même qui a détecté la casse.
    #[test]
    fn rebuilt_lines_count_one_match_each() {
        let team = TeamId::new();
        let commands = [
            command(&team, &TeamId::new(), side(1, 0), side(0, 0)),
            command(&TeamId::new(), &team, side(0, 0), side(0, 0)),
        ];

        let lines = chain_lines(&team.to_string(), None, &commands, &libourne_rules()).unwrap();

        let played: Vec<u32> = lines.iter().map(|l| l.matches_played.0).collect();
        assert_eq!(played, vec![1, 2]);
    }

    #[test]
    fn a_report_without_the_team_is_refused() {
        let commands = [command(
            &TeamId::new(),
            &TeamId::new(),
            side(1, 0),
            side(0, 0),
        )];

        let result = chain_lines(
            &TeamId::new().to_string(),
            None,
            &commands,
            &libourne_rules(),
        );

        assert!(result.is_err());
    }

    async fn line(pool: &sqlx::PgPool, team_id: &str, match_report_id: &str, played: i32) {
        sqlx::query(
            "INSERT INTO ranking_lines
                (id, competition_id, season_id, round_id, match_report_id, team_id,
                 recorded_at, matches_played, wins, draws, losses, ranking_points)
             VALUES (md5(random()::text), 'competition', 'season', 'round', $1, $2,
                     now(), $3, 0, 0, $3, 0)",
        )
        .bind(match_report_id)
        .bind(team_id)
        .bind(played)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn sequence_of(pool: &sqlx::PgPool, team_id: &str, match_report_id: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT sequence FROM ranking_lines WHERE team_id = $1 AND match_report_id = $2",
        )
        .bind(team_id)
        .bind(match_report_id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    /// Un saut de 3 à 6, comme chez les Crânes : la chaîne casse à la ligne
    /// qui saute, pas avant. L'équipe saine n'est pas citée.
    #[sqlx::test]
    async fn a_jump_in_matches_played_marks_the_chain_broken_from_there(pool: sqlx::PgPool) {
        for (report, played) in [("m1", 1), ("m2", 2), ("m3", 3), ("m4", 6), ("m5", 7)] {
            line(&pool, "cranes", report, played).await;
        }
        for (report, played) in [("m1", 1), ("m4", 2)] {
            line(&pool, "sound", report, played).await;
        }

        let mut tx = pool.begin().await.unwrap();
        let chains = find_broken_chains(&mut tx).await.unwrap();

        assert_eq!(
            chains,
            vec![BrokenChain {
                season_id: "season".into(),
                team_id: "cranes".into(),
                from_sequence: sequence_of(&pool, "cranes", "m4").await,
            }]
        );
    }

    /// Une chaîne qui recommence au-dessus de zéro est cassée dès sa première
    /// ligne : le premier match d'une équipe en compte un.
    #[sqlx::test]
    async fn a_chain_that_does_not_start_at_one_is_broken_from_its_first_line(pool: sqlx::PgPool) {
        line(&pool, "team", "m1", 2).await;

        let mut tx = pool.begin().await.unwrap();
        let chains = find_broken_chains(&mut tx).await.unwrap();

        assert_eq!(chains.len(), 1);
        assert_eq!(
            chains[0].from_sequence,
            sequence_of(&pool, "team", "m1").await
        );
    }

    /// Sur une base saine, la migration ne touche rien — et se marque quand
    /// même, pour ne plus repasser.
    #[sqlx::test]
    async fn a_sound_ranking_is_left_untouched(pool: sqlx::PgPool) {
        line(&pool, "team", "m1", 1).await;
        line(&pool, "team", "m2", 2).await;
        let state = crate::compose(crate::config::AppConfig::for_tests(), pool.clone()).await;

        appliquer(&state, &pool, vec![Box::new(RebuildBrokenRankingChains)])
            .await
            .unwrap();

        let played: Vec<i32> =
            sqlx::query_scalar("SELECT matches_played FROM ranking_lines ORDER BY sequence")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(played, vec![1, 2]);
        let applied: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM applied_data_migrations WHERE name = $1)",
        )
        .bind(RebuildBrokenRankingChains.nom())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(applied);
    }
}
