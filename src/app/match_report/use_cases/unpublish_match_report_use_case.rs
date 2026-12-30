use crate::app::match_report::domain::error::DomainError;
use crate::app::match_report::domain::events::MatchReportDomainEvent;
use crate::app::match_report::domain::match_report_published::MatchReportPublished;
use crate::app::match_report::domain::match_report_repository_port::{
    IMatchReportRepository, RepositoryError,
};
use crate::app::match_report::domain::match_report_state::MatchReportState;
use crate::app::match_report::domain::value_objects::{CorrectionBlocker, CorrectionEligibility};
use crate::app::match_report::ports::{IPlayerDataPort, ITeamDataPort};
use crate::app::match_report::use_cases::correction_eligibility_service;
use crate::app::shared_kernel::bloodbowl::ids::MatchReportId;
use crate::app::shared_kernel::identity::ids::CoachId;
use crate::common::services::event_bus::domain_event_publication::emettre;
use crate::common::services::event_bus::event_bus::EventBus;

#[derive(Debug)]
pub struct UnpublishMatchReportCommand {
    pub match_report_id: MatchReportId,
    pub unpublished_by: CoachId,
}

#[derive(Debug)]
pub enum UnpublishMatchReportError {
    NotFound,
    NotPublished,
    NotEligible(CorrectionBlocker),
    /// Une autre écriture est passée entre le chargement et l'append (carte 623).
    Conflict,
    Repository(String),
}

impl UnpublishMatchReportError {
    /// `ConcurrentWrite` garde son sens au lieu de se fondre dans `Repository`.
    fn from_repository(e: RepositoryError) -> Self {
        match e {
            RepositoryError::ConcurrentWrite => Self::Conflict,
            other => Self::Repository(other.to_string()),
        }
    }
}

/// Ramène un rapport publié en état corrigeable.
///
/// Symétrique de `publish_match_report_use_case`, y compris la convention
/// `version - 1` sur l'append. L'app event bus n'apparaît pas ici : le use case
/// émet un domain event sur le bus interne, le publisher fait la conversion.
#[tracing::instrument(skip_all, fields(cmd = ?cmd))]
pub async fn execute(
    cmd: UnpublishMatchReportCommand,
    repo: &dyn IMatchReportRepository,
    team_data: &dyn ITeamDataPort,
    player_data: &dyn IPlayerDataPort,
    bus: &EventBus,
) -> Result<(), UnpublishMatchReportError> {
    let mr_id = cmd.match_report_id.to_string();
    let published = load_published(repo, &mr_id).await?;
    let sources = correction_eligibility_service::EligibilitySources {
        team_data,
        player_data,
        repo,
    };
    let eligibility = eligibility_of(&published, &cmd.match_report_id, &sources).await;

    let (rtp, event) = published
        .unpublish(cmd.unpublished_by, eligibility)
        .map_err(to_error)
        .map_err(|refus| journaliser_le_refus(&mr_id, refus))?;

    persist_and_announce(repo, bus, &mr_id, &event, rtp.version - 1).await
}

/// Persiste l'événement puis l'annonce sur le bus **interne** du BC. C'est le
/// publisher qui le convertira en app events — le use case ne connaît pas
/// l'app event bus.
async fn persist_and_announce(
    repo: &dyn IMatchReportRepository,
    bus: &EventBus,
    mr_id: &str,
    event: &MatchReportDomainEvent,
    version: u64,
) -> Result<(), UnpublishMatchReportError> {
    repo.append(mr_id, event, version)
        .await
        .map_err(UnpublishMatchReportError::from_repository)?;
    emettre(bus, event.to_enveloppe(mr_id));
    Ok(())
}

async fn eligibility_of(
    published: &MatchReportPublished,
    match_report_id: &MatchReportId,
    sources: &correction_eligibility_service::EligibilitySources<'_>,
) -> CorrectionEligibility {
    correction_eligibility_service::evaluate(
        &published.home_team_id,
        &published.away_team_id,
        match_report_id,
        sources,
    )
    .await
}

