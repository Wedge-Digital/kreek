//! Les noms d'équipe et de coach d'un ensemble d'équipes, par le port d'équipe
//! (carte 474). Les contrôleurs ne voient pas `TeamInfoDto`.

use crate::app::match_report::ports::{ITeamDataPort, TeamInfoDto};
use futures_util::future::join_all;
use std::collections::{BTreeSet, HashMap};

/// Ce qu'on affiche d'une équipe : son nom et celui de son coach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamNames {
    pub team: String,
    pub coach: String,
}

impl TeamNames {
    fn from_info(info: TeamInfoDto) -> Self {
        Self {
            team: info.team_name,
            coach: info.coach_name,
        }
    }
}

// arch:no-instrument — lecture d'affichage : résout des noms, sans intention métier
pub async fn resolve_team_names(
    team_data: &dyn ITeamDataPort,
    team_ids: &BTreeSet<String>,
) -> HashMap<String, TeamNames> {
    let lookups = team_ids.iter().map(|id| team_data.find_team_info(id));
    let infos = join_all(lookups).await;
    team_ids
        .iter()
        .zip(infos)
        .filter_map(|(id, info)| Some((id.clone(), TeamNames::from_info(info?))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::match_report::use_cases::test_doubles::NamedTeams;

    fn ids(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[tokio::test]
    async fn known_teams_are_named_and_unknown_ones_are_left_out() {
        let teams = NamedTeams::default().named("a", "Les Rats");

        let names = resolve_team_names(&teams, &ids(&["a", "ghost"])).await;

        assert_eq!(names["a"].team, "Les Rats");
        assert!(!names.contains_key("ghost"), "aucun nom inventé");
    }

    #[test]
    fn from_info_keeps_team_and_coach_names() {
        let names = TeamNames::from_info(TeamInfoDto {
            team_name: "Les Rats".into(),
            coach_name: "Bob".into(),
            roster_name: String::new(),
            roster_id: String::new(),
            logo_url: None,
            dedicated_fans: 0,
        });

        assert_eq!(
            names,
            TeamNames {
                team: "Les Rats".into(),
                coach: "Bob".into()
            }
        );
    }
}
