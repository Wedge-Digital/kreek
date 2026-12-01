use crate::app::teams::domain::error::DomainError;
use crate::app::teams::ports::{ITeamRepository, RepositoryError};
use crate::app::teams::use_cases::commands::DismissTeamCommand;
use crate::app::teams::use_cases::decide_and_append::{decide_and_append, DecideAndAppendError};

pub enum DismissTeamError {
    TeamNotFound,
    Domain(DomainError),
    Repository(RepositoryError),
}

/// Renvoie l'équipe ; relit et retente sur une écriture concurrente
/// (cf. `decide_and_append`).
#[tracing::instrument(skip_all, fields(cmd = ?cmd))]
pub async fn execute(
    cmd: DismissTeamCommand,
    team_repo: &dyn ITeamRepository,
) -> Result<(), DismissTeamError> {
    decide_and_append(team_repo, &cmd.team_id.to_string(), |team| team.dismiss())
        .await
        .map_err(to_error)
}

fn to_error(e: DecideAndAppendError<DomainError>) -> DismissTeamError {
    match e {
        DecideAndAppendError::TeamNotFound => DismissTeamError::TeamNotFound,
        DecideAndAppendError::Refused(e) => DismissTeamError::Domain(e),
        DecideAndAppendError::Repository(e) => DismissTeamError::Repository(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_map_to_the_use_case_errors() {
        assert!(matches!(
            to_error(DecideAndAppendError::TeamNotFound),
            DismissTeamError::TeamNotFound
        ));
        assert!(matches!(
            to_error(DecideAndAppendError::Refused(DomainError::AlreadyDismissed)),
            DismissTeamError::Domain(_)
        ));
        assert!(matches!(
            to_error(DecideAndAppendError::Repository(
                RepositoryError::ConcurrentWrite
            )),
            DismissTeamError::Repository(_)
        ));
    }
}
