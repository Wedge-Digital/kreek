//! Les six tableaux de statistiques d'une saison (carte 474) : six appels d'une
//! seule fonction de tri-et-rang, sur une seule lecture des totaux.

use crate::app::match_report::domain::match_report_repository_port::RepositoryError;
use crate::app::match_report::domain::season_stats_repository_port::{
    ISeasonStatsRepository, TeamSeasonStatsDto,
};
use crate::app::match_report::ports::ITeamDataPort;
use crate::app::match_report::use_cases::team_names_service::{resolve_team_names, TeamNames};
use std::collections::{BTreeSet, HashMap};

/// Nombre de lignes par tableau.
const ROWS_PER_TABLE: usize = 5;

/// Ce qu'affiche une équipe que le port d'équipe ne trouve pas : un gabarit
/// n'invente aucun nom.
const UNKNOWN: &str = "—";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatRow {
    pub rank: u32,
    pub coach: String,
    pub team: String,
    pub value: u32,
}

/// Les six tableaux, **nommés** : six `Vec` positionnels s'intervertiraient
/// sans que le compilateur bronche — et un « Top » montrerait des flops.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SeasonStatTables {
    pub top_tds: Vec<StatRow>,
    pub top_casualties: Vec<StatRow>,
    pub flop_tds: Vec<StatRow>,
    pub flop_casualties: Vec<StatRow>,
    pub top_fouls: Vec<StatRow>,
    pub top_passes: Vec<StatRow>,
}

impl SeasonStatTables {
    /// Les tableaux sans seuil ont une ligne par équipe ayant joué : le premier
    /// vide, aucun match n'est publié. D'où un seul état vide, et non six.
    pub fn is_empty(&self) -> bool {
        self.top_tds.is_empty()
    }
}

/// Une ligne classée, avant que les noms soient résolus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RankedTeam {
    rank: u32,
    team_id: String,
    value: u32,
}

/// Les six classements, par identifiant d'équipe.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct SeasonRanking {
    top_tds: Vec<RankedTeam>,
    top_casualties: Vec<RankedTeam>,
    flop_tds: Vec<RankedTeam>,
    flop_casualties: Vec<RankedTeam>,
    top_fouls: Vec<RankedTeam>,
    top_passes: Vec<RankedTeam>,
}

/// Top = ce que l'équipe a marqué, infligé, commis ou réussi ; Flop = ce
/// qu'elle a encaissé. Agressions et passes : les seules équipes à 1 ou plus.
fn rank_season(stats: &[TeamSeasonStatsDto]) -> SeasonRanking {
    SeasonRanking {
        top_tds: ranked(stats, |t| t.td_for, 0),
        top_casualties: ranked(stats, |t| t.cas_for, 0),
        flop_tds: ranked(stats, |t| t.td_against, 0),
        flop_casualties: ranked(stats, |t| t.cas_against, 0),
        top_fouls: ranked(stats, |t| t.fouls, 1),
        top_passes: ranked(stats, |t| t.passes, 1),
    }
}

/// Tri décroissant sur `key`, puis par `team_id` : l'ordre des ex æquo est
/// arbitraire mais **stable** d'un rafraîchissement à l'autre. Rangs 1 à 5,
/// consécutifs même à égalité. Seules les équipes à `min` ou plus entrent.
fn ranked(
    stats: &[TeamSeasonStatsDto],
    key: fn(&TeamSeasonStatsDto) -> u32,
    min: u32,
) -> Vec<RankedTeam> {
    let mut sorted: Vec<&TeamSeasonStatsDto> = stats.iter().filter(|t| key(t) >= min).collect();
    sorted.sort_by(|a, b| key(b).cmp(&key(a)).then_with(|| a.team_id.cmp(&b.team_id)));
    sorted
        .into_iter()
        .take(ROWS_PER_TABLE)
        .zip(1..)
        .map(|(t, rank)| RankedTeam {
            rank,
            team_id: t.team_id.clone(),
            value: key(t),
        })
        .collect()
}

impl SeasonRanking {
    fn tables(&self) -> [&Vec<RankedTeam>; 6] {
        [
            &self.top_tds,
            &self.top_casualties,
            &self.flop_tds,
            &self.flop_casualties,
            &self.top_fouls,
            &self.top_passes,
        ]
    }

    /// Les équipes affichées — au plus trente : on ne résout pas les noms de
    /// toute la saison pour en montrer une partie.
    fn displayed_team_ids(&self) -> BTreeSet<String> {
        let rows = self.tables().into_iter().flatten();
        rows.map(|r| r.team_id.clone()).collect()
    }
}

