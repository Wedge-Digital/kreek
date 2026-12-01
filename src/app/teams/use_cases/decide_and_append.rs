//! Relire, décider, appender — et recommencer sur une écriture concurrente.
//!
//! Les gestes d'admin sur l'inscription (valider, rejeter, renvoyer) lisent
//! l'équipe, demandent la décision à l'agrégat, puis appendent à la version
//! lue. Juste après la soumission d'une équipe, le recalcul de sa valeur
//! (`TeamValueRecomputed`, écrit par un écouteur) peut se glisser entre la
//! lecture et l'ajout : le geste échouait alors en 500 sur un conflit de
//! version qu'une simple relecture lève. C'est la concurrence optimiste
//! ordinaire, déjà appliquée au recalcul lui-même (carte 664).

use crate::app::teams::domain::team::{Team, TeamDomainEvent};
use crate::app::teams::ports::{ITeamRepository, RepositoryError};

/// Combien de fois le geste est tenté. Le recalcul de valeur est le seul
/// écrivain concurrent connu : la deuxième tentative passe d'ordinaire, la
/// troisième laisse place à un geste simultané. Au-delà, c'est un défaut, et
/// le conflit sort tel quel pour se voir dans le journal.
pub const MAX_ATTEMPTS: u32 = 3;

#[derive(Debug)]
pub enum DecideAndAppendError<E> {
    TeamNotFound,
    /// L'agrégat (ou la décision) refuse : on ne retente pas.
    Refused(E),
    Repository(RepositoryError),
}

/// Applique `decide` à l'équipe relue et appende son événement, en relisant
/// sur `ConcurrentWrite`, au plus `MAX_ATTEMPTS` fois. La décision est
/// reprise sur l'état relu : si l'écriture concurrente l'a rendue
/// impossible, c'est ce refus qui sort.
// arch:no-instrument — mécanique d'ajout commune : elle s'exécute dans le span du use case appelant, déjà instrumenté
pub async fn decide_and_append<E>(
    team_repo: &dyn ITeamRepository,
    team_id: &str,
    decide: impl Fn(&Team) -> Result<TeamDomainEvent, E>,
) -> Result<(), DecideAndAppendError<E>> {
    let mut attempt = 1;
    loop {
        match attempt_once(team_repo, team_id, &decide).await {
            Err(DecideAndAppendError::Repository(RepositoryError::ConcurrentWrite))
                if attempt < MAX_ATTEMPTS =>
            {
                announce_retry(attempt);
                attempt += 1;
            }
            outcome => return outcome,
        }
    }
}

/// Une tentative : relire, décider, appender à la version lue.
async fn attempt_once<E>(
    team_repo: &dyn ITeamRepository,
    team_id: &str,
    decide: &impl Fn(&Team) -> Result<TeamDomainEvent, E>,
) -> Result<(), DecideAndAppendError<E>> {
    let team = team_repo
        .find_by_id(team_id)
        .await
        .map_err(DecideAndAppendError::Repository)?
        .ok_or(DecideAndAppendError::TeamNotFound)?;
    let event = decide(&team).map_err(DecideAndAppendError::Refused)?;
    team_repo
        .append(team_id, &event, team.version)
        .await
        .map_err(DecideAndAppendError::Repository)?;
    Ok(())
}

