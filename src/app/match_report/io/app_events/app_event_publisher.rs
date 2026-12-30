use crate::app::match_report::domain::events::MatchReportDomainEvent;
use crate::app::match_report::domain::match_report_pre_match::MatchReportPreMatch;
use crate::app::match_report::domain::match_report_published::MatchReportPublished;
use crate::app::match_report::domain::match_report_ready_to_publish::MatchReportReadyToPublish;
use crate::app::match_report::domain::match_report_repository_port::IMatchReportRepository;
use crate::app::match_report::domain::match_report_state::MatchReportState;
use crate::app::match_report::domain::value_objects::{
    ActionPlayer, InducementSpending, InjuryType, MatchAction, MatchActionType, SequelStat,
    TempPlayer, TempPlayerId, TempPlayerKind,
};
use crate::app::match_report::io::app_events::entry_facts;
use crate::app::match_report::ports::{
    ICoachDataPort, ICompetitionDataPort, IReferenceCatalogPort, ITeamDataPort,
};
use crate::app::shared_kernel::app_events::match_report_app_events::{
    ActionTypePayload, FieldedJourneyman, MatchActionPublishedPayload, MatchReportAppEvent,
    MatchReportPublishedPayload, MatchReportUnpublishedPayload, PlayerRefPayload,
    TempPlayerPayload,
};
use crate::app::shared_kernel::app_events::player_match_impact_app_events::{
    InjuryTypePayload, PlayerMatchContextPayload, PlayerMatchImpactAppEvent,
};
use crate::app::shared_kernel::bloodbowl::team::TeamId;
use crate::app::shared_kernel::identity::ids::{CoachId, EventId};
use crate::common::event_envelope::EventEnvelope;
use crate::common::services::event_bus::app_event_publication::publier;
use crate::common::services::event_bus::event_bus::EventBus;
use crate::common::services::event_bus::supervision::spawn_listener;
use std::sync::Arc;
use tracing::Instrument;

/// Ce que le publisher interroge pour compléter un app event : la projection
/// et l'agrégat, la compétition, les équipes, les coachs (carte 643 : pour
/// nommer l'auteur d'un fait de saisie) et le catalogue (pour nommer les coups
/// de pouce d'une sélection).
pub struct PublisherPorts {
    pub repo: Arc<dyn IMatchReportRepository>,
    pub competition_data: Arc<dyn ICompetitionDataPort>,
    pub team_data: Arc<dyn ITeamDataPort>,
    pub coach_data: Arc<dyn ICoachDataPort>,
    pub catalog: Arc<dyn IReferenceCatalogPort>,
}