/// Les lignes d'un tableau, nommées ; « — » pour une équipe introuvable.
fn to_stat_rows(ranked: &[RankedTeam], names: &HashMap<String, TeamNames>) -> Vec<StatRow> {
    let row = |r: &RankedTeam| {
        let found = names.get(&r.team_id);
        StatRow {
            rank: r.rank,
            coach: found.map_or(UNKNOWN, |n| n.coach.as_str()).to_string(),
            team: found.map_or(UNKNOWN, |n| n.team.as_str()).to_string(),
            value: r.value,
        }
    };
    ranked.iter().map(row).collect()
}

fn build_stat_tables(
    ranking: &SeasonRanking,
    names: &HashMap<String, TeamNames>,
) -> SeasonStatTables {
    SeasonStatTables {
        top_tds: to_stat_rows(&ranking.top_tds, names),
        top_casualties: to_stat_rows(&ranking.top_casualties, names),
        flop_tds: to_stat_rows(&ranking.flop_tds, names),
        flop_casualties: to_stat_rows(&ranking.flop_casualties, names),
        top_fouls: to_stat_rows(&ranking.top_fouls, names),
        top_passes: to_stat_rows(&ranking.top_passes, names),
    }
}

/// Lit les totaux, classe, puis nomme les seules équipes affichées. Un échec
/// de lecture est rendu tel quel — **jamais** six tableaux vides, qu'on
/// prendrait pour une saison sans match.
pub async fn load_season_stat_tables(
    repo: &dyn ISeasonStatsRepository,
    team_data: &dyn ITeamDataPort,
    season_id: &str,
) -> Result<SeasonStatTables, RepositoryError> {
    let stats = repo.find_season_team_stats(season_id).await?;
    let ranking = rank_season(&stats);
    let names = resolve_team_names(team_data, &ranking.displayed_team_ids()).await;
    Ok(build_stat_tables(&ranking, &names))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::match_report::ports::{JourneymanPositionDto, RosterPositionDto, TeamInfoDto};
    use async_trait::async_trait;
    use std::sync::Mutex;

    fn team(
        id: &str,
        td_for: u32,
        td_against: u32,
        cas_for: u32,
        cas_against: u32,
    ) -> TeamSeasonStatsDto {
        TeamSeasonStatsDto {
            team_id: id.into(),
            td_for,
            td_against,
            cas_for,
            cas_against,
            fouls: 0,
            passes: 0,
        }
    }

    fn with_fouls_and_passes(
        mut t: TeamSeasonStatsDto,
        fouls: u32,
        passes: u32,
    ) -> TeamSeasonStatsDto {
        t.fouls = fouls;
        t.passes = passes;
        t
    }

    /// Chaque équipe connue s'appelle « Équipe <id> », menée par « Coach <id> ».
    fn names_of(stats: &[TeamSeasonStatsDto]) -> HashMap<String, TeamNames> {
        let named = |t: &TeamSeasonStatsDto| {
            let names = TeamNames {
                team: format!("Équipe {}", t.team_id),
                coach: format!("Coach {}", t.team_id),
            };
            (t.team_id.clone(), names)
        };
        stats.iter().map(named).collect()
    }

    /// Classe et nomme, comme `load_season_stat_tables` sans les ports.
    fn build_stat_tables_of(stats: Vec<TeamSeasonStatsDto>) -> SeasonStatTables {
        build_stat_tables(&rank_season(&stats), &names_of(&stats))
    }

    fn teams_of(rows: &[StatRow]) -> Vec<&str> {
        rows.iter().map(|r| r.team.as_str()).collect()
    }

    #[test]
    fn top_tds_ranks_by_touchdowns_scored_descending() {
        let tables = build_stat_tables_of(vec![
            team("a", 3, 0, 0, 0),
            team("b", 9, 0, 0, 0),
            team("c", 5, 0, 0, 0),
        ]);

        assert_eq!(
            teams_of(&tables.top_tds),
            ["Équipe b", "Équipe c", "Équipe a"]
        );
        assert_eq!(tables.top_tds[0].value, 9);
        assert_eq!(tables.top_tds[0].coach, "Coach b");
    }

    /// Le flop est le **pire** : celui qui a le plus encaissé, pas le moins.
    #[test]
    fn flop_tds_ranks_by_touchdowns_conceded_descending() {
        let tables = build_stat_tables_of(vec![
            team("a", 9, 1, 0, 0),
            team("b", 0, 12, 0, 0),
            team("c", 4, 6, 0, 0),
        ]);

        assert_eq!(
            teams_of(&tables.flop_tds),
            ["Équipe b", "Équipe c", "Équipe a"]
        );
        assert_eq!(tables.flop_tds[0].value, 12);
    }

    /// Une équipe qui **inflige beaucoup et encaisse peu** : une inversion des
    /// colonnes la ferait passer de première du Top à première du Flop.
    #[test]
    fn casualties_for_and_against_are_not_swapped() {
        let brute = team("brute", 0, 0, 20, 1);
        let victime = team("victime", 0, 0, 2, 15);

        let tables = build_stat_tables_of(vec![brute, victime]);

        assert_eq!(tables.top_casualties[0].team, "Équipe brute");
        assert_eq!(tables.top_casualties[0].value, 20);
        assert_eq!(tables.flop_casualties[0].team, "Équipe victime");
        assert_eq!(tables.flop_casualties[0].value, 15);
    }

    #[test]
    fn ranks_start_at_one_and_are_consecutive() {
        let tables = build_stat_tables_of(vec![
            team("a", 4, 0, 0, 0),
            team("b", 4, 0, 0, 0),
            team("c", 1, 0, 0, 0),
        ]);

        let ranks: Vec<u32> = tables.top_tds.iter().map(|r| r.rank).collect();
        assert_eq!(ranks, [1, 2, 3], "même à égalité, les rangs se suivent");
    }

    /// Arbitraire, mais stable : l'ordre d'entrée change, la sortie non.
    #[test]
    fn two_tied_teams_keep_the_same_order_across_calls() {
        let first = build_stat_tables_of(vec![team("zeta", 7, 0, 0, 0), team("alpha", 7, 0, 0, 0)]);
        let second =
            build_stat_tables_of(vec![team("alpha", 7, 0, 0, 0), team("zeta", 7, 0, 0, 0)]);

        assert_eq!(first, second);
        assert_eq!(teams_of(&first.top_tds), ["Équipe alpha", "Équipe zeta"]);
    }

    fn six(t: &SeasonStatTables) -> [&Vec<StatRow>; 6] {
        [
            &t.top_tds,
            &t.top_casualties,
            &t.flop_tds,
            &t.flop_casualties,
            &t.top_fouls,
            &t.top_passes,
        ]
    }

    #[test]
    fn only_five_rows_out_of_twelve_teams() {
        let stats = (0..12u32)
            .map(|i| with_fouls_and_passes(team(&format!("t{i:02}"), i, i, i, i), i, i))
            .collect();

        let tables = build_stat_tables_of(stats);

        for rows in six(&tables) {
            assert_eq!(rows.len(), 5);
            assert_eq!(
                rows[0].value, 11,
                "les cinq meilleurs, pas les cinq premiers lus"
            );
        }
    }

    #[test]
    fn fewer_than_five_teams_give_fewer_than_five_rows() {
        let tables = build_stat_tables_of(vec![team("a", 1, 1, 1, 1), team("b", 2, 2, 2, 2)]);

        assert_eq!(tables.top_tds.len(), 2, "pas de bourrage");
        assert!(!tables.is_empty());
    }

    #[test]
    fn no_team_gives_six_empty_tables() {
        let tables = build_stat_tables_of(vec![]);

        assert_eq!(tables, SeasonStatTables::default());
        assert!(tables.is_empty());
    }

    #[test]
    fn teams_without_fouls_are_left_out_of_top_fouls() {
        let tables = build_stat_tables_of(vec![
            with_fouls_and_passes(team("a", 0, 0, 0, 0), 2, 0),
            with_fouls_and_passes(team("b", 0, 0, 0, 0), 0, 3),
        ]);

        assert_eq!(teams_of(&tables.top_fouls), ["Équipe a"]);
        assert_eq!(teams_of(&tables.top_passes), ["Équipe b"]);
    }

    /// Une saison jouée sans agression : ce tableau seul est vide, la saison ne
    /// l'est pas.
    #[test]
    fn a_season_without_fouls_has_an_empty_fouls_table_only() {
        let tables = build_stat_tables_of(vec![with_fouls_and_passes(team("a", 2, 1, 1, 0), 0, 1)]);

        assert!(tables.top_fouls.is_empty());
        assert!(!tables.top_passes.is_empty());
        assert!(!tables.is_empty());
    }

    #[test]
    fn an_unknown_team_is_shown_as_a_dash() {
        let stats = vec![team("ghost", 3, 0, 0, 0)];

        let tables = build_stat_tables(&rank_season(&stats), &HashMap::new());

        assert_eq!(tables.top_tds[0].team, "—");
        assert_eq!(tables.top_tds[0].coach, "—");
        assert_eq!(tables.top_tds[0].value, 3);
    }

    #[test]
    fn displayed_team_ids_gathers_each_table_once() {
        let ranking = rank_season(&[team("a", 1, 0, 0, 0), team("b", 0, 1, 0, 0)]);

        let ids: Vec<String> = ranking.displayed_team_ids().into_iter().collect();

        assert_eq!(ids, ["a", "b"]);
    }

    // ── load_season_stat_tables ──────────────────────────────────────────────

    struct FakeStatsRepo(Option<Vec<TeamSeasonStatsDto>>);

    #[async_trait]
    impl ISeasonStatsRepository for FakeStatsRepo {
        async fn find_season_team_stats(
            &self,
            _season_id: &str,
        ) -> Result<Vec<TeamSeasonStatsDto>, RepositoryError> {
            self.0
                .clone()
                .ok_or_else(|| RepositoryError::Rehydration("base indisponible".into()))
        }
    }

    /// Le port d'équipe qui note les équipes qu'on lui demande.
    #[derive(Default)]
    struct RecordingTeams {
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl ITeamDataPort for RecordingTeams {
        async fn is_team_ready_to_play(&self, _: &str) -> Result<bool, String> {
            Ok(true)
        }
        async fn is_team_in_player_improvement(&self, _: &str) -> Result<bool, String> {
            Ok(false)
        }
        async fn is_coach_of_team(&self, _: &str, _: &str) -> Result<bool, String> {
            Ok(false)
        }
        async fn find_team_coach(&self, _: &str) -> Result<Option<String>, String> {
            Ok(None)
        }
        async fn find_team_info(&self, team_id: &str) -> Option<TeamInfoDto> {
            self.asked.lock().unwrap().push(team_id.into());
            Some(TeamInfoDto {
                team_name: format!("Équipe {team_id}"),
                coach_name: format!("Coach {team_id}"),
                roster_name: String::new(),
                roster_id: String::new(),
                logo_url: None,
                dedicated_fans: 0,
            })
        }
        async fn find_team_value(&self, _: &str) -> Option<u32> {
            None
        }
        async fn find_team_treasury(&self, _: &str) -> Option<u32> {
            None
        }
        async fn find_journeyman_position(&self, _: &str) -> Option<JourneymanPositionDto> {
            None
        }
        async fn find_roster_positions(&self, _: &str) -> Vec<RosterPositionDto> {
            vec![]
        }
        async fn find_team_season(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[tokio::test]
    async fn load_season_stat_tables_builds_the_named_tables() {
        let repo = FakeStatsRepo(Some(vec![team("a", 3, 1, 2, 0)]));
        let teams = RecordingTeams::default();

        let tables = load_season_stat_tables(&repo, &teams, "saison-1")
            .await
            .unwrap();

        assert_eq!(tables.top_tds[0].team, "Équipe a");
        assert_eq!(tables.top_tds[0].coach, "Coach a");
    }

    /// Douze équipes, dont une seule hors de tout tableau : c'est la seule dont
    /// on ne demande pas le nom.
    #[tokio::test]
    async fn names_are_resolved_only_for_displayed_teams() {
        let mut stats: Vec<_> = (1..=11u32)
            .map(|i| team(&format!("t{i:02}"), i, 0, 0, 0))
            .collect();
        stats.push(team("zz-quiet", 0, 0, 0, 0));
        let teams = RecordingTeams::default();

        load_season_stat_tables(&FakeStatsRepo(Some(stats)), &teams, "s")
            .await
            .unwrap();

        let asked = teams.asked.lock().unwrap();
        assert!(!asked.contains(&"zz-quiet".to_string()), "{asked:?}");
        assert!(asked.len() <= 30);
    }

    /// Une panne de lecture n'est pas une saison vide.
    #[tokio::test]
    async fn a_repository_failure_is_an_error_not_an_empty_state() {
        let teams = RecordingTeams::default();

        let result = load_season_stat_tables(&FakeStatsRepo(None), &teams, "s").await;

        assert!(result.is_err());
    }
}
