use crate::app::ranking::domain::ranking_line::{
    CasualtiesInflicted, CompletionsMade, FoulsCommitted, MatchScore,
};
use crate::app::ranking::ports::IRankingCompetitionPort;
use crate::app::ranking::use_cases::record_match_ranking_use_case::{
    self, RecordMatchRankingCommand, TeamMatchStats,
};
use crate::app::shared_kernel::app_events::match_report_app_events::{
    ActionTypePayload, MatchActionPublishedPayload, MatchReportAppEvent,
};
use crate::app::shared_kernel::bloodbowl::ids::{CompetitionId, MatchReportId, RoundId, SeasonId};
use crate::app::shared_kernel::bloodbowl::team::TeamId;
use crate::common::services::event_bus::event_bus::EventBus;
use crate::common::services::event_bus::supervision::spawn_listener;
use std::sync::Arc;
use tracing::Instrument;

pub fn init(
    app_event_bus: &EventBus,
    repo: Arc<dyn crate::app::ranking::ports::IRankingRepository>,
    competition_port: Arc<dyn IRankingCompetitionPort>,
) {
    let mut rx = app_event_bus.subscribe();
    spawn_listener(module_path!(), async move {
        loop {
            match rx.recv().await {
                Ok(envelope) => {
                    let Ok(app_event) =
                        serde_json::from_value::<MatchReportAppEvent>(envelope.payload.clone())
                    else {
                        continue;
                    };
                    let MatchReportAppEvent::MatchReportPublished(payload) = app_event else {
                        continue;
                    };
                    let span = tracing::info_span!(
                        "app_event",
                        event = %envelope.event_type,
                        event_id = %envelope.event_id
                    );
                    handle_published(payload, repo.as_ref(), competition_port.as_ref())
                        .instrument(span)
                        .await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("ranking::match_report_published_listener: lagged by {n}");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

async fn handle_published(
    payload: crate::app::shared_kernel::app_events::match_report_app_events::MatchReportPublishedPayload,
    repo: &dyn crate::app::ranking::ports::IRankingRepository,
    competition_port: &dyn IRankingCompetitionPort,
) {
    let Some(cmd) = command_from_payload(payload) else {
        return;
    };
    let match_report_id = cmd.match_report_id.clone();

    if let Err(e) = record_match_ranking_use_case::execute(cmd, repo, competition_port).await {
        tracing::error!(
            "ranking::match_report_published_listener: échec pour {}: {e:?}",
            match_report_id
        );
    }
}

/// La commande d'enregistrement tirée d'un rapport publié, `None` si un
/// identifiant est illisible.
///
/// Publique pour la migration `m009` : la reconstruction du classement compte
/// sorties, agressions et passes avec ce même code, sans quoi elle pourrait
/// diverger de ce que le listener écrit.
pub fn command_from_payload(
    payload: crate::app::shared_kernel::app_events::match_report_app_events::MatchReportPublishedPayload,
) -> Option<RecordMatchRankingCommand> {
    let Ok(competition_id) = CompetitionId::try_new(&payload.competition_id) else {
        return None;
    };
    let Ok(season_id) = SeasonId::try_new(&payload.season_id) else {
        return None;
    };
    let Ok(round_id) = RoundId::try_new(&payload.round_id) else {
        return None;
    };
    let Ok(match_report_id) = MatchReportId::try_new(&payload.match_report_id) else {
        return None;
    };
    let Ok(home_team_id) = TeamId::try_new(&payload.home_team_id) else {
        return None;
    };
    let Ok(away_team_id) = TeamId::try_new(&payload.away_team_id) else {
        return None;
    };

    let cmd = RecordMatchRankingCommand {
        competition_id,
        season_id,
        round_id,
        match_report_id: match_report_id.clone(),
        home_team_id,
        away_team_id,
        home: TeamMatchStats {
            score: MatchScore(payload.home_score),
            casualties: count_sorties(&payload.home_actions),
            fouls: count_agressions(&payload.home_actions),
            completions: count_passes(&payload.home_actions),
        },
        away: TeamMatchStats {
            score: MatchScore(payload.away_score),
            casualties: count_sorties(&payload.away_actions),
            fouls: count_agressions(&payload.away_actions),
            completions: count_passes(&payload.away_actions),
        },
        published_at: payload.published_at,
    };
    Some(cmd)
}

/// Compte les sorties (`Sortie` seule) infligées par une équipe — filtrage IO :
/// le domaine ne connaît pas les types du payload, il reçoit un nombre.
fn count_sorties(actions: &[MatchActionPublishedPayload]) -> CasualtiesInflicted {
    CasualtiesInflicted(count_matching(actions, |a| {
        matches!(a, ActionTypePayload::Sortie)
    }))
}

/// Fautes commises = actions `Agression` (règle 16) — en Blood Bowl, l'agression
/// *est* la faute.
fn count_agressions(actions: &[MatchActionPublishedPayload]) -> FoulsCommitted {
    FoulsCommitted(count_matching(actions, |a| {
        matches!(a, ActionTypePayload::Agression)
    }))
}

/// Réussites = actions `Passe` uniquement (règle 15), ni `Interception` ni `Lancer`.
fn count_passes(actions: &[MatchActionPublishedPayload]) -> CompletionsMade {
    CompletionsMade(count_matching(actions, |a| {
        matches!(a, ActionTypePayload::Passe)
    }))
}

fn count_matching(
    actions: &[MatchActionPublishedPayload],
    is_wanted: impl Fn(&ActionTypePayload) -> bool,
) -> u32 {
    actions.iter().filter(|a| is_wanted(&a.action)).count() as u32
}