/// Émise sous `kreek::app::teams::use_cases::…`, dans le span du use case.
fn announce_retry(attempt: u32) {
    tracing::warn!(
        attempt,
        max_attempts = MAX_ATTEMPTS,
        "geste sur l'équipe : conflit de version, relecture et nouvelle tentative"
    );
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::shared_kernel::bloodbowl::ids::{CompetitionId, RosterId, SeasonId};
    use crate::app::shared_kernel::bloodbowl::staff_counts::{
        ApothecaryCount, AssistantCount, CheerleaderCount, RerollCount,
    };
    use crate::app::shared_kernel::bloodbowl::team::TeamId;
    use crate::app::shared_kernel::identity::ids::{CoachId, SpaceId};
    use crate::app::teams::domain::error::DomainError;
    use crate::app::teams::domain::value_objects::{DedicatedFans, Kpo, RosterName, TeamName};
    use crate::app::teams::use_cases::test_doubles::FakeTeamRepository;

    pub const TEAM: &str = "00000000000000000000000001";

    /// Une équipe tout juste soumise : en attente d'inscription.
    pub fn pending_team() -> Vec<TeamDomainEvent> {
        vec![TeamDomainEvent::TeamCreated {
            team_id: TeamId::try_new(TEAM).unwrap(),
            space_id: SpaceId::try_new("00000000000000000000000002").unwrap(),
            competition_id: CompetitionId::try_new("00000000000000000000000003").unwrap(),
            competition_name: "Ligue de Condate".into(),
            season_id: SeasonId::try_new("00000000000000000000000004").unwrap(),
            season_name: "Saison 2025".into(),
            name: TeamName::try_new("Les Korrigans FC".to_string()).unwrap(),
            logo_url: None,
            roster_id: RosterId::try_new("00000000000000000000000005").unwrap(),
            roster_name: RosterName::try_new("Nains du Granit".to_string()).unwrap(),
            coach_id: CoachId::try_new("00000000000000000000000006").unwrap(),
            coach_name: "Colonel Castor".into(),
            treasury: Kpo(0),
            dedicated_fans: DedicatedFans::try_new(2).unwrap(),
            rerolls: RerollCount(0),
            apothecaries: ApothecaryCount(0),
            assistants: AssistantCount(0),
            cheerleaders: CheerleaderCount(0),
        }]
    }

    async fn reject(repo: &FakeTeamRepository) -> Result<(), DecideAndAppendError<DomainError>> {
        decide_and_append(repo, TEAM, |team| team.reject_enrollment()).await
    }

    #[tokio::test]
    async fn appends_the_decision_at_first_attempt() {
        let repo = FakeTeamRepository::with_events(pending_team());
        assert!(reject(&repo).await.is_ok());
        assert_eq!(repo.batch_count(), 1);
    }

    #[tokio::test]
    async fn rereads_and_retries_after_a_concurrent_write() {
        let repo = FakeTeamRepository::en_conflit(pending_team(), 1);
        assert!(reject(&repo).await.is_ok());
        assert_eq!(
            repo.batch_count(),
            1,
            "un seul ajout, à la tentative qui passe"
        );
    }

    #[tokio::test]
    async fn succeeds_at_the_last_attempt() {
        let repo = FakeTeamRepository::en_conflit(pending_team(), (MAX_ATTEMPTS - 1) as u8);
        assert!(reject(&repo).await.is_ok());
    }

    #[tokio::test]
    async fn gives_up_with_the_conflict_after_max_attempts() {
        let repo = FakeTeamRepository::en_conflit(pending_team(), MAX_ATTEMPTS as u8);
        let outcome = reject(&repo).await;
        assert!(matches!(
            outcome,
            Err(DecideAndAppendError::Repository(
                RepositoryError::ConcurrentWrite
            ))
        ));
        assert_eq!(repo.batch_count(), 0);
    }

    #[tokio::test]
    async fn a_refusal_is_not_retried() {
        let repo = FakeTeamRepository::with_events(pending_team());
        let outcome = decide_and_append(&repo, TEAM, |team| team.dismiss()).await;
        assert!(matches!(outcome, Err(DecideAndAppendError::Refused(_))));
        assert_eq!(repo.batch_count(), 0);
    }

    #[tokio::test]
    async fn an_unknown_team_is_not_found() {
        let repo = FakeTeamRepository::default();
        assert!(matches!(
            reject(&repo).await,
            Err(DecideAndAppendError::TeamNotFound)
        ));
    }
}