async fn load_published(
    repo: &dyn IMatchReportRepository,
    mr_id: &str,
) -> Result<MatchReportPublished, UnpublishMatchReportError> {
    let state = repo
        .find_by_id(mr_id)
        .await
        .map_err(UnpublishMatchReportError::from_repository)?
        .ok_or(UnpublishMatchReportError::NotFound)?;

    match state {
        MatchReportState::Published(p) => Ok(p),
        _ => Err(UnpublishMatchReportError::NotPublished),
    }
}

/// **Un refus d'éligibilité ne laissait aucune trace** (carte 486).
///
/// Le contrôleur fait passer `Ok(())` et `Err(NotEligible(_))` par la même
/// sortie `refresh()` : mesuré, les deux rendent `200`, `hx-refresh: true` et
/// un corps vide. C'est défendable à l'écran, où la page rechargée montre le
/// motif recalculé — mais aucun appelant non humain ne peut distinguer les deux
/// cas, et rien nulle part n'en gardait mémoire.
///
/// Une dépublication refusée en six millisecondes se lisait donc, côté test,
/// comme une transition qui n'arrive pas : la CI de `demo` a été rouge trois
/// runs sur quatre sur un message qui accusait le délai.
///
/// `info` et non `warn` : ce n'est pas une anomalie, c'est un garde-fou qui
/// fait son travail. Mais il faut que ça franchisse le filtre — sous `debug`,
/// la ligne n'existerait pas en production.
fn journaliser_le_refus(
    match_report_id: &str,
    refus: UnpublishMatchReportError,
) -> UnpublishMatchReportError {
    if let UnpublishMatchReportError::NotEligible(blocker) = &refus {
        tracing::info!(
            match_report_id,
            ?blocker,
            "dépublication refusée : le rapport n'est plus corrigeable"
        );
    }
    refus
}