/// Souscrit au bus interne du BC match_report, convertit les domain events pertinents
/// en app events, et les republie sur l'app event bus. Même pattern que
/// `competitions_app_event_publisher`.
pub fn match_report_app_event_publisher(
    event_bus: &EventBus,
    app_event_bus: EventBus,
    ports: PublisherPorts,
) {
    let mut rx = event_bus.subscribe();
    spawn_listener(module_path!(), async move {
        loop {
            match rx.recv().await {
                Ok(envelope) => {
                    handle_envelope(envelope, &app_event_bus, &ports).await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("match_report_app_event_publisher: lagged by {n}");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// Aiguille sur les seuls événements qui franchissent la frontière du BC.
async fn handle_envelope(
    envelope: crate::common::event_envelope::EventEnvelope,
    app_event_bus: &EventBus,
    ports: &PublisherPorts,
) {
    let Ok(event) = serde_json::from_value::<MatchReportDomainEvent>(envelope.payload.clone())
    else {
        return;
    };
    let match_report_id = envelope.emitter;
    let span = tracing::info_span!(
        "app_event_publication",
        domain_event = %envelope.event_type,
        cause = %envelope.event_id
    );
    aiguiller(event, &match_report_id, app_event_bus, ports)
        .instrument(span)
        .await;
}

/// Séparée de `handle_envelope` pour que le span enveloppe un futur entier
/// plutôt qu'une garde tenue au travers de plusieurs `await`.
pub(super) async fn aiguiller(
    event: MatchReportDomainEvent,
    match_report_id: &str,
    app_event_bus: &EventBus,
    ports: &PublisherPorts,
) {
    let (repo, competition_data, team_data) = (
        ports.repo.as_ref(),
        ports.competition_data.as_ref(),
        ports.team_data.as_ref(),
    );
    let to = entry_facts::Target {
        match_report_id,
        app_event_bus,
        ports,
    };
    match event {
        MatchReportDomainEvent::MatchReportPublished { .. } => {
            handle_published(
                match_report_id,
                app_event_bus,
                repo,
                competition_data,
                team_data,
            )
            .await
        }
        MatchReportDomainEvent::SelectionConfirmed { confirmed_by } => {
            handle_confirmed(match_report_id, confirmed_by, app_event_bus, ports).await
        }
        MatchReportDomainEvent::MatchReportUnpublished { .. } => {
            handle_unpublished(match_report_id, app_event_bus, repo).await
        }
        MatchReportDomainEvent::MatchReportCancelled {
            home_team_id,
            away_team_id,
            pairing_id,
            journeymen,
            ..
        } => handle_cancelled(
            match_report_id,
            home_team_id,
            away_team_id,
            pairing_id.clone(),
            journeymen.iter().map(|id| id.0.clone()).collect(),
            app_event_bus,
        ),
        MatchReportDomainEvent::TempPlayersInitialized { team_id, players } => {
            handle_journeymen_fielded(match_report_id, team_id, players, app_event_bus, repo).await
        }
        MatchReportDomainEvent::TempPlayersReset { team_id, withdrawn } => {
            handle_journeymen_withdrawn(match_report_id, team_id, withdrawn, app_event_bus, repo)
                .await
        }
        MatchReportDomainEvent::RoundReassigned { round_id } => {
            handle_round_reassigned(
                match_report_id,
                &round_id.to_string(),
                app_event_bus,
                repo,
                competition_data,
            )
            .await
        }
        // Les faits de saisie (carte 643) : ils s'annoncent, personne ne les
        // enregistre hors du BC.
        MatchReportDomainEvent::ActionRecorded {
            team_side,
            turn,
            action,
            player_display_name,
            recorded_by,
            ..
        } => {
            let fact = entry_facts::RecordedAction {
                team_side,
                turn,
                action,
                player_display_name,
                recorded_by,
            };
            entry_facts::publish_action_recorded(&to, fact).await
        }
        MatchReportDomainEvent::ActionDeleted {
            team_side,
            deleted_by,
            ..
        } => {
            entry_facts::publish_action_deleted(&to, team_side, deleted_by).await
        }
        MatchReportDomainEvent::InducementsRecorded {
            team_id,
            purchases,
            recorded_by,
        } => {
            let selection = entry_facts::RecordedSelection {
                team_id,
                purchases,
                recorded_by,
            };
            entry_facts::publish_inducements_recorded(&to, selection).await
        }
        // La trésorerie n'est débitée qu'à la publication, et le retrait des
        // journaliers passe par `TempPlayersReset` : l'annulation ne sort que
        // pour s'annoncer (carte 643).
        MatchReportDomainEvent::InducementsCancelled { cancelled_by } => {
            entry_facts::publish_inducements_cancelled(&to, cancelled_by).await
        }
        // Le fan factor d'un camp (carte 654) : il sort pour que la page de
        // l'autre coach le voie arriver.
        MatchReportDomainEvent::TeamFanFactorRecorded {
            team_side,
            recorded_by,
            ..
        } => entry_facts::publish_fan_factor_recorded(&to, team_side, recorded_by).await,
        // L'après-match d'un camp (carte 658) : il sort pour que la page de
        // l'autre coach le voie arriver.
        MatchReportDomainEvent::TeamPostMatchRecorded {
            team_side,
            recorded_by,
            ..
        } => entry_facts::publish_post_match_recorded(&to, team_side, recorded_by).await,
        // La validation d'un camp (carte 659-A) : elle sort pour que la page
        // de l'autre coach la voie arriver. La publication qui la suit, à la
        // seconde, sort par son propre bras.
        MatchReportDomainEvent::TeamSideValidated {
            team_side,
            validated_by,
        } => entry_facts::publish_side_validated(&to, team_side, validated_by).await,
        // Son retrait (carte 659-B) sort de même : la page de l'autre coach
        // relit l'agrégat.
        MatchReportDomainEvent::TeamSideValidationWithdrawn {
            team_side,
            withdrawn_by,
        } => entry_facts::publish_side_validation_withdrawn(&to, team_side, withdrawn_by).await,
        // Ce qui ne sort pas du BC, nommé un à un et sans joker (carte 631) :
        // un événement ajouté casse la compilation ici, et son auteur tranche
        // — il sort, ou il rejoint cette liste.
        MatchReportDomainEvent::MatchReportCreated { .. }
        | MatchReportDomainEvent::SelectionUpdated { .. }
        | MatchReportDomainEvent::EntryModeChosen { .. }
        | MatchReportDomainEvent::FanFactorRecorded { .. }
        | MatchReportDomainEvent::TeamValuesRecorded { .. }
        | MatchReportDomainEvent::StarPlayerEngaged { .. }
        // Le MVP tiré sort comme une action `Mvp` à la publication (carte
        // 638) ; sa notification est celle de l'`ActionRecorded` appendé avec
        // lui (carte 643, décision 10).
        | MatchReportDomainEvent::MvpDrawn { .. }
        | MatchReportDomainEvent::PostMatchRecorded { .. }
        // Le passage en `ReadyToPublish` (carte 658) : le signal est celui du
        // `TeamPostMatchRecorded` appendé avec lui.
        | MatchReportDomainEvent::PostMatchClosed => {}
    }
}

/// Le changement de journée ne sort que pour un rapport **publié** (carte
/// 557) : `ranking` et `players` n'ont rien enregistré d'un rapport qui ne
/// l'est pas, et n'auraient rien à déplacer.
///
/// Le libellé de la journée est résolu ici, une fois, pour les deux BCs aval :
/// c'est ce que `publish_player_impact_events` fait déjà à la publication.
async fn handle_round_reassigned(
    match_report_id: &str,
    round_id: &str,
    app_event_bus: &EventBus,
    repo: &dyn IMatchReportRepository,
    competition_data: &dyn ICompetitionDataPort,
) {
    let published = match repo.find_by_id(match_report_id).await {
        Ok(Some(MatchReportState::Published(p))) => p,
        Ok(Some(_)) => return,
        Ok(None) => return log_unexpected_state(match_report_id, "connu"),
        Err(e) => return log_reread_error(match_report_id, e),
    };
    let round_label = competition_data
        .find_round_context(&published.season_id.to_string(), round_id)
        .await
        .map(|c| c.round_name)
        .unwrap_or_default();

    publier(
        app_event_bus,
        MatchReportAppEvent::MatchReportRoundReassigned {
            event_id: EventId::new(),
            match_report_id: match_report_id.to_string(),
            season_id: published.season_id.to_string(),
            round_id: round_id.to_string(),
            round_label: round_label.clone(),
        }
        .to_enveloppe(),
    );
    for team_id in [&published.home_team_id, &published.away_team_id] {
        publier(
            app_event_bus,
            PlayerMatchImpactAppEvent::TeamMatchRelocated {
                team_id: team_id.to_string(),
                match_report_id: match_report_id.to_string(),
                round_id: round_id.to_string(),
                round_label: round_label.clone(),
            }
            .to_enveloppe(),
        );
    }
}

/// L'espace, que l'app event porte et que l'événement domaine ne connaît pas.
///
/// Lu sur l'agrégat plutôt qu'ajouté aux deux événements domaine : le rapport
/// le porte déjà, et l'y dupliquer imposerait un `serde(default)` de plus pour
/// les événements déjà écrits.
async fn space_du_rapport(
    repo: &dyn IMatchReportRepository,
    match_report_id: &str,
) -> Option<String> {
    match repo.find_by_id(match_report_id).await {
        Ok(Some(state)) => state.space_id().map(|s| s.to_string()),
        _ => {
            tracing::error!(
                "app_event_publisher: espace introuvable pour le rapport {match_report_id}"
            );
            None
        }
    }
}

/// Seuls les journaliers franchissent la frontière.
///
/// Une vedette et un mercenaire vivent le temps du rapport : ils n'ont pas de
/// joueur à créer dans `players`, et n'en auront jamais — ils ne se recrutent
/// pas.
async fn handle_journeymen_fielded(
    match_report_id: &str,
    team_id: TeamId,
    players: Vec<TempPlayer>,
    app_event_bus: &EventBus,
    repo: &dyn IMatchReportRepository,
) {
    let journaliers: Vec<FieldedJourneyman> = players
        .iter()
        .filter_map(|p| match &p.kind {
            TempPlayerKind::Journeyman { position_uid } => Some(FieldedJourneyman {
                player_id: p.id.0.clone(),
                roster_line_id: position_uid.clone(),
            }),
            _ => None,
        })
        .collect();
    if journaliers.is_empty() {
        return;
    }
    let Some(space_id) = space_du_rapport(repo, match_report_id).await else {
        return;
    };

    publier(
        app_event_bus,
        MatchReportAppEvent::JourneymenFielded {
            event_id: EventId::new(),
            match_report_id: match_report_id.to_string(),
            team_id: team_id.to_string(),
            space_id,
            players: journaliers,
        }
        .to_enveloppe(),
    );
}

async fn handle_journeymen_withdrawn(
    match_report_id: &str,
    team_id: TeamId,
    withdrawn: Vec<TempPlayerId>,
    app_event_bus: &EventBus,
    repo: &dyn IMatchReportRepository,
) {
    if withdrawn.is_empty() {
        return;
    }
    let Some(space_id) = space_du_rapport(repo, match_report_id).await else {
        return;
    };

    publier(
        app_event_bus,
        MatchReportAppEvent::JourneymenWithdrawn {
            event_id: EventId::new(),
            match_report_id: match_report_id.to_string(),
            team_id: team_id.to_string(),
            space_id,
            player_ids: withdrawn.into_iter().map(|id| id.0).collect(),
        }
        .to_enveloppe(),
    );
}

/// Contrairement aux deux autres, cet app event se construit depuis
/// l'événement lui-même : relire l'agrégat ne donnerait qu'un état `Cancelled`,
/// qui ne retient plus les équipes.
///
/// Les annulations persistées avant l'ajout des ids d'équipes ne portent aucun
/// verrou à défaire — elles venaient toutes d'un brouillon — donc rien à
/// publier.
fn handle_cancelled(
    match_report_id: &str,
    home_team_id: Option<TeamId>,
    away_team_id: Option<TeamId>,
    pairing_id: Option<String>,
    journeymen: Vec<String>,
    app_event_bus: &EventBus,
) {
    let (Some(home), Some(away)) = (home_team_id, away_team_id) else {
        tracing::debug!(
            "app_event_publisher: MatchReportCancelled sans équipes ({match_report_id}), \
             ancien format — aucun app event publié"
        );
        return;
    };

    publier(
        app_event_bus,
        MatchReportAppEvent::MatchReportCancelled {
            event_id: EventId::new(),
            match_report_id: match_report_id.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            pairing_id,
            journeymen,
        }
        .to_enveloppe(),
    );
}

async fn handle_published(
    match_report_id: &str,
    app_event_bus: &EventBus,
    repo: &dyn IMatchReportRepository,
    competition_data: &dyn ICompetitionDataPort,
    team_data: &dyn ITeamDataPort,
) {
    match repo.find_by_id(match_report_id).await {
        Ok(Some(MatchReportState::Published(p))) => {
            let payload = build_published_payload(&p);
            publier(
                app_event_bus,
                MatchReportAppEvent::MatchReportPublished(payload).to_enveloppe(),
            );
            publish_player_impact_events(&p, app_event_bus, competition_data, team_data).await;
        }
        Ok(_) => log_unexpected_state(match_report_id, "Published"),
        Err(e) => log_reread_error(match_report_id, e),
    }
}

/// La relecture attend ici `ReadyToPublish` et non `Published` : c'est l'état
/// dans lequel la dépublication vient de laisser le rapport. Exiger `Published`
/// ferait échouer toutes les compensations en silence, avec un simple `warn!`.
/// La sélection confirmée sort du BC (carte 352) : `teams` y pose le verrou de
/// saisie, `competitions` passe le match « en cours ». L'événement se construit
/// sur l'agrégat relu, qui garde tout en avant-match — comme pour la
/// publication — plutôt que d'alourdir un domain event persisté.
///
/// L'auteur vient de l'événement domaine et son nom d'`ICoachDataPort`
/// (carte 643) : c'est lui qui a démarré la saisie.
async fn handle_confirmed(
    match_report_id: &str,
    confirmed_by: CoachId,
    app_event_bus: &EventBus,
    ports: &PublisherPorts,
) {
    match ports.repo.find_by_id(match_report_id).await {
        Ok(Some(MatchReportState::PreMatch(pm))) => {
            let name = entry_facts::coach_name(ports.coach_data.as_ref(), &confirmed_by).await;
            let author = (confirmed_by, name);
            publier(
                app_event_bus,
                build_confirmed_event(match_report_id, &pm, author),
            );
        }
        Ok(_) => log_unexpected_state(match_report_id, "PreMatch"),
        Err(e) => log_reread_error(match_report_id, e),
    }
}

/// Le même contenu que les use cases publiaient eux-mêmes avant la carte 352,
/// plus l'auteur du démarrage et son nom (carte 643).
fn build_confirmed_event(
    match_report_id: &str,
    pm: &MatchReportPreMatch,
    (confirmed_by, confirmed_by_name): (CoachId, Option<String>),
) -> EventEnvelope {
    MatchReportAppEvent::MatchReportConfirmed {
        event_id: EventId::new(),
        match_report_id: match_report_id.to_string(),
        home_team_id: pm.home_team_id.to_string(),
        away_team_id: pm.away_team_id.to_string(),
        space_id: pm.space_id.to_string(),
        pairing_id: pm.pairing_id.clone(),
        season_id: pm.season_id.to_string(),
        round_id: pm.round_id.to_string(),
        competition_id: pm.competition_id.to_string(),
        confirmed_by: confirmed_by.to_string(),
        confirmed_by_name,
    }
    .to_enveloppe()
}

async fn handle_unpublished(
    match_report_id: &str,
    app_event_bus: &EventBus,
    repo: &dyn IMatchReportRepository,
) {
    match repo.find_by_id(match_report_id).await {
        Ok(Some(MatchReportState::ReadyToPublish(rtp))) => {
            for event in build_unpublished_events(&rtp) {
                publier(app_event_bus, event);
            }
        }
        Ok(_) => log_unexpected_state(match_report_id, "ReadyToPublish"),
        Err(e) => log_reread_error(match_report_id, e),
    }
}

/// Un état inattendu signifie qu'aucun app event ne partira : sans cette trace,
/// la compensation échouerait sans laisser d'indice.
fn log_unexpected_state(match_report_id: &str, expected: &str) {
    tracing::warn!(
        "match_report_app_event_publisher: {match_report_id} n'est pas en état {expected}"
    );
}

fn log_reread_error(match_report_id: &str, e: impl std::fmt::Display) {
    tracing::error!("match_report_app_event_publisher: find_by_id {match_report_id}: {e}");
}

// ── Player report events (impact sur les joueurs) ────────────────────────────────

async fn publish_player_impact_events(
    p: &MatchReportPublished,
    app_event_bus: &EventBus,
    competition_data: &dyn ICompetitionDataPort,
    team_data: &dyn ITeamDataPort,
) {
    let round_label = competition_data
        .find_round_context(&p.season_id.to_string(), &p.round_id.to_string())
        .await
        .map(|c| c.round_name)
        .unwrap_or_default();
    let home_team_name = team_data
        .find_team_info(&p.home_team_id.to_string())
        .await
        .map(|t| t.team_name)
        .unwrap_or_default();
    let away_team_name = team_data
        .find_team_info(&p.away_team_id.to_string())
        .await
        .map(|t| t.team_name)
        .unwrap_or_default();

    let home_ctx_base = ContextBase {
        match_report_id: p.id.to_string(),
        round_id: p.round_id.to_string(),
        round_label: round_label.clone(),
        opponent_team_id: p.away_team_id.to_string(),
        opponent_team_name: away_team_name,
    };
    let away_ctx_base = ContextBase {
        match_report_id: p.id.to_string(),
        round_id: p.round_id.to_string(),
        round_label,
        opponent_team_id: p.home_team_id.to_string(),
        opponent_team_name: home_team_name,
    };

    for event in build_player_impact_events(&p.home_actions, &home_ctx_base, &p.home_temp_players)
        .into_iter()
        .chain(build_player_impact_events(
            &p.away_actions,
            &away_ctx_base,
            &p.away_temp_players,
        ))
    {
        publier(app_event_bus, event.to_enveloppe());
    }

    let home_score = count_touchdowns(&p.home_actions);
    let away_score = count_touchdowns(&p.away_actions);

    publier(
        app_event_bus,
        PlayerMatchImpactAppEvent::TeamMatchConcluded {
            team_id: p.home_team_id.to_string(),
            match_report_id: home_ctx_base.match_report_id.clone(),
            round_id: home_ctx_base.round_id.clone(),
            round_label: home_ctx_base.round_label.clone(),
            opponent_team_id: home_ctx_base.opponent_team_id.clone(),
            opponent_team_name: home_ctx_base.opponent_team_name.clone(),
            team_score: home_score,
            opponent_score: away_score,
        }
        .to_enveloppe(),
    );
    publier(
        app_event_bus,
        PlayerMatchImpactAppEvent::TeamMatchConcluded {
            team_id: p.away_team_id.to_string(),
            match_report_id: away_ctx_base.match_report_id.clone(),
            round_id: away_ctx_base.round_id.clone(),
            round_label: away_ctx_base.round_label.clone(),
            opponent_team_id: away_ctx_base.opponent_team_id.clone(),
            opponent_team_name: away_ctx_base.opponent_team_name.clone(),
            team_score: away_score,
            opponent_score: home_score,
        }
        .to_enveloppe(),
    );
}

/// Contexte commun à un camp (home ou away) — tout sauf `player_id`, résolu une
/// seule fois par publication (pas par action).
struct ContextBase {
    match_report_id: String,
    round_id: String,
    round_label: String,
    opponent_team_id: String,
    opponent_team_name: String,
}

impl ContextBase {
    fn for_player(&self, player_id: &str) -> PlayerMatchContextPayload {
        PlayerMatchContextPayload {
            match_report_id: self.match_report_id.clone(),
            round_id: self.round_id.clone(),
            round_label: self.round_label.clone(),
            opponent_team_id: self.opponent_team_id.clone(),
            opponent_team_name: self.opponent_team_name.clone(),
            player_id: player_id.to_string(),
        }
    }
}

/// Les actions qui atteignent `players`, et celles qui restent au rapport.
///
/// **La règle a changé avec l'épic E15.** Elle excluait les trois sortes de
/// remplaçants — vedettes, mercenaires, journaliers — parce qu'aucun n'existait
/// dans `players`. Depuis la carte 455, **le journalier existe** : il naît à
/// l'ouverture du rapport, et son `TempPlayerId` **est** son `player_id`.
///
/// Le LRB l'exige (p. 3851) : un journalier gagne des SPP, et c'est ce qui rend
/// son embauche intéressante. Le laisser hors des impacts lui faisait marquer
/// deux touchdowns pour rien.
///
/// **Vedettes et mercenaires restent dehors** — eux n'existent nulle part
/// ailleurs que dans ce rapport, et n'y existeront jamais.
fn build_player_impact_events(
    actions: &[MatchAction],
    ctx_base: &ContextBase,
    temp_players: &[TempPlayer],
) -> Vec<PlayerMatchImpactAppEvent> {
    actions
        .iter()
        .filter_map(|a| {
            let player_id = joueur_reel(&a.player, temp_players)?;
            let context = ctx_base.for_player(&player_id);
            map_action_to_impact_event(&a.action, context)
        })
        .collect()
}

/// L'identifiant du joueur que cette action touche **dans `players`**, s'il y en
/// a un.
///
/// Un journalier est résolu par sa nature, pas par son identifiant : c'est
/// `TempPlayerKind` qui dit lequel des trois remplaçants on regarde. Un
/// journalier absent de la liste est ignoré — il ne peut venir que d'un rapport
/// dont la composition a été refaite, et son joueur a été retiré avec elle.
fn joueur_reel(player: &ActionPlayer, temp_players: &[TempPlayer]) -> Option<String> {
    match player {
        ActionPlayer::Regular(player_id) => Some(player_id.to_string()),
        ActionPlayer::Temp(temp_id) => {
            temp_players
                .iter()
                .find(|t| &t.id == temp_id)
                .and_then(|t| match t.kind {
                    TempPlayerKind::Journeyman { .. } => Some(t.id.0.clone()),
                    TempPlayerKind::StarPlayer { .. } | TempPlayerKind::Mercenary { .. } => None,
                })
        }
    }
}

fn map_action_to_impact_event(
    action: &MatchActionType,
    context: PlayerMatchContextPayload,
) -> Option<PlayerMatchImpactAppEvent> {
    Some(match action {
        MatchActionType::Touchdown => PlayerMatchImpactAppEvent::PlayerPerformedTouchdown(context),
        // BR2 — Passe et Lancer sont la même notion domaine
        MatchActionType::Passe | MatchActionType::Lancer => {
            PlayerMatchImpactAppEvent::PlayerPerformedPass(context)
        }
        MatchActionType::Interception => {
            PlayerMatchImpactAppEvent::PlayerPerformedInterception(context)
        }
        MatchActionType::Sortie => PlayerMatchImpactAppEvent::PlayerPerformedCasualty(context),
        MatchActionType::Mvp => PlayerMatchImpactAppEvent::PlayerPerformedMvp(context),
        MatchActionType::Agression => PlayerMatchImpactAppEvent::PlayerPerformedFoul(context),
        // Le publisher **recopie** ; il ne résout rien. L'uid de la compétence
        // est figé dans l'action depuis la saisie (carte 401), et le mot-clef
        // reste du côté de `match_report`, où le récapitulatif l'affiche.
        MatchActionType::Blesse {
            injury,
            hatred_skill_uid,
            ..
        } => PlayerMatchImpactAppEvent::PlayerInjured {
            context,
            injury_type: map_injury_type_payload(injury),
            hatred_skill_uid: hatred_skill_uid.clone(),
        },
    })
}

fn map_injury_type_payload(injury: &InjuryType) -> InjuryTypePayload {
    match injury {
        InjuryType::Commotion => InjuryTypePayload::Commotion,
        InjuryType::Amoche => InjuryTypePayload::Amoche,
        InjuryType::BlessureSerieuse => InjuryTypePayload::BlessureSerieuse,
        InjuryType::Sequel { stat } => InjuryTypePayload::Sequel {
            stat: map_sequel_stat(*stat).to_string(),
        },
        InjuryType::Mort => InjuryTypePayload::Mort,
    }
}

fn map_sequel_stat(stat: SequelStat) -> &'static str {
    match stat {
        SequelStat::MinusMa => "Ma",
        SequelStat::MinusSt => "St",
        SequelStat::MinusAg => "Ag",
        SequelStat::MinusPa => "Pa",
        SequelStat::MinusAv => "Av",
    }
}

// ── Compensation d'une dépublication ─────────────────────────────────────────

/// Les trois enveloppes à publier : le fait lui-même, puis un ordre de
/// compensation par équipe.
///
/// Un seul événement par équipe et non un par action : chaque agrégat joueur
/// porte son propre instantané de ce que le match lui a apporté. Fonction pure,
/// donc testable sans bus ni repository.
fn build_unpublished_events(rtp: &MatchReportReadyToPublish) -> Vec<EventEnvelope> {
    let match_report_id = rtp.id.to_string();
    let home_team_id = rtp.home_team_id.to_string();
    let away_team_id = rtp.away_team_id.to_string();

    let mut events = vec![
        MatchReportAppEvent::MatchReportUnpublished(build_unpublished_payload(rtp)).to_enveloppe(),
    ];

    for team_id in [home_team_id, away_team_id] {
        events.push(
            PlayerMatchImpactAppEvent::TeamMatchImpactReverted {
                team_id,
                match_report_id: match_report_id.clone(),
            }
            .to_enveloppe(),
        );
    }
    events
}

fn build_unpublished_payload(rtp: &MatchReportReadyToPublish) -> MatchReportUnpublishedPayload {
    MatchReportUnpublishedPayload {
        match_report_id: rtp.id.to_string(),
        space_id: rtp.space_id.to_string(),
        competition_id: rtp.competition_id.to_string(),
        season_id: rtp.season_id.to_string(),
        round_id: rtp.round_id.to_string(),
        pairing_id: rtp.pairing_id.clone(),
        home_team_id: rtp.home_team_id.to_string(),
        away_team_id: rtp.away_team_id.to_string(),
        unpublished_at: chrono::Utc::now(),
    }
}

/// Public pour la migration `m009` : la reconstruction du classement repart du
/// payload que le listener a reçu, et non d'une seconde traduction du rapport.
pub fn build_published_payload(p: &MatchReportPublished) -> MatchReportPublishedPayload {
    MatchReportPublishedPayload {
        match_report_id: p.id.to_string(),
        space_id: p.space_id.to_string(),
        competition_id: p.competition_id.to_string(),
        season_id: p.season_id.to_string(),
        round_id: p.round_id.to_string(),
        pairing_id: p.pairing_id.clone(),
        published_at: p.published_at,
        home_team_id: p.home_team_id.to_string(),
        away_team_id: p.away_team_id.to_string(),
        home_score: count_touchdowns(&p.home_actions),
        away_score: count_touchdowns(&p.away_actions),
        // Le total, bonus compris (carte 481) : `teams` crédite ce qu'on lui
        // dit, il n'a pas à connaître la règle du bonus.
        home_gain_kpo: p.total_home_gain_kpo(),
        away_gain_kpo: p.total_away_gain_kpo(),
        home_inducement_spending_kpo: p.home_inducement_spending.into_inner(),
        away_inducement_spending_kpo: p.away_inducement_spending.into_inner(),
        home_fan_mod: p.home_fan_mod.into_inner(),
        away_fan_mod: p.away_fan_mod.into_inner(),
        home_actions: build_action_payloads(&p.home_actions, &p.home_temp_players),
        away_actions: build_action_payloads(&p.away_actions, &p.away_temp_players),
        home_temp_players: p
            .home_temp_players
            .iter()
            .map(build_temp_player_payload)
            .collect(),
        away_temp_players: p
            .away_temp_players
            .iter()
            .map(build_temp_player_payload)
            .collect(),
    }
}

fn count_touchdowns(actions: &[MatchAction]) -> u8 {
    actions
        .iter()
        .filter(|a| matches!(a.action, MatchActionType::Touchdown))
        .count() as u8
}

fn build_action_payloads(
    actions: &[MatchAction],
    temp_players: &[TempPlayer],
) -> Vec<MatchActionPublishedPayload> {
    actions
        .iter()
        .map(|a| MatchActionPublishedPayload {
            turn: a.turn.value(),
            player: build_player_ref(&a.player, temp_players),
            action: build_action_type(&a.action),
        })
        .collect()
}

fn build_player_ref(player: &ActionPlayer, temp_players: &[TempPlayer]) -> PlayerRefPayload {
    match player {
        ActionPlayer::Regular(player_id) => PlayerRefPayload::Regular {
            player_id: player_id.to_string(),
        },
        ActionPlayer::Temp(temp_id) => temp_players
            .iter()
            .find(|t| &t.id == temp_id)
            .map(|t| match &t.kind {
                TempPlayerKind::StarPlayer { ref_uid, .. } => PlayerRefPayload::Star {
                    ref_uid: ref_uid.clone(),
                    display_name: t.display_name.clone().unwrap_or_default(),
                },
                TempPlayerKind::Mercenary { .. } => PlayerRefPayload::Mercenary,
                TempPlayerKind::Journeyman { .. } => PlayerRefPayload::Journeyman,
            })
            .unwrap_or(PlayerRefPayload::Journeyman),
    }
}

pub(super) fn build_action_type(action: &MatchActionType) -> ActionTypePayload {
    match action {
        MatchActionType::Touchdown => ActionTypePayload::Touchdown,
        MatchActionType::Passe => ActionTypePayload::Passe,
        MatchActionType::Interception => ActionTypePayload::Interception,
        MatchActionType::Agression => ActionTypePayload::Agression,
        MatchActionType::Lancer => ActionTypePayload::Lancer,
        MatchActionType::Sortie => ActionTypePayload::Sortie,
        MatchActionType::Mvp => ActionTypePayload::Mvp,
        MatchActionType::Blesse { injury, .. } => ActionTypePayload::Blesse {
            injury: injury_label(injury),
        },
    }
}

fn injury_label(injury: &InjuryType) -> String {
    match injury {
        InjuryType::Commotion => "Commotion".to_string(),
        InjuryType::Amoche => "Amoche".to_string(),
        InjuryType::BlessureSerieuse => "BlessureSerieuse".to_string(),
        InjuryType::Sequel { .. } => "Sequel".to_string(),
        InjuryType::Mort => "Mort".to_string(),
    }
}

fn build_temp_player_payload(t: &TempPlayer) -> TempPlayerPayload {
    let kind = match &t.kind {
        TempPlayerKind::StarPlayer { .. } => "StarPlayer",
        TempPlayerKind::Mercenary { .. } => "Mercenary",
        TempPlayerKind::Journeyman { .. } => "Journeyman",
    };
    TempPlayerPayload {
        id: t.id.0.clone(),
        kind: kind.to_string(),
        display_name: t.display_name.clone(),
    }
}

#[cfg(test)]
mod unpublished_events_tests {
    use super::*;
    use crate::app::match_report::domain::value_objects::{
        ActionId, DedicatedFans, FanFactorMod, MatchGain, MatchReportOrigin, TurnNumber,
    };
    use crate::app::shared_kernel::bloodbowl::ids::{
        CompetitionId, MatchReportId, PlayerId, RoundId, SeasonId,
    };
    use crate::app::shared_kernel::bloodbowl::team::TeamId;
    use crate::app::shared_kernel::identity::ids::{CoachId, SpaceId};

    /// Une action quelconque, pour vérifier qu'elle **ne** se retrouve **pas**
    /// dans le payload de compensation.
    fn une_action() -> MatchAction {
        MatchAction {
            id: ActionId("a1".into()),
            turn: TurnNumber::try_new(1).unwrap(),
            player: ActionPlayer::Regular(PlayerId::new()),
            action: MatchActionType::Touchdown,
            player_display_name: "Tyrandel".into(),
            player_position: "Frappeur".into(),
        }
    }

    fn rtp() -> MatchReportReadyToPublish {
        MatchReportReadyToPublish {
            id: MatchReportId::new(),
            home_inducement_spending: InducementSpending::default(),
            away_inducement_spending: InducementSpending::default(),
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
            pairing_id: Some("pairing-1".to_string()),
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
            home_actions: vec![une_action()],
            away_actions: vec![],
            drawn_mvps: vec![],
            version: 8,
            home_gain: MatchGain::try_new(10_000).unwrap(),
            away_gain: MatchGain::try_new(5_000).unwrap(),
            home_no_stalling_bonus: Default::default(),
            away_no_stalling_bonus: Default::default(),
            home_fan_mod: FanFactorMod::try_new(1).unwrap(),
            away_fan_mod: FanFactorMod::try_new(-1).unwrap(),
            summary_title: None,
            summary_body: None,
            was_published_before: true,
            unpublished_by: None,
            summary_paragraphs: Default::default(),
            post_match_recorded_by: Default::default(),
            validated_by: Default::default(),
        }
    }

    /// `teams` crédite ce que l'app event lui dit : le total, bonus compris
    /// (carte 481), et non la base saisie.
    #[test]
    fn the_app_event_carries_the_total_not_the_base() {
        use crate::app::match_report::domain::value_objects::NoStallingBonus;
        let mut rtp = rtp();
        rtp.away_no_stalling_bonus = NoStallingBonus::new(true);
        let (published, _) = rtp.publish(CoachId::new());
        let payload = build_published_payload(&published);
        assert_eq!(payload.home_gain_kpo, rtp.home_gain.into_inner());
        assert_eq!(payload.away_gain_kpo, rtp.away_gain.into_inner() + 10);
    }

    #[test]
    fn trois_evenements_sont_produits_un_fait_et_deux_compensations() {
        let events = build_unpublished_events(&rtp());
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].event_type, "MatchReportUnpublished");
        assert_eq!(events[1].event_type, "TeamMatchImpactReverted");
        assert_eq!(events[2].event_type, "TeamMatchImpactReverted");
    }

    /// Les deux compensations visent bien les deux équipes distinctes, dans
    /// l'ordre home puis away — jamais deux fois la même.
    fn team_id_of(envelope: &EventEnvelope) -> String {
        envelope.payload["TeamMatchImpactReverted"]["team_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn une_compensation_par_equipe_sans_croisement() {
        let rtp = rtp();
        let events = build_unpublished_events(&rtp);

        assert_eq!(team_id_of(&events[1]), rtp.home_team_id.to_string());
        assert_eq!(team_id_of(&events[2]), rtp.away_team_id.to_string());
    }

    #[test]
    fn le_payload_porte_les_identifiants_du_rapport() {
        let rtp = rtp();
        let payload = build_unpublished_payload(&rtp);

        assert_eq!(payload.match_report_id, rtp.id.to_string());
        assert_eq!(payload.competition_id, rtp.competition_id.to_string());
        assert_eq!(payload.season_id, rtp.season_id.to_string());
        assert_eq!(payload.round_id, rtp.round_id.to_string());
        assert_eq!(payload.pairing_id, Some("pairing-1".to_string()));
        assert_eq!(payload.home_team_id, rtp.home_team_id.to_string());
        assert_eq!(payload.away_team_id, rtp.away_team_id.to_string());
    }

    /// Le rapport porte une action, mais le payload de compensation n'en
    /// transporte aucune : chaque BC défait ce qu'il a enregistré lui-même.
    #[test]
    fn le_payload_ne_transporte_aucune_action() {
        let events = build_unpublished_events(&rtp());
        let payload = &events[0].payload["MatchReportUnpublished"];

        assert!(payload.get("home_actions").is_none());
        assert!(payload.get("away_actions").is_none());
        assert!(payload.get("home_score").is_none());
    }
}

#[cfg(test)]
mod player_impact_tests {
    use super::*;
    use crate::app::match_report::domain::value_objects::{ActionId, TempPlayerId, TurnNumber};
    use crate::app::shared_kernel::bloodbowl::ids::PlayerId as SharedPlayerId;

    fn ctx_base() -> ContextBase {
        ContextBase {
            match_report_id: "mr1".into(),
            round_id: "r1".into(),
            round_label: "Journée 5".into(),
            opponent_team_id: "opponent".into(),
            opponent_team_name: "Bone Crushers".into(),
        }
    }

    fn regular_action(action: MatchActionType) -> MatchAction {
        MatchAction {
            id: ActionId("a1".into()),
            turn: TurnNumber::try_new(1).unwrap(),
            player: ActionPlayer::Regular(SharedPlayerId::new()),
            action,
            player_display_name: "Tyrandel".into(),
            player_position: "Frappeur".into(),
        }
    }

    /// Les deux remplaçants que `temp_action` peut désigner — même identifiant,
    /// natures opposées. C'est `TempPlayerKind` qui décide, pas l'identifiant.
    fn vedette() -> TempPlayer {
        TempPlayer {
            id: TempPlayerId("star1".into()),
            team_id: crate::app::shared_kernel::bloodbowl::team::TeamId::new(),
            kind: TempPlayerKind::StarPlayer {
                ref_uid: "GRIFF".into(),
                position_uid: "STAR".into(),
            },
            display_name: Some("Griff Oberwald".into()),
        }
    }

    fn journalier() -> TempPlayer {
        TempPlayer {
            id: TempPlayerId("star1".into()),
            team_id: crate::app::shared_kernel::bloodbowl::team::TeamId::new(),
            kind: TempPlayerKind::Journeyman {
                position_uid: "LINEMAN".into(),
            },
            display_name: None,
        }
    }

    fn temp_action(action: MatchActionType) -> MatchAction {
        MatchAction {
            id: ActionId("a2".into()),
            turn: TurnNumber::try_new(1).unwrap(),
            player: ActionPlayer::Temp(TempPlayerId("star1".into())),
            action,
            player_display_name: "Griff Oberwald".into(),
            player_position: "Star".into(),
        }
    }

    #[test]
    fn regular_touchdown_maps_to_player_performed_touchdown() {
        let events = build_player_impact_events(
            &[regular_action(MatchActionType::Touchdown)],
            &ctx_base(),
            &[],
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            PlayerMatchImpactAppEvent::PlayerPerformedTouchdown(_)
        ));
    }

    #[test]
    fn passe_and_lancer_both_map_to_player_performed_pass() {
        let events = build_player_impact_events(
            &[
                regular_action(MatchActionType::Passe),
                regular_action(MatchActionType::Lancer),
            ],
            &ctx_base(),
            &[],
        );
        assert_eq!(events.len(), 2);
        assert!(events
            .iter()
            .all(|e| matches!(e, PlayerMatchImpactAppEvent::PlayerPerformedPass(_))));
    }

    #[test]
    fn agression_maps_to_foul_without_spp_bearing_variant() {
        let events = build_player_impact_events(
            &[regular_action(MatchActionType::Agression)],
            &ctx_base(),
            &[],
        );
        assert!(matches!(
            events[0],
            PlayerMatchImpactAppEvent::PlayerPerformedFoul(_)
        ));
    }

    // ── Haine (carte 403) ────────────────────────────────────────────────────

    fn blessure_avec_haine() -> MatchActionType {
        MatchActionType::Blesse {
            injury: InjuryType::Amoche,
            hatred: Some(
                crate::app::match_report::domain::value_objects::HatredKeyword::try_new("DWARF")
                    .unwrap(),
            ),
            hatred_skill_uid: Some("HAINE_DWARF".to_string()),
        }
    }

    /// Le publisher recopie l'uid de la compétence, il ne le fabrique pas :
    /// aucune convention de nommage nulle part.
    #[test]
    fn le_publisher_recopie_l_uid_de_la_competence() {
        let events =
            build_player_impact_events(&[regular_action(blessure_avec_haine())], &ctx_base(), &[]);
        match &events[..] {
            [PlayerMatchImpactAppEvent::PlayerInjured {
                hatred_skill_uid, ..
            }] => assert_eq!(hatred_skill_uid.as_deref(), Some("HAINE_DWARF")),
            autre => panic!("attendu une blessure avec Haine, obtenu {autre:?}"),
        }
    }

    /// La vedette, elle, reste dans le rapport : elle n'existe pas dans
    /// `players` et n'y existera jamais.
    ///
    /// **Ce test disait l'inverse jusqu'à la carte 502**, journalier compris —
    /// « ce test est là pour qu'on ne le défasse pas sans s'en apercevoir ».
    /// Il était juste tant qu'aucun remplaçant n'existait dans `players` ;
    /// l'épic E15 a fait du journalier un joueur, et cette assertion est
    /// devenue le bug : ses touchdowns ne lui rapportaient rien.
    ///
    /// Il est **retourné, pas supprimé** : la distinction vedette/journalier
    /// est ce qui compte désormais, et c'est lui qui la garde.
    #[test]
    fn la_haine_d_une_vedette_ne_produit_aucun_app_event() {
        let events = build_player_impact_events(
            &[temp_action(blessure_avec_haine())],
            &ctx_base(),
            &[vedette()],
        );
        assert!(
            events.is_empty(),
            "une vedette ne doit produire aucun impact : {events:?}"
        );
    }

    /// Le journalier, lui, gagne ses SPP — le LRB l'exige (p. 3851), et c'est
    /// ce qui rend son embauche intéressante.
    #[test]
    fn une_action_de_journalier_produit_un_impact() {
        let events = build_player_impact_events(
            &[temp_action(MatchActionType::Touchdown)],
            &ctx_base(),
            &[journalier()],
        );
        assert_eq!(events.len(), 1, "son touchdown doit l'atteindre");
        assert!(matches!(
            events[0],
            PlayerMatchImpactAppEvent::PlayerPerformedTouchdown(_)
        ));
    }

    /// Sa Haine l'atteint aussi : il est un joueur comme un autre.
    #[test]
    fn la_haine_d_un_journalier_atteint_players() {
        let events = build_player_impact_events(
            &[temp_action(blessure_avec_haine())],
            &ctx_base(),
            &[journalier()],
        );
        assert_eq!(events.len(), 1);
    }

    /// Un journalier absent de la liste des remplaçants est ignoré : il ne peut
    /// venir que d'un rapport dont la composition a été refaite, et son joueur
    /// a été retiré avec elle.
    #[test]
    fn un_remplacant_inconnu_ne_produit_aucun_impact() {
        let events = build_player_impact_events(
            &[temp_action(MatchActionType::Touchdown)],
            &ctx_base(),
            &[],
        );
        assert!(events.is_empty());
    }

    /// Une blessure sans Haine se comporte exactement comme avant la carte.
    #[test]
    fn une_blessure_sans_haine_ne_porte_pas_d_uid() {
        let action = MatchActionType::Blesse {
            injury: InjuryType::Amoche,
            hatred: None,
            hatred_skill_uid: None,
        };
        let events = build_player_impact_events(&[regular_action(action)], &ctx_base(), &[]);
        match &events[..] {
            [PlayerMatchImpactAppEvent::PlayerInjured {
                hatred_skill_uid, ..
            }] => assert!(hatred_skill_uid.is_none()),
            autre => panic!("attendu une blessure sans Haine, obtenu {autre:?}"),
        }
    }

    #[test]
    fn blesse_sequel_maps_to_player_injured_with_structured_stat() {
        let events = build_player_impact_events(
            &[regular_action(MatchActionType::Blesse {
                injury: InjuryType::Sequel {
                    stat: SequelStat::MinusAg,
                },
                hatred: None,
                hatred_skill_uid: None,
            })],
            &ctx_base(),
            &[],
        );
        match &events[0] {
            PlayerMatchImpactAppEvent::PlayerInjured { injury_type, .. } => {
                assert!(matches!(injury_type, InjuryTypePayload::Sequel { stat } if stat == "Ag"));
            }
            other => panic!("expected PlayerInjured, got {other:?}"),
        }
    }

    /// Vedettes et mercenaires restent exclus — ils n'existent nulle part
    /// ailleurs que dans ce rapport.
    ///
    /// **Le journalier ne l'est plus** depuis la carte 502 : il est un joueur,
    /// et ses actions lui reviennent. C'est `une_action_de_journalier_produit_un_impact`
    /// qui tient l'autre moitié de la règle.
    #[test]
    fn les_actions_d_une_vedette_sont_exclues() {
        let events = build_player_impact_events(
            &[temp_action(MatchActionType::Touchdown)],
            &ctx_base(),
            &[vedette()],
        );
        assert!(events.is_empty());
    }
}

#[cfg(test)]
mod confirmed_event_tests {
    use super::*;
    use crate::app::match_report::use_cases::test_doubles::pre_match;
    use crate::app::shared_kernel::app_events::match_report_app_events::MatchReportAppEvent;

    /// Ce que les use cases publiaient eux-mêmes avant la carte 352 : les mêmes
    /// champs, lus sur l'avant-match relu.
    #[test]
    fn the_confirmed_event_carries_what_teams_and_competitions_read() {
        let pm = pre_match();
        let starter = CoachId::new();

        let envelope = build_confirmed_event("mr-1", &pm, (starter, Some("Morgane".into())));

        let event: MatchReportAppEvent = serde_json::from_value(envelope.payload).unwrap();
        let MatchReportAppEvent::MatchReportConfirmed {
            match_report_id,
            home_team_id,
            away_team_id,
            space_id,
            pairing_id,
            season_id,
            round_id,
            competition_id,
            confirmed_by,
            confirmed_by_name,
            ..
        } = event
        else {
            panic!("MatchReportConfirmed attendu");
        };
        assert_eq!(confirmed_by, starter.to_string());
        assert_eq!(confirmed_by_name.as_deref(), Some("Morgane"));
        assert_eq!(match_report_id, "mr-1");
        assert_eq!(home_team_id, pm.home_team_id.to_string());
        assert_eq!(away_team_id, pm.away_team_id.to_string());
        assert_eq!(space_id, pm.space_id.to_string());
        assert_eq!(pairing_id, pm.pairing_id);
        assert_eq!(season_id, pm.season_id.to_string());
        assert_eq!(round_id, pm.round_id.to_string());
        assert_eq!(competition_id, pm.competition_id.to_string());
    }
}
