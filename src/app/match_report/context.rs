use crate::app::match_report::domain::match_report_repository_port::IMatchReportRepository;
use crate::app::match_report::domain::season_stats_repository_port::ISeasonStatsRepository;
use crate::app::match_report::io::app_events::{
    app_event_publisher, pairing_created_listener, pairing_deleted_listener, pairing_moved_listener,
};
use crate::app::match_report::io::repository::match_report_repository::MatchReportRepository;
use crate::app::match_report::ports::{
    ICoachDataPort, ICompetitionDataPort, IKeywordCatalogPort, IPlayerDataPort,
    IReferenceCatalogPort, ISppCalculatorPort, ITeamDataPort,
};
use crate::app::shared_kernel::bloodbowl::admin_access::IAdminAccessPort;
use crate::common::services::event_bus::event_bus::EventBus;
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct MatchReportContext {
    pub match_report_repo: Arc<dyn IMatchReportRepository>,
    /// Les statistiques de saison (carte 474) : un port à part, servi par le
    /// même dépôt.
    pub season_stats_repo: Arc<dyn ISeasonStatsRepository>,
    pub competition_data: Arc<dyn ICompetitionDataPort>,
    pub team_data: Arc<dyn ITeamDataPort>,
    pub player_data: Arc<dyn IPlayerDataPort>,
    pub coach_data: Arc<dyn ICoachDataPort>,
    /// Qui est admin — le service commun à tout kreek (carte 570).
    pub admin_access: Arc<dyn IAdminAccessPort>,
    pub spp_calculator: Arc<dyn ISppCalculatorPort>,
    pub keyword_catalog: Arc<dyn IKeywordCatalogPort>,
    /// Le catalogue pour l'impression (épic E16) : libellés, star players,
    /// barème SPP, rappels du corpus.
    pub reference_catalog: Arc<dyn IReferenceCatalogPort>,
    pub event_bus: EventBus,
}

/// `coach_data` et `catalog` servent au publisher à nommer l'auteur d'un fait
/// de saisie et les coups de pouce d'une sélection (carte 643).
pub fn init_listeners(
    event_bus: &EventBus,
    app_event_bus: &EventBus,
    pool: PgPool,
    competition_data: Arc<dyn ICompetitionDataPort>,
    team_data: Arc<dyn ITeamDataPort>,
    coach_data: Arc<dyn ICoachDataPort>,
    catalog: Arc<dyn IReferenceCatalogPort>,
) {
    let repo = Arc::new(MatchReportRepository::new(pool));
    pairing_created_listener::init(app_event_bus, event_bus, repo.clone());
    pairing_deleted_listener::init(app_event_bus, event_bus, repo.clone());
    pairing_moved_listener::init(app_event_bus, event_bus, repo.clone());
    let ports = app_event_publisher::PublisherPorts {
        repo,
        competition_data,
        team_data,
        coach_data,
        catalog,
    };
    app_event_publisher::match_report_app_event_publisher(event_bus, app_event_bus.clone(), ports);
}

impl MatchReportContext {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool: &PgPool,
        competition_data: Arc<dyn ICompetitionDataPort>,
        team_data: Arc<dyn ITeamDataPort>,
        player_data: Arc<dyn IPlayerDataPort>,
        coach_data: Arc<dyn ICoachDataPort>,
        admin_access: Arc<dyn IAdminAccessPort>,
        spp_calculator: Arc<dyn ISppCalculatorPort>,
        keyword_catalog: Arc<dyn IKeywordCatalogPort>,
        reference_catalog: Arc<dyn IReferenceCatalogPort>,
        event_bus: EventBus,
    ) -> Self {
        Self {
            match_report_repo: Arc::new(MatchReportRepository::new(pool.clone())),
            season_stats_repo: Arc::new(MatchReportRepository::new(pool.clone())),
            competition_data,
            team_data,
            player_data,
            coach_data,
            admin_access,
            spp_calculator,
            keyword_catalog,
            reference_catalog,
            event_bus,
        }
    }
}
