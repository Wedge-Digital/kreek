//! Les statistiques d'une saison, lues sur les comptes rendus publiés (carte
//! 474).
//!
//! **Un port à part**, et non une méthode de plus sur `IMatchReportRepository` :
//! toutes ses doublures de test devraient suivre pour une lecture qu'aucune
//! n'utilise.

use crate::app::match_report::domain::match_report_repository_port::RepositoryError;
use async_trait::async_trait;

/// Les totaux d'une équipe sur la saison. DTO de lecture : les primitives y
/// sont autorisées.
///
/// « Pour » : ce que **son** camp a fait. « Contre » : ce que le camp adverse
/// du même compte rendu a fait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSeasonStatsDto {
    pub team_id: String,
    pub td_for: u32,
    pub td_against: u32,
    pub cas_for: u32,
    pub cas_against: u32,
    pub fouls: u32,
    pub passes: u32,
}

#[async_trait]
pub trait ISeasonStatsRepository: Send + Sync {
    /// Une ligne par équipe ayant au moins un compte rendu publié dans la
    /// saison, à zéro si son camp n'a rien fait.
    async fn find_season_team_stats(
        &self,
        season_id: &str,
    ) -> Result<Vec<TeamSeasonStatsDto>, RepositoryError>;
}
