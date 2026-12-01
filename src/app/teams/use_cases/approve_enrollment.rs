use crate::app::shared_kernel::identity::ids::EntityId;
use crate::app::teams::domain::error::DomainError;
use crate::app::teams::domain::team::{Team, TeamDomainEvent};
use crate::app::teams::ports::{ITeamRepository, RepositoryError};
use crate::app::teams::use_cases::decide_and_append::{decide_and_append, DecideAndAppendError};

#[derive(Debug)]
pub enum ApproveEnrollmentError {
    TeamNotFound,
    Domain(DomainError),
    Repository(RepositoryError),
}

/// Inscrit l'équipe ; relit et retente sur une écriture concurrente
/// (cf. `decide_and_append`). Appelé par l'admin et par l'inscription
/// automatique, qui suit de près la création — et donc le recalcul de valeur.
#[tracing::instrument(skip_all, fields(team_id = ?team_id))]
pub async fn execute(
    team_id: &EntityId,
    team_repo: &dyn ITeamRepository,
) -> Result<(), ApproveEnrollmentError> {
    decide_and_append(team_repo, &team_id.to_string(), enroll)
        .await
        .map_err(to_error)
}

/// La décision : inscrire dans la compétition et la saison de l'équipe.
fn enroll(team: &Team) -> Result<TeamDomainEvent, ApproveEnrollmentError> {
    let competition_id = team
        .competition_id
        .clone()
        .ok_or(ApproveEnrollmentError::TeamNotFound)?;
    let competition_name = team.competition_name.clone().unwrap_or_default();
    let season_id = team
        .season_id
        .clone()
        .ok_or(ApproveEnrollmentError::TeamNotFound)?;
    let season_name = team.season_name.clone().unwrap_or_default();
    team.enroll(competition_id, competition_name, season_id, season_name)
        .map_err(ApproveEnrollmentError::Domain)
}

fn to_error(e: DecideAndAppendError<ApproveEnrollmentError>) -> ApproveEnrollmentError {
    match e {
        DecideAndAppendError::TeamNotFound => ApproveEnrollmentError::TeamNotFound,
        DecideAndAppendError::Refused(e) => e,
        DecideAndAppendError::Repository(e) => ApproveEnrollmentError::Repository(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::teams::use_cases::decide_and_append::tests::{pending_team, TEAM};
    use crate::app::teams::use_cases::test_doubles::FakeTeamRepository;

    fn team_id() -> EntityId {
        EntityId::try_new(TEAM).unwrap()
    }

    #[tokio::test]
    async fn a_concurrent_write_does_not_fail_the_enrollment() {
        let repo = FakeTeamRepository::en_conflit(pending_team(), 1);
        assert!(execute(&team_id(), &repo).await.is_ok());
        assert!(matches!(
            repo.appended().as_slice(),
            [TeamDomainEvent::TeamEnrolled { .. }]
        ));
    }

    #[test]
    fn enroll_refuses_an_already_enrolled_team() {
        let mut events = pending_team();
        let team = Team::hydrate(&events).unwrap();
        events.push(enroll(&team).unwrap());
        let enrolled = Team::hydrate(&events).unwrap();
        assert!(matches!(
            enroll(&enrolled),
            Err(ApproveEnrollmentError::Domain(_))
        ));
    }

    #[test]
    fn errors_map_to_the_use_case_errors() {
        assert!(matches!(
            to_error(DecideAndAppendError::TeamNotFound),
            ApproveEnrollmentError::TeamNotFound
        ));
        assert!(matches!(
            to_error(DecideAndAppendError::Refused(
                ApproveEnrollmentError::TeamNotFound
            )),
            ApproveEnrollmentError::TeamNotFound
        ));
        assert!(matches!(
            to_error(DecideAndAppendError::Repository(
                RepositoryError::ConcurrentWrite
            )),
            ApproveEnrollmentError::Repository(_)
        ));
    }
}