fn to_error(e: DomainError) -> UnpublishMatchReportError {
    match e {
        DomainError::CorrectionNotAllowed(blocker) => {
            UnpublishMatchReportError::NotEligible(blocker)
        }
        other => UnpublishMatchReportError::Repository(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::services::observability::capture_journal::capture_sous_le_filtre_de_production;

    use crate::app::match_report::domain::match_report_repository_port::{
        MatchActionRow, RepositoryError,
    };
    use crate::app::match_report::domain::value_objects::{
        CorrectionEligibility, DedicatedFans, FanFactorMod, MatchGain, MatchReportOrigin, TeamSide,
    };
    use crate::app::match_report::ports::{
        JourneymanPositionDto, PositionCountDto, RosterPositionDto, TeamInfoDto,
    };
    use crate::app::shared_kernel::bloodbowl::ids::{CompetitionId, RoundId, SeasonId};
    use crate::app::shared_kernel::bloodbowl::team::TeamId;
    use crate::app::shared_kernel::identity::ids::SpaceId;
    use crate::common::services::event_bus::event_bus::new_bus;
    use std::sync::Mutex;

    // ── Fakes ─────────────────────────────────────────────────────────────

    struct FakeRepo {
        state: Option<MatchReportState>,
        appended: Mutex<Vec<MatchReportDomainEvent>>,
        later_match_published: bool,
    }

    impl FakeRepo {
        fn with(state: Option<MatchReportState>) -> Self {
            Self {
                state,
                appended: Mutex::new(vec![]),
                later_match_published: false,
            }
        }
    }

    #[async_trait::async_trait]
    impl IMatchReportRepository for FakeRepo {
        async fn find_entry_mode(
            &self,
            _: &str,
        ) -> Result<
            Option<crate::app::match_report::domain::match_report_repository_port::EntryModeRow>,
            RepositoryError,
        > {
            Ok(None)
        }
        async fn find_access_scope(
            &self,
            _: &str,
        ) -> Result<Option<(String, String, String)>, RepositoryError> {
            Ok(None)
        }

        async fn find_team_ids(
            &self,
            _: &str,
        ) -> Result<Option<(String, String)>, RepositoryError> {
            Ok(None)
        }
        /// Doublure : le contrôle d'appartenance est exercé par les tests de
        /// handler, sur une vraie base.
        async fn find_space_id(&self, _: &str) -> Result<Option<String>, RepositoryError> {
            Ok(None)
        }

        async fn append(
            &self,
            _: &str,
            event: &MatchReportDomainEvent,
            _: u64,
        ) -> Result<u64, RepositoryError> {
            self.appended.lock().unwrap().push(event.clone());
            Ok(1)
        }
        async fn find_by_id(&self, _: &str) -> Result<Option<MatchReportState>, RepositoryError> {
            // `MatchReportState` n'est pas `Clone` : on rejoue l'état stocké en
            // le reconstruisant, ce qui suffit aux assertions de ces tests.
            Ok(match &self.state {
                Some(MatchReportState::Published(p)) => {
                    Some(MatchReportState::Published(p.clone()))
                }
                Some(MatchReportState::ReadyToPublish(r)) => {
                    Some(MatchReportState::ReadyToPublish(r.clone()))
                }
                _ => None,
            })
        }
        async fn append_many(
            &self,
            _: &str,
            _: Vec<MatchReportDomainEvent>,
            _: u64,
        ) -> Result<u64, RepositoryError> {
            Ok(1)
        }
        async fn find_id_by_pairing(&self, _: &str) -> Result<Option<String>, RepositoryError> {
            Ok(None)
        }
        async fn find_phases_by_pairings(
            &self,
            _: &[String],
        ) -> Result<Vec<(String, String)>, RepositoryError> {
            Ok(vec![])
        }
        async fn find_entry_states_by_pairings(
            &self,
            _: &str,
            _: &[String],
        ) -> Result<
            Vec<crate::app::match_report::domain::match_report_repository_port::PairingEntryRow>,
            RepositoryError,
        > {
            Ok(vec![])
        }
        async fn find_id_by_round_and_teams(
            &self,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<Option<String>, RepositoryError> {
            Ok(None)
        }
        async fn find_actions_by_match(
            &self,
            _: &str,
        ) -> Result<Vec<MatchActionRow>, RepositoryError> {
            Ok(vec![])
        }

        async fn has_later_published_match(
            &self,
            _: &str,
            _: &str,
        ) -> Result<bool, RepositoryError> {
            Ok(self.later_match_published)
        }
    }

    struct FakeTeamData {
        in_improvement: bool,
    }
    #[async_trait::async_trait]
    impl ITeamDataPort for FakeTeamData {
        async fn is_team_in_player_improvement(&self, _: &str) -> Result<bool, String> {
            Ok(self.in_improvement)
        }
        async fn is_team_ready_to_play(&self, _: &str) -> Result<bool, String> {
            Ok(false)
        }
        async fn is_coach_of_team(&self, _: &str, _: &str) -> Result<bool, String> {
            Ok(true)
        }
        async fn find_team_coach(&self, _: &str) -> Result<Option<String>, String> {
            Ok(None)
        }
        async fn find_team_info(&self, _: &str) -> Option<TeamInfoDto> {
            None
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

    struct FakePlayerData {
        spp_spent: bool,
    }
    #[async_trait::async_trait]
    impl IPlayerDataPort for FakePlayerData {
        async fn has_spent_spp_since_match(&self, _: &str, _: &str) -> Result<bool, String> {
            Ok(self.spp_spent)
        }
        async fn count_available_players(&self, _: &str) -> Result<usize, String> {
            Ok(11)
        }
        async fn find_player_display(&self, _: &str) -> Option<String> {
            None
        }
        async fn find_player_position(&self, _: &str) -> Option<String> {
            None
        }
        async fn find_player_counts_by_position(&self, _: &str) -> Vec<PositionCountDto> {
            vec![]
        }

        async fn list_alignable_players(
            &self,
            _: &str,
        ) -> Vec<crate::app::match_report::ports::AlignablePlayerDto> {
            Vec::new()
        }
    }

    // ── Fixtures ──────────────────────────────────────────────────────────

    fn published_state() -> MatchReportState {
        MatchReportState::Published(MatchReportPublished {
            home_inducement_spending: Default::default(),
            away_inducement_spending: Default::default(),
            id: MatchReportId::new(),
            space_id: SpaceId::new(),
            competition_id: CompetitionId::new(),
            season_id: SeasonId::new(),
            round_id: RoundId::new(),
            home_team_id: TeamId::new(),
            away_team_id: TeamId::new(),
            created_by: CoachId::new(),
            entry_mode: crate::app::match_report::domain::value_objects::EntryMode::SoloEntry,
            started_by: CoachId::new(),
            origin: MatchReportOrigin::Manual,
            pairing_id: None,
            home_fan_roll: None,
            away_fan_roll: None,
            home_dedicated_fans: DedicatedFans::default(),
            away_dedicated_fans: DedicatedFans::default(),
            home_inducements: None,
            away_inducements: None,
            home_inducements_recorded_by: None,
            away_inducements_recorded_by: None,
            fan_factor_recorded_by: Default::default(),
            star_engagements: vec![],
            home_temp_players: vec![],
            away_temp_players: vec![],
            home_actions: vec![],
            away_actions: vec![],
            drawn_mvps: vec![],
            version: 7,
            home_gain: MatchGain::try_new(10_000).unwrap(),
            away_gain: MatchGain::try_new(5_000).unwrap(),
            home_no_stalling_bonus: Default::default(),
            away_no_stalling_bonus: Default::default(),
            home_fan_mod: FanFactorMod::try_new(1).unwrap(),
            away_fan_mod: FanFactorMod::try_new(-1).unwrap(),
            summary_title: None,
            summary_body: None,
            published_by: CoachId::new(),
            published_at: chrono::Utc::now(),
            summary_paragraphs: Default::default(),
            post_match_recorded_by: Default::default(),
        })
    }

    fn command() -> UnpublishMatchReportCommand {
        UnpublishMatchReportCommand {
            match_report_id: MatchReportId::new(),
            unpublished_by: CoachId::new(),
        }
    }

    async fn run(
        state: Option<MatchReportState>,
        eligible: bool,
        spp_spent: bool,
    ) -> (Result<(), UnpublishMatchReportError>, FakeRepo) {
        let repo = FakeRepo::with(state);
        let bus = new_bus();
        let result = execute(
            command(),
            &repo,
            &FakeTeamData {
                in_improvement: eligible,
            },
            &FakePlayerData { spp_spent },
            &bus,
        )
        .await;
        (result, repo)
    }

    // ── Tests ─────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn rapport_introuvable_donne_not_found() {
        let (result, _) = run(None, true, false).await;
        assert!(matches!(result, Err(UnpublishMatchReportError::NotFound)));
    }

    #[tokio::test]
    async fn rapport_non_publie_donne_not_published() {
        let MatchReportState::Published(p) = published_state() else {
            unreachable!()
        };
        let (rtp, _) = p
            .unpublish(CoachId::new(), CorrectionEligibility::Eligible)
            .unwrap();
        let (result, _) = run(Some(MatchReportState::ReadyToPublish(rtp)), true, false).await;
        assert!(matches!(
            result,
            Err(UnpublishMatchReportError::NotPublished)
        ));
    }

    #[tokio::test]
    async fn spp_deja_depenses_donnent_not_eligible_avec_le_motif() {
        let (result, repo) = run(Some(published_state()), true, true).await;
        assert!(matches!(
            result,
            Err(UnpublishMatchReportError::NotEligible(
                CorrectionBlocker::SppAlreadySpent {
                    side: TeamSide::Home
                }
            ))
        ));
        assert!(
            repo.appended.lock().unwrap().is_empty(),
            "rien ne doit être appendé"
        );
    }

    /// Le cas des Crânes Sanglants : une équipe a publié un match depuis. La
    /// correction est refusée et rien n'est écrit — sinon le classement
    /// cumulatif compterait deux fois le match retiré.
    #[tokio::test]
    async fn a_later_published_match_gives_not_eligible() {
        let repo = FakeRepo {
            later_match_published: true,
            ..FakeRepo::with(Some(published_state()))
        };
        let result = execute(
            command(),
            &repo,
            &FakeTeamData {
                in_improvement: true,
            },
            &FakePlayerData { spp_spent: false },
            &new_bus(),
        )
        .await;
        assert!(matches!(
            result,
            Err(UnpublishMatchReportError::NotEligible(
                CorrectionBlocker::LaterMatchPublished {
                    side: TeamSide::Home
                }
            ))
        ));
        assert!(
            repo.appended.lock().unwrap().is_empty(),
            "rien ne doit être appendé"
        );
    }

    #[tokio::test]
    async fn phase_avancee_donne_not_eligible() {
        let (result, _) = run(Some(published_state()), false, false).await;
        assert!(matches!(
            result,
            Err(UnpublishMatchReportError::NotEligible(
                CorrectionBlocker::PhaseAdvanced {
                    side: TeamSide::Home
                }
            ))
        ));
    }

    /// **Le refus laisse une trace, et elle franchit le filtre** (carte 486).
    ///
    /// Le filtre est celui construit au démarrage, pas une chaîne recopiée : une
    /// ligne émise sous `debug`, ou sur une cible hors `kreek::`, passerait ce
    /// test sans jamais être écrite en production. C'est le piège que le
    /// CLAUDE.md décrit en tête de sa section observabilité, rencontré trois
    /// fois.
    #[tokio::test]
    async fn un_refus_d_eligibilite_est_journalise() {
        let (capture, _garde) = capture_sous_le_filtre_de_production();

        let (result, _) = run(Some(published_state()), false, false).await;

        assert!(matches!(
            result,
            Err(UnpublishMatchReportError::NotEligible(_))
        ));
        let lignes = capture.lignes();
        let refus: Vec<_> = lignes
            .iter()
            .filter(|l| l.contains("dépublication refusée"))
            .collect();
        assert_eq!(refus.len(), 1, "une ligne et une seule : {lignes:?}");
        assert!(
            refus[0].contains("PhaseAdvanced"),
            "le motif doit être nommé, sinon la ligne ne sert à rien : {refus:?}"
        );
    }

    /// Sans ce test, une ligne journalisée à tous les coups passerait le
    /// précédent — et le journal cesserait de distinguer quoi que ce soit.
    #[tokio::test]
    async fn une_depublication_reussie_ne_journalise_pas_de_refus() {
        let (capture, _garde) = capture_sous_le_filtre_de_production();

        let (result, _) = run(Some(published_state()), true, false).await;

        assert!(result.is_ok());
        let lignes = capture.lignes();
        assert!(
            !lignes.iter().any(|l| l.contains("dépublication refusée")),
            "un succès ne doit pas se journaliser comme un refus : {lignes:?}"
        );
    }

    #[tokio::test]
    async fn succes_appende_l_evenement_de_depublication() {
        let (result, repo) = run(Some(published_state()), true, false).await;
        assert!(result.is_ok());

        let appended = repo.appended.lock().unwrap();
        assert_eq!(appended.len(), 1);
        assert!(matches!(
            appended[0],
            MatchReportDomainEvent::MatchReportUnpublished { .. }
        ));
    }

    #[tokio::test]
    async fn succes_emet_sur_le_bus_interne() {
        let repo = FakeRepo::with(Some(published_state()));
        let bus = new_bus();
        let mut rx = bus.subscribe();

        execute(
            command(),
            &repo,
            &FakeTeamData {
                in_improvement: true,
            },
            &FakePlayerData { spp_spent: false },
            &bus,
        )
        .await
        .unwrap();

        let envelope = rx.try_recv().expect("un événement doit être publié");
        assert_eq!(envelope.event_type, "MatchReportUnpublished");
    }

    /// Carte 623 — l'event store refuse l'append : le use case le dit, et
    /// n'annonce rien sur le bus.
    #[tokio::test]
    async fn un_conflit_d_ecriture_est_relaye_sans_rien_emettre() {
        use crate::app::match_report::use_cases::test_doubles::ConflictingRepository;
        let repo = ConflictingRepository::holding(published_state());
        let bus = new_bus();
        let mut rx = bus.subscribe();

        let result = execute(
            command(),
            &repo,
            &FakeTeamData {
                in_improvement: true,
            },
            &FakePlayerData { spp_spent: false },
            &bus,
        )
        .await;

        assert!(matches!(result, Err(UnpublishMatchReportError::Conflict)));
        assert!(rx.try_recv().is_err(), "rien ne doit être émis");
    }
}
