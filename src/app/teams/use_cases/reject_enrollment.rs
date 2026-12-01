use crate::app::teams::domain::error::DomainError;
use crate::app::teams::ports::{ITeamRepository, RepositoryError};
use crate::app::teams::use_cases::commands::RejectEnrollmentCommand;
use crate::app::teams::use_cases::decide_and_append::{decide_and_append, DecideAndAppendError};

#[derive(Debug)]
pub enum RejectEnrollmentError {
    TeamNotFound,
    Domain(DomainError),
    Repository(RepositoryError),
}

/// Rejette l'inscription ; relit et retente sur une écriture concurrente
/// (cf. `decide_and_append`).
#[tracing::instrument(skip_all, fields(cmd = ?cmd))]
pub async fn execute(
    cmd: RejectEnrollmentCommand,
    team_repo: &dyn ITeamRepository,
) -> Result<(), RejectEnrollmentError> {
    decide_and_append(team_repo, &cmd.team_id.to_string(), |team| {
        team.reject_enrollment()
    })
    .await
    .map_err(to_error)
}

fn to_error(e: DecideAndAppendError<DomainError>) -> RejectEnrollmentError {
    match e {
        DecideAndAppendError::TeamNotFound => RejectEnrollmentError::TeamNotFound,
        DecideAndAppendError::Refused(e) => RejectEnrollmentError::Domain(e),
        DecideAndAppendError::Repository(e) => RejectEnrollmentError::Repository(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shared_kernel::bloodbowl::team::TeamId;
    use crate::app::teams::use_cases::decide_and_append::tests::{pending_team, TEAM};
    use crate::app::teams::use_cases::test_doubles::FakeTeamRepository;

    fn cmd() -> RejectEnrollmentCommand {
        RejectEnrollmentCommand {
            team_id: TeamId::try_new(TEAM).unwrap(),
        }
    }

    #[tokio::test]
    async fn a_concurrent_write_does_not_fail_the_rejection() {
        let repo = FakeTeamRepository::en_conflit(pending_team(), 1);
        assert!(execute(cmd(), &repo).await.is_ok());
    }

    #[test]
    fn errors_map_to_the_use_case_errors() {
        assert!(matches!(
            to_error(DecideAndAppendError::TeamNotFound),
            RejectEnrollmentError::TeamNotFound
        ));
        assert!(matches!(
            to_error(DecideAndAppendError::Refused(DomainError::AlreadyDismissed)),
            RejectEnrollmentError::Domain(_)
        ));
        assert!(matches!(
            to_error(DecideAndAppendError::Repository(
                RepositoryError::ConcurrentWrite
            )),
            RejectEnrollmentError::Repository(_)
        ));
    }
}
