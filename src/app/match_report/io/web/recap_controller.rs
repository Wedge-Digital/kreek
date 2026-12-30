use crate::app::auth::auth_backend::AuthSession;
use crate::app::auth::domain::user::User;
use crate::app::match_report::domain::match_report_published::MatchReportPublished;
use crate::app::match_report::domain::match_report_ready_to_publish::MatchReportReadyToPublish;
use crate::app::match_report::domain::match_report_state::MatchReportState;
use crate::app::match_report::domain::team_post_match::SummaryParagraphs;
use crate::app::match_report::domain::value_objects::MatchAction;
use crate::app::match_report::domain::value_objects::NoStallingBonus;
use crate::app::match_report::domain::value_objects::{CorrectionBlocker, CorrectionEligibility};
use crate::app::match_report::domain::value_objects::{EntryMode, SideAuthors, TeamSide};
use crate::app::match_report::io::web::builders::{
    build_correction_zone, build_performance_rows, build_published_by, build_round_context_vm,
    build_team_banner, build_unpublished_by, AdminBarVm, CorrectionZoneVm, PerformanceRowVm,
    RoundContextVm, TeamBannerVm,
};
use crate::app::match_report::io::web::mvp_step_controller::parse_side;
use crate::app::match_report::io::web::view_models::{
    GainsFanVm, HalfTimelineVm, InjuryRowVm, MatchResultVm, MvpRowVm, SummaryParagraphVm,
    UnpublishedBannerVm, ValidationFacts, ValidationPanelVm,
};
use crate::app::match_report::io::web::write_conflict::{
    conflict_response, domain_refusal_response,
};
use crate::app::match_report::ports::ICoachDataPort;
use crate::app::match_report::ports::ITeamDataPort;
use crate::app::match_report::ports::TeamInfoDto;
use crate::app::match_report::use_cases::correction_eligibility_service;
use crate::app::match_report::use_cases::match_report_access_service::{
    can_write_report, est_administrateur, load_entry_scope, may_read_recap, side_to_validate,
    side_to_withdraw, sides_validatable_by, AccesRapportDeps, EntryScope, PorteeRapport,
};
use crate::app::match_report::use_cases::publish_match_report_use_case::{
    self, PublishMatchReportCommand, PublishMatchReportError,
};
use crate::app::match_report::use_cases::unpublish_match_report_use_case::{
    self, UnpublishMatchReportCommand, UnpublishMatchReportError,
};
use crate::app::match_report::use_cases::validate_team_side_use_case::{
    self, ValidateTeamSideCommand, ValidateTeamSideError, ValidationStage,
};
use crate::app::match_report::use_cases::withdraw_team_side_validation_use_case::{
    self, WithdrawTeamSideValidationCommand, WithdrawTeamSideValidationError,
};
use crate::app::routes::AppRoutes;
use crate::app::shared_kernel::bloodbowl::ids::MatchReportId;
use crate::app::shared_kernel::bloodbowl::team::TeamId;
use crate::app::shared_kernel::identity::ids::CoachId;
use crate::state::AppState;
use askama::Template;
use axum::extract::rejection::FormRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::Form;
use serde::Deserialize;

// ── Template ─────────────────────────────────────────────────────────────────

#[derive(Template)]
#[template(path = "recap.html")]
pub struct RecapTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub match_report_id: String,
    pub is_published: bool,
    /// Publier et revenir à l'étape 5 : pour qui peut écrire (carte 634). Le
    /// droit vient du service d'accès, jamais du gabarit.
    pub can_write: bool,
    pub round_context: Option<RoundContextVm>,
    pub published_by: Option<String>,
    pub home_banner: TeamBannerVm,
    pub away_banner: TeamBannerVm,
    pub result: MatchResultVm,
    /// Le paragraphe de chaque camp, en « Chacun son équipe » (carte 658).
    pub summary_paragraphs: Vec<SummaryParagraphVm>,
    /// La validation de chaque camp, en « Chacun son équipe » non publié
    /// (carte 659-A). `None` en « Je saisis tout » : le récapitulatif y reste
    /// celui d'avant.
    pub validation: Option<ValidationPanelVm>,
    pub gains_fan: GainsFanVm,
    pub timeline_halves: Vec<HalfTimelineVm>,
    pub mvps: Vec<MvpRowVm>,
    pub injuries: Vec<InjuryRowVm>,
    pub performances: Vec<PerformanceRowVm>,
    pub admin_bar: Option<AdminBarVm>,
    /// Le bandeau d'un rapport en cours de correction ; en « Chacun son
    /// équipe », il nomme qui l'a dépublié (carte 660).
    pub unpublished_banner: Option<UnpublishedBannerVm>,
    pub publish_url: String,
    /// Le retrait d'une validation, en « Chacun son équipe » (carte 659-B).
    pub withdraw_validation_url: String,
    /// Le bloc des validations, rechargé en direct (carte 659-C).
    pub validation_widget_url: String,
    pub back_to_step5_url: String,
    pub competition_url: String,
    pub home_team_detail_url: String,
}

impl IntoResponse for RecapTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

/// Vue neutre sur les champs communs à ReadyToPublish et Published — évite de dupliquer
/// la composition de VMs pour les deux états (Published = ReadyToPublish + published_*).
struct RecapSource<'a> {
    home_team_id: String,
    away_team_id: String,
    competition_id: String,
    season_id: String,
    round_id: String,
    /// `None` sur les rapports d'avant la carte 552, qui naissaient sans
    /// appariement : pas de déplacement possible, la barre le tait.
    pairing_id: Option<String>,
    /// Celui qui a publié (carte 624) — et non `created_by`, qui vaut
    /// l'identifiant de la compétition pour tout brouillon issu du calendrier.
    /// `None` tant que le rapport n'est pas publié.
    published_by: Option<String>,
    home_actions: &'a [MatchAction],
    away_actions: &'a [MatchAction],
    /// Le total, bonus compris (carte 481) : c'est ce que la trésorerie crédite.
    home_gain_kpo: u32,
    away_gain_kpo: u32,
    home_no_stalling_bonus: bool,
    away_no_stalling_bonus: bool,
    home_fan_mod: i8,
    away_fan_mod: i8,
    summary_title: Option<String>,
    summary_body: Option<String>,
    summary_paragraphs: SummaryParagraphs,
    /// Vrai pour un rapport en « Chacun son équipe » **non publié** : c'est
    /// lui qui se valide camp par camp (carte 659-A).
    validates_by_side: bool,
    validated_by: SideAuthors,
    was_published_before: bool,
    /// Qui a dépublié le rapport (carte 660). `None` sur un rapport publié ou
    /// jamais dépublié.
    unpublished_by: Option<String>,
}

impl<'a> RecapSource<'a> {
    fn from_rtp(rtp: &'a MatchReportReadyToPublish) -> Self {
        Self {
            home_team_id: rtp.home_team_id.to_string(),
            away_team_id: rtp.away_team_id.to_string(),
            competition_id: rtp.competition_id.to_string(),
            season_id: rtp.season_id.to_string(),
            round_id: rtp.round_id.to_string(),
            pairing_id: rtp.pairing_id.clone(),
            published_by: None,
            home_actions: &rtp.home_actions,
            away_actions: &rtp.away_actions,
            home_gain_kpo: rtp.total_home_gain_kpo(),
            away_gain_kpo: rtp.total_away_gain_kpo(),
            home_no_stalling_bonus: rtp.home_no_stalling_bonus.into_inner(),
            away_no_stalling_bonus: rtp.away_no_stalling_bonus.into_inner(),
            home_fan_mod: rtp.home_fan_mod.into_inner(),
            away_fan_mod: rtp.away_fan_mod.into_inner(),
            summary_title: rtp.summary_title.clone(),
            summary_body: rtp.summary_body.clone(),
            summary_paragraphs: rtp.summary_paragraphs.clone(),
            validates_by_side: rtp.entry_mode == EntryMode::TeamEntry,
            validated_by: rtp.validated_by,
            was_published_before: rtp.was_published_before,
            unpublished_by: rtp.unpublished_by.map(|coach| coach.to_string()),
        }
    }

    fn from_published(p: &'a MatchReportPublished) -> Self {
        Self {
            home_team_id: p.home_team_id.to_string(),
            away_team_id: p.away_team_id.to_string(),
            competition_id: p.competition_id.to_string(),
            season_id: p.season_id.to_string(),
            round_id: p.round_id.to_string(),
            pairing_id: p.pairing_id.clone(),
            published_by: Some(p.published_by.to_string()),
            home_actions: &p.home_actions,
            away_actions: &p.away_actions,
            home_gain_kpo: p.total_home_gain_kpo(),
            away_gain_kpo: p.total_away_gain_kpo(),
            home_no_stalling_bonus: p.home_no_stalling_bonus.into_inner(),
            away_no_stalling_bonus: p.away_no_stalling_bonus.into_inner(),
            home_fan_mod: p.home_fan_mod.into_inner(),
            away_fan_mod: p.away_fan_mod.into_inner(),
            summary_title: p.summary_title.clone(),
            summary_body: p.summary_body.clone(),
            summary_paragraphs: p.summary_paragraphs.clone(),
            // Publié, il n'y a plus rien à valider.
            validates_by_side: false,
            validated_by: SideAuthors::default(),
            // Sans objet sur un rapport publié : le bandeau ne concerne que
            // l'état corrigeable.
            was_published_before: false,
            unpublished_by: None,
        }
    }
}

// ── GET ───────────────────────────────────────────────────────────────────────

pub async fn get_recap(
    auth_session: AuthSession,
    Path((space_id, match_report_id)): Path<(String, String)>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };

    let mr_state = match state
        .match_report
        .match_report_repo
        .find_by_id(&match_report_id)
        .await
    {
        Ok(Some(s)) => s,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            tracing::error!("get_recap find_by_id {match_report_id}: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };

    let (source, is_published) = match &mr_state {
        MatchReportState::ReadyToPublish(rtp) => (RecapSource::from_rtp(rtp), false),
        MatchReportState::Published(p) => (RecapSource::from_published(p), true),
        MatchReportState::Draft(_) | MatchReportState::PreMatch(_) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        MatchReportState::Cancelled(_) => return StatusCode::GONE.into_response(),
    };

    let scope = PorteeRapport::from_source(&source);
    let deps = AccesRapportDeps::from_state(&state);
    if !may_read_recap(&deps, &user, &space_id, &scope, is_published).await {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Publié, le récapitulatif se lit par tout coach (carte 685) ; publier et
    // corriger ne s'offrent qu'à qui peut écrire (carte 634). Une erreur cache.
    let can_write = write_permission(&state, &user, &space_id, &match_report_id, &scope)
        .await
        .unwrap_or(false);

    build_recap_template(
        &space_id,
        &match_report_id,
        is_published,
        can_write,
        source,
        &user,
        &state,
    )
    .await
    .into_response()
}

// ── GET /recap/validation — le bloc des validations en direct ────────────────

/// Le bloc des validations du récapitulatif (carte 659-C) : les mêmes champs
/// que `RecapTemplate`, dont la page l'inclut au premier chargement.
#[derive(Template)]
#[template(path = "recap-validation-widget.html")]
pub struct RecapValidationWidgetTemplate {
    pub validation: Option<ValidationPanelVm>,
    pub can_write: bool,
    pub publish_url: String,
    pub withdraw_validation_url: String,
    pub back_to_step5_url: String,
}

impl IntoResponse for RecapValidationWidgetTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => {
                tracing::error!("recap-validation-widget.html: {e}");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

/// Ce que rend le bloc des validations, selon l'état du rapport.
enum ValidationWidget<'a> {
    /// « Chacun son équipe », prêt à publier : le bloc.
    Panel(RecapSource<'a>),
    /// Publié : la page entière se recharge, et montre le rapport publié.
    Refresh,
    /// « Je saisis tout » : rien à valider camp par camp.
    Nothing,
}

/// L'aiguillage du bloc. Les états sans récapitulatif ont été refusés avant,
/// par `PorteeRapport::from_report_state`, avec les codes du récapitulatif.
fn validation_widget_of(state: &MatchReportState) -> Result<ValidationWidget<'_>, StatusCode> {
    match state {
        MatchReportState::ReadyToPublish(rtp) => {
            let source = RecapSource::from_rtp(rtp);
            Ok(match source.validates_by_side {
                true => ValidationWidget::Panel(source),
                false => ValidationWidget::Nothing,
            })
        }
        MatchReportState::Published(_) => Ok(ValidationWidget::Refresh),
        MatchReportState::Draft(_) | MatchReportState::PreMatch(_) => Err(StatusCode::NOT_FOUND),
        MatchReportState::Cancelled(_) => Err(StatusCode::GONE),
    }
}

/// `GET …/recap/validation`, gardé comme le récapitulatif : qui le lit
/// recharge le bloc des validations — un retrait ou une validation de l'autre
/// coach y arrive sans toucher au reste de la page (carte 659-C).
pub async fn get_recap_validation(
    auth_session: AuthSession,
    Path((space_id, match_report_id)): Path<(String, String)>,
    State(state): State<AppState>,
) -> Response {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let ids = (space_id.as_str(), match_report_id.as_str());
    match readable_report(&state, &user, ids).await {
        Ok(mr_state) => validation_widget_response(&state, &user, ids, &mr_state).await,
        Err(status) => status.into_response(),
    }
}

/// La réponse du bloc : le bloc, le rechargement de la page, ou rien.
async fn validation_widget_response(
    state: &AppState,
    user: &User,
    ids: (&str, &str),
    mr_state: &MatchReportState,
) -> Response {
    match validation_widget_of(mr_state) {
        Ok(ValidationWidget::Panel(source)) => build_validation_widget(state, user, ids, source)
            .await
            .into_response(),
        Ok(ValidationWidget::Refresh) => refresh(),
        Ok(ValidationWidget::Nothing) => StatusCode::NO_CONTENT.into_response(),
        Err(status) => status.into_response(),
    }
}

/// Le rapport, si l'utilisateur a le droit de lire son récapitulatif — la
/// même règle que la page (carte 685). Un tiers sur un rapport publié reçoit
/// donc le rechargement, comme les coachs, et non un 403 ; sur un rapport non
/// publié, le refus reste le sien.
async fn readable_report(
    state: &AppState,
    user: &User,
    (space_id, match_report_id): (&str, &str),
) -> Result<MatchReportState, StatusCode> {
    let mr_state = find_report(state, match_report_id).await?;
    let scope = PorteeRapport::from_report_state(&mr_state)?;
    let deps = AccesRapportDeps::from_state(state);
    let published = mr_state.is_published();
    match may_read_recap(&deps, user, space_id, &scope, published).await {
        true => Ok(mr_state),
        false => Err(StatusCode::FORBIDDEN),
    }
}

async fn find_report(
    state: &AppState,
    match_report_id: &str,
) -> Result<MatchReportState, StatusCode> {
    let repo = state.match_report.match_report_repo.as_ref();
    match repo.find_by_id(match_report_id).await {
        Ok(Some(mr_state)) => Ok(mr_state),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(e) => {
            tracing::error!("recap validation find_by_id {match_report_id}: {e}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Les noms des deux équipes, domicile puis visiteur ; vides si `teams` ne
/// les connaît pas, comme au récapitulatif.
async fn team_names(team_data: &dyn ITeamDataPort, source: &RecapSource<'_>) -> (String, String) {
    let (home, away) = tokio::join!(
        team_data.find_team_info(&source.home_team_id),
        team_data.find_team_info(&source.away_team_id),
    );
    (
        home.unwrap_or_default().team_name,
        away.unwrap_or_default().team_name,
    )
}

/// Le bloc, avec les droits du récapitulatif : les boutons pour qui peut
/// écrire, les camps qu'il valide selon le service d'accès.
async fn build_validation_widget(
    state: &AppState,
    user: &User,
    (space_id, match_report_id): (&str, &str),
    source: RecapSource<'_>,
) -> RecapValidationWidgetTemplate {
    let scope = PorteeRapport::from_source(&source);
    let (can_write, (home, away)) = tokio::join!(
        write_permission(state, user, space_id, match_report_id, &scope),
        team_names(state.match_report.team_data.as_ref(), &source),
    );
    let names = (home.as_str(), away.as_str());
    let validation = build_validation_panel(&source, user, space_id, names, state).await;
    let routes = AppRoutes::default().match_report;
    RecapValidationWidgetTemplate {
        validation,
        can_write: can_write.unwrap_or(false),
        publish_url: routes.recap_publish(space_id, match_report_id),
        withdraw_validation_url: routes.recap_withdraw_validation(space_id, match_report_id),
        back_to_step5_url: routes.step5(space_id, match_report_id),
    }
}

// ── Autorisation ──────────────────────────────────────────────────────────────

/// Dépendances du contrôle d'accès : les trois ports réellement consultés,
/// plutôt que `AppState` entier. C'est ce qui rend la règle testable — `AppState`
/// n'est pas constructible en test unitaire.

/// Ce sur quoi porte l'autorisation. Extrait de `RecapSource`, qui emprunte les

impl PorteeRapport {
    fn from_source(source: &RecapSource<'_>) -> Self {
        Self {
            competition_id: source.competition_id.clone(),
            home_team_id: source.home_team_id.clone(),
            away_team_id: source.away_team_id.clone(),
        }
    }

    /// Les états sans recap consultable sont traduits en statut HTTP, avec les
    /// mêmes codes que ceux produits par le use case de publication.
    fn from_report_state(state: &MatchReportState) -> Result<Self, StatusCode> {
        match state {
            MatchReportState::ReadyToPublish(rtp) => {
                Ok(Self::from_source(&RecapSource::from_rtp(rtp)))
            }
            MatchReportState::Published(p) => {
                Ok(Self::from_source(&RecapSource::from_published(p)))
            }
            MatchReportState::Draft(_) | MatchReportState::PreMatch(_) => {
                Err(StatusCode::NOT_FOUND)
            }
            MatchReportState::Cancelled(_) => Err(StatusCode::GONE),
        }
    }
}

async fn build_recap_template(
    space_id: &str,
    match_report_id: &str,
    is_published: bool,
    can_write: bool,
    source: RecapSource<'_>,
    user: &User,
    state: &AppState,
) -> RecapTemplate {
    let (home_info, away_info) = tokio::join!(
        state
            .match_report
            .team_data
            .find_team_info(&source.home_team_id),
        state
            .match_report
            .team_data
            .find_team_info(&source.away_team_id),
    );
    let home_info = home_info.unwrap_or_default();
    let away_info = away_info.unwrap_or_default();
    let home_team_name = home_info.team_name.clone();
    let away_team_name = away_info.team_name.clone();

    let result = MatchResultVm::from_domain(
        source.home_actions,
        source.away_actions,
        source.summary_title.clone(),
        source.summary_body.clone(),
    );

    let coach_data = state.match_report.coach_data.as_ref();
    let (round_context, performances, published_by, unpublished_by) = tokio::join!(
        build_round_context_vm(
            state.match_report.competition_data.as_ref(),
            &source.season_id,
            &source.round_id
        ),
        build_performance_rows(
            state.match_report.spp_calculator.as_ref(),
            source.home_actions,
            source.away_actions,
            &home_info.roster_id,
            &away_info.roster_id,
        ),
        build_published_by(coach_data, source.published_by.as_deref()),
        build_unpublished_by(coach_data, source.unpublished_by.as_deref()),
    );

    // Le garde-fou ne se calcule que pour un rapport publié : quatre
    // consultations inter-BC, dont une requête sur l'historique par équipe.
    // Et pour qui peut écrire : la correction est une écriture (carte 634).
    let correction = match is_published && can_write {
        true => Some(build_correction_zone_for(&source, space_id, match_report_id, state).await),
        false => None,
    };

    let routes = AppRoutes::default();
    let move_widget_url = build_move_widget_url(&source, space_id, user, &routes, state).await;
    let names = (home_team_name.as_str(), away_team_name.as_str());
    let validation = build_validation_panel(&source, user, space_id, names, state).await;
    RecapTemplate {
        app_routes: routes,
        space_id: space_id.to_string(),
        match_report_id: match_report_id.to_string(),
        is_published,
        can_write,
        round_context,
        published_by,
        home_banner: build_team_banner(home_info, result.home_score, result.away_score),
        away_banner: build_team_banner(away_info, result.away_score, result.home_score),
        gains_fan: GainsFanVm {
            home_gain_kpo: source.home_gain_kpo,
            away_gain_kpo: source.away_gain_kpo,
            home_no_stalling_bonus: source.home_no_stalling_bonus,
            away_no_stalling_bonus: source.away_no_stalling_bonus,
            no_stalling_bonus_kpo: NoStallingBonus::AMOUNT_KPO,
            home_fan_mod: source.home_fan_mod,
            away_fan_mod: source.away_fan_mod,
        },
        timeline_halves: HalfTimelineVm::all_from_domain(source.home_actions, source.away_actions),
        mvps: MvpRowVm::all_from_domain(
            source.home_actions,
            source.away_actions,
            &home_team_name,
            &away_team_name,
        ),
        injuries: InjuryRowVm::all_from_domain(source.home_actions, source.away_actions),
        performances,
        admin_bar: AdminBarVm::build(correction, move_widget_url),
        unpublished_banner: UnpublishedBannerVm::of_correction(
            !is_published && source.was_published_before,
            source.validates_by_side,
            unpublished_by,
        ),
        publish_url: routes.match_report.recap_publish(space_id, match_report_id),
        withdraw_validation_url: routes
            .match_report
            .recap_withdraw_validation(space_id, match_report_id),
        validation_widget_url: routes
            .match_report
            .recap_validation(space_id, match_report_id),
        back_to_step5_url: routes.match_report.step5(space_id, match_report_id),
        competition_url: routes.competitions.competition_detail(
            space_id,
            &source.competition_id,
            &source.season_id,
        ),
        home_team_detail_url: routes.teams.team_detail(space_id, &source.home_team_id),
        summary_paragraphs: SummaryParagraphVm::all_from_domain(
            &source.summary_paragraphs,
            (&home_team_name, &away_team_name),
        ),
        validation,
        result,
    }
}

/// Le bloc de validation d'un rapport en « Chacun son équipe » non publié
/// (carte 659-A) : les camps que l'utilisateur valide viennent du service
/// d'accès, les validations du domaine.
async fn build_validation_panel(
    source: &RecapSource<'_>,
    user: &User,
    space_id: &str,
    team_names: (&str, &str),
    state: &AppState,
) -> Option<ValidationPanelVm> {
    if !source.validates_by_side {
        return None;
    }
    let deps = AccesRapportDeps::from_state(state);
    let scope = PorteeRapport::from_source(source);
    let coach_data = state.match_report.coach_data.as_ref();
    let (validatable, validators) = tokio::join!(
        sides_validatable_by(&deps, user, space_id, &scope),
        validator_names(coach_data, source.validated_by),
    );
    let facts = ValidationFacts::new(
        source.validated_by,
        &validatable,
        team_names,
        validators,
        user.id,
    );
    Some(ValidationPanelVm::from_domain(facts))
}

/// Les noms de qui a validé chaque camp, domicile puis visiteur.
async fn validator_names(
    coach_data: &dyn ICoachDataPort,
    validated: SideAuthors,
) -> (Option<String>, Option<String>) {
    tokio::join!(
        validator_name(coach_data, validated.of(TeamSide::Home)),
        validator_name(coach_data, validated.of(TeamSide::Away)),
    )
}

/// Le nom de qui a validé un camp, quand le port le connaît.
async fn validator_name(coach_data: &dyn ICoachDataPort, coach: Option<CoachId>) -> Option<String> {
    coach_data.find_coach_name(&coach?.to_string()).await
}

/// L'adresse du widget de déplacement, pour un administrateur et un rapport
/// qui a un appariement (carte 557). Le prédicat est celui de la carte 550 :
/// admin d'espace ou de compétition, **sans** les coachs.
async fn build_move_widget_url(
    source: &RecapSource<'_>,
    space_id: &str,
    user: &User,
    routes: &AppRoutes,
    state: &AppState,
) -> Option<String> {
    let pairing_id = source.pairing_id.as_deref()?;
    let admin = est_administrateur(
        &AccesRapportDeps::from_state(state),
        user,
        space_id,
        &source.competition_id,
    )
    .await;
    admin.then(|| {
        routes.competitions.admin_schedule_move_match_widget(
            space_id,
            &source.competition_id,
            &source.season_id,
            pairing_id,
        )
    })
}

async fn build_correction_zone_for(
    source: &RecapSource<'_>,
    space_id: &str,
    match_report_id: &str,
    state: &AppState,
) -> CorrectionZoneVm {
    let (Ok(home_id), Ok(away_id), Ok(mr_id)) = (
        TeamId::try_new(&source.home_team_id),
        TeamId::try_new(&source.away_team_id),
        MatchReportId::try_new(match_report_id),
    ) else {
        return blocked_zone(space_id, match_report_id);
    };

    let sources = correction_eligibility_service::EligibilitySources {
        team_data: state.match_report.team_data.as_ref(),
        player_data: state.match_report.player_data.as_ref(),
        repo: state.match_report.match_report_repo.as_ref(),
    };
    let eligibility =
        correction_eligibility_service::evaluate(&home_id, &away_id, &mr_id, &sources).await;

    let (home_info, away_info) = tokio::join!(
        state
            .match_report
            .team_data
            .find_team_info(&source.home_team_id),
        state
            .match_report
            .team_data
            .find_team_info(&source.away_team_id),
    );
    build_correction_zone(
        &eligibility,
        &home_info.unwrap_or_default(),
        &away_info.unwrap_or_default(),
        AppRoutes::default()
            .match_report
            .recap_unpublish(space_id, match_report_id),
    )
}

/// Un identifiant illisible interdit toute vérification : on échoue fermé.
fn blocked_zone(space_id: &str, match_report_id: &str) -> CorrectionZoneVm {
    build_correction_zone(
        &CorrectionEligibility::Blocked(CorrectionBlocker::EligibilityUnknown),
        &TeamInfoDto::default(),
        &TeamInfoDto::default(),
        AppRoutes::default()
            .match_report
            .recap_unpublish(space_id, match_report_id),
    )
}

// ── POST ──────────────────────────────────────────────────────────────────────

/// Le camp que l'admin choisit de valider (carte 659-A, § 12.6). Lu, jamais
/// cru : pour un coach, le camp est le sien, quoi que dise ce champ.
#[derive(Deserialize)]
pub struct PublishForm {
    pub team_side: Option<String>,
}

/// Le camp demandé par le formulaire, s'il y en a un et qu'il se lit. Un
/// POST sans corps — la publication du mode A — n'en demande aucun.
fn requested_side(form: Result<Form<PublishForm>, FormRejection>) -> Option<TeamSide> {
    let Form(form) = form.ok()?;
    parse_side(form.team_side.as_deref()?)
}

/// En « Je saisis tout », publie. En « Chacun son équipe », valide un camp —
/// celui du coach, ou celui que l'admin choisit — et la seconde validation
/// publie (carte 659-A).
pub async fn post_publish(
    auth_session: AuthSession,
    Path((space_id, match_report_id)): Path<(String, String)>,
    State(state): State<AppState>,
    form: Result<Form<PublishForm>, FormRejection>,
) -> impl IntoResponse {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(mr_id) = MatchReportId::try_new(&match_report_id) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let ids = (space_id.as_str(), match_report_id.as_str());
    publish_or_validate(&state, &user, ids, mr_id, requested_side(form)).await
}

/// Le mode de saisie décide : publier (mode A, inchangé), ou valider un camp.
async fn publish_or_validate(
    state: &AppState,
    user: &User,
    ids: (&str, &str),
    mr_id: MatchReportId,
    requested: Option<TeamSide>,
) -> Response {
    let access = match authorize_recap_write(state, user, ids.0, ids.1).await {
        Ok(access) => access,
        Err(status) => return status.into_response(),
    };
    if access.validates_by_side() {
        return validate_side(state, user, ids, mr_id, (&access.scope, requested)).await;
    }
    let cmd = PublishMatchReportCommand {
        match_report_id: mr_id,
        published_by: user.id,
    };
    publish_response(execute_publish(state, cmd).await, ids.0, ids.1)
}

/// Valide le camp de l'utilisateur (carte 659-A) : le service d'accès dit
/// lequel, le use case fait le reste. Retour au récapitulatif, qui montre la
/// validation — ou le rapport publié.
async fn validate_side(
    state: &AppState,
    user: &User,
    (space_id, match_report_id): (&str, &str),
    mr_id: MatchReportId,
    (scope, requested): (&PorteeRapport, Option<TeamSide>),
) -> Response {
    let deps = AccesRapportDeps::from_state(state);
    let Some(side) = side_to_validate(&deps, user, space_id, scope, requested).await else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let cmd = ValidateTeamSideCommand {
        match_report_id: mr_id,
        team_side: side,
        validated_by: user.id,
    };
    let result = execute_validation(state, cmd).await;
    let routes = AppRoutes::default().match_report;
    validation_response(result, &routes.recap(space_id, match_report_id))
}

/// Le use case de validation, sur les dépôts de l'état.
pub(crate) async fn execute_validation(
    state: &AppState,
    cmd: ValidateTeamSideCommand,
) -> Result<ValidationStage, ValidateTeamSideError> {
    validate_team_side_use_case::execute(
        cmd,
        state.match_report.match_report_repo.as_ref(),
        &state.match_report.event_bus,
    )
    .await
}

/// La réponse d'une validation, commune au récapitulatif et à l'écran
/// d'attente de l'après-match : une redirection vers `back_to` ; un camp déjà
/// validé est un 409, comme toute écriture dans un camp validé.
pub(crate) fn validation_response(
    result: Result<ValidationStage, ValidateTeamSideError>,
    back_to: &str,
) -> Response {
    match result {
        Ok(_) => Redirect::to(back_to).into_response(),
        Err(ValidateTeamSideError::Conflict) => conflict_response(),
        Err(ValidateTeamSideError::Domain(err)) => domain_refusal_response(&err),
        Err(ValidateTeamSideError::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(ValidateTeamSideError::NotInCompatibleState) => StatusCode::CONFLICT.into_response(),
        Err(ValidateTeamSideError::Internal(e)) => {
            tracing::error!("validation d'un camp : {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Le retrait de la validation d'un camp (carte 659-B), gardé comme la
/// publication : le droit d'écrire, puis le camp du coach — jamais celui du
/// formulaire, que seul l'admin choisit. Le mode A n'a rien à retirer : 404.
pub async fn post_withdraw_validation(
    auth_session: AuthSession,
    Path((space_id, match_report_id)): Path<(String, String)>,
    State(state): State<AppState>,
    form: Result<Form<PublishForm>, FormRejection>,
) -> Response {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(mr_id) = MatchReportId::try_new(&match_report_id) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let ids = (space_id.as_str(), match_report_id.as_str());
    let access = match authorize_recap_write(&state, &user, ids.0, ids.1).await {
        Ok(access) if access.validates_by_side() => access,
        Ok(_) => return StatusCode::NOT_FOUND.into_response(),
        Err(status) => return status.into_response(),
    };
    let target = (&access.scope, requested_side(form));
    withdraw_side(&state, &user, ids, mr_id, target).await
}

/// Retire la validation du camp que le service d'accès désigne ; retour au
/// récapitulatif, où le bouton « Valider les … » revient.
async fn withdraw_side(
    state: &AppState,
    user: &User,
    (space_id, match_report_id): (&str, &str),
    mr_id: MatchReportId,
    (scope, requested): (&PorteeRapport, Option<TeamSide>),
) -> Response {
    let deps = AccesRapportDeps::from_state(state);
    let Some(side) = side_to_withdraw(&deps, user, space_id, scope, requested).await else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let cmd = WithdrawTeamSideValidationCommand {
        match_report_id: mr_id,
        team_side: side,
        withdrawn_by: user.id,
    };
    let result = execute_withdrawal(state, cmd).await;
    let routes = AppRoutes::default().match_report;
    withdrawal_response(result, &routes.recap(space_id, match_report_id))
}

/// Le use case de retrait, sur les dépôts de l'état.
pub(crate) async fn execute_withdrawal(
    state: &AppState,
    cmd: WithdrawTeamSideValidationCommand,
) -> Result<(), WithdrawTeamSideValidationError> {
    withdraw_team_side_validation_use_case::execute(
        cmd,
        state.match_report.match_report_repo.as_ref(),
        &state.match_report.event_bus,
    )
    .await
}

/// La réponse d'un retrait, commune au récapitulatif et à l'écran d'attente :
/// une redirection vers `back_to` ; un camp non validé est un 409.
pub(crate) fn withdrawal_response(
    result: Result<(), WithdrawTeamSideValidationError>,
    back_to: &str,
) -> Response {
    use WithdrawTeamSideValidationError as E;
    match result {
        Ok(()) => Redirect::to(back_to).into_response(),
        Err(E::Conflict) => conflict_response(),
        Err(E::Domain(err)) => domain_refusal_response(&err),
        Err(E::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(E::NotInCompatibleState) => StatusCode::CONFLICT.into_response(),
        Err(E::Internal(e)) => {
            tracing::error!("retrait de la validation d'un camp : {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Ce qu'une écriture du récapitulatif a vérifié : la portée du rapport, et
/// son mode de saisie.
struct RecapAccess {
    scope: PorteeRapport,
    entry: EntryScope,
}

impl RecapAccess {
    /// « Chacun son équipe » : publier, c'est valider son camp (carte 659-A).
    fn validates_by_side(&self) -> bool {
        EntryMode::from_written(&self.entry.entry_mode) == Some(EntryMode::TeamEntry)
    }
}

/// Le rapport, son mode, et le droit d'y écrire (`can_write_report`).
async fn authorize_recap_write(
    state: &AppState,
    user: &User,
    space_id: &str,
    match_report_id: &str,
) -> Result<RecapAccess, StatusCode> {
    let scope = load_recap_scope(state, match_report_id).await?;
    let entry = load_entry(state, match_report_id).await?;
    let deps = AccesRapportDeps::from_state(state);
    match can_write_report(&deps, user, space_id, &scope, &entry).await {
        true => Ok(RecapAccess { scope, entry }),
        false => Err(StatusCode::FORBIDDEN),
    }
}

/// Charge le rapport et vérifie que l'utilisateur a le droit d'y écrire —
/// publier comme corriger, la règle est la même.
///
/// Sans ce contrôle, tout utilisateur connecté connaissant un
/// `match_report_id` pouvait publier le rapport d'autrui. Depuis la carte 634,
/// c'est la règle de l'écriture, `can_write_report`, et non plus celle de la
/// consultation : l'autre coach lit le récapitulatif sans le publier.
async fn authorize_recap_action(
    state: &AppState,
    user: &User,
    space_id: &str,
    match_report_id: &str,
) -> Result<(), StatusCode> {
    let scope = load_recap_scope(state, match_report_id).await?;
    match write_permission(state, user, space_id, match_report_id, &scope).await? {
        true => Ok(()),
        false => Err(StatusCode::FORBIDDEN),
    }
}

/// `can_write_report`, le mode de saisie et le démarreur lus sur la projection.
async fn write_permission(
    state: &AppState,
    user: &User,
    space_id: &str,
    match_report_id: &str,
    scope: &PorteeRapport,
) -> Result<bool, StatusCode> {
    let entry = load_entry(state, match_report_id).await?;
    let deps = AccesRapportDeps::from_state(state);
    Ok(can_write_report(&deps, user, space_id, scope, &entry).await)
}

/// Le mode de saisie et le démarreur, lus sur la projection.
async fn load_entry(state: &AppState, match_report_id: &str) -> Result<EntryScope, StatusCode> {
    let repo = state.match_report.match_report_repo.as_ref();
    load_entry_scope(repo, match_report_id)
        .await
        .map_err(|e| {
            tracing::error!("recap : mode de saisie de {match_report_id} : {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)
}

async fn load_recap_scope(
    state: &AppState,
    match_report_id: &str,
) -> Result<PorteeRapport, StatusCode> {
    let mr_state = state
        .match_report
        .match_report_repo
        .find_by_id(match_report_id)
        .await
        .map_err(|e| {
            tracing::error!("authorize_publish find_by_id {match_report_id}: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    PorteeRapport::from_report_state(&mr_state)
}

async fn execute_publish(
    state: &AppState,
    cmd: PublishMatchReportCommand,
) -> Result<(), PublishMatchReportError> {
    publish_match_report_use_case::execute(
        cmd,
        state.match_report.match_report_repo.as_ref(),
        &state.match_report.event_bus,
    )
    .await
}

fn publish_response(
    result: Result<(), PublishMatchReportError>,
    space_id: &str,
    match_report_id: &str,
) -> Response {
    match result {
        Ok(()) => {
            let url = AppRoutes::default()
                .match_report
                .recap(space_id, match_report_id);
            Redirect::to(&url).into_response()
        }
        Err(PublishMatchReportError::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(PublishMatchReportError::AlreadyPublished) => StatusCode::CONFLICT.into_response(),
        Err(PublishMatchReportError::Cancelled) => StatusCode::GONE.into_response(),
        Err(PublishMatchReportError::Conflict) => conflict_response(),
        Err(PublishMatchReportError::Repository(e)) => {
            tracing::error!("post_publish: {e:?}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ── POST /recap/unpublish — correction ────────────────────────────────────────

pub async fn post_unpublish(
    auth_session: AuthSession,
    Path((space_id, match_report_id)): Path<(String, String)>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(mr_id) = MatchReportId::try_new(&match_report_id) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if let Err(status) = authorize_recap_action(&state, &user, &space_id, &match_report_id).await {
        return status.into_response();
    }
    let cmd = UnpublishMatchReportCommand {
        match_report_id: mr_id,
        unpublished_by: user.id,
    };
    unpublish_response(execute_unpublish(&state, cmd).await)
}

async fn execute_unpublish(
    state: &AppState,
    cmd: UnpublishMatchReportCommand,
) -> Result<(), UnpublishMatchReportError> {
    unpublish_match_report_use_case::execute(
        cmd,
        state.match_report.match_report_repo.as_ref(),
        state.match_report.team_data.as_ref(),
        state.match_report.player_data.as_ref(),
        &state.match_report.event_bus,
    )
    .await
}

fn unpublish_response(result: Result<(), UnpublishMatchReportError>) -> Response {
    match result {
        // Un garde-fou devenu bloquant entre l'affichage et le clic n'est pas une
        // erreur : la page se recharge et montre la raison recalculée, à jour.
        Ok(()) | Err(UnpublishMatchReportError::NotEligible(_)) => refresh(),
        Err(UnpublishMatchReportError::NotFound) | Err(UnpublishMatchReportError::NotPublished) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(UnpublishMatchReportError::Conflict) => conflict_response(),
        Err(UnpublishMatchReportError::Repository(e)) => {
            tracing::error!("post_unpublish: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// L'URL ne change pas — seul l'état du rapport change.
fn refresh() -> Response {
    axum::response::Response::builder()
        .header("HX-Refresh", "true")
        .body(axum::body::Body::empty())
        .unwrap()
}

#[cfg(test)]
mod authorization_tests {
    use super::*;
    use crate::app::match_report::ports::{JourneymanPositionDto, RosterPositionDto, TeamInfoDto};
    use crate::app::match_report::use_cases::match_report_access_service::is_authorized;
    use crate::app::shared_kernel::bloodbowl::admin_access::FakeAdminAccess;
    use crate::app::shared_kernel::identity::coach_name::CoachName;
    use crate::app::shared_kernel::identity::email::Email;
    use crate::app::shared_kernel::identity::ids::EntityId;
    use crate::app::shared_kernel::identity::ids::UserId;

    const HOME: &str = "home-team";
    const AWAY: &str = "away-team";
    const SPACE: &str = "00000000000000000000000021";
    const COMPETITION: &str = "00000000000000000000000022";
    const UTILISATEUR: &str = "00000000000000000000000023";

    /// `coached` liste les équipes dont l'utilisateur est coach. `fails` simule
    /// une indisponibilité du port, pour vérifier qu'on échoue fermé.
    struct FakeTeamData {
        coached: Vec<&'static str>,
        fails: bool,
    }
    #[async_trait::async_trait]
    impl ITeamDataPort for FakeTeamData {
        async fn is_coach_of_team(&self, team_id: &str, _: &str) -> Result<bool, String> {
            if self.fails {
                return Err("port indisponible".to_string());
            }
            Ok(self.coached.contains(&team_id))
        }
        async fn find_team_coach(&self, _: &str) -> Result<Option<String>, String> {
            Ok(None)
        }
        async fn is_team_ready_to_play(&self, _: &str) -> Result<bool, String> {
            Ok(true)
        }
        async fn is_team_in_player_improvement(&self, _: &str) -> Result<bool, String> {
            Ok(false)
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

    fn user() -> User {
        User::new(
            UserId::try_new(UTILISATEUR).unwrap(),
            CoachName::try_new("Testeur".to_string()).unwrap(),
            None,
            Email::try_new("testeur@example.com".to_string()).unwrap(),
            String::new(),
        )
    }

    fn scope() -> PorteeRapport {
        PorteeRapport {
            competition_id: COMPETITION.to_string(),
            home_team_id: HOME.to_string(),
            away_team_id: AWAY.to_string(),
        }
    }

    /// La doublure partagée de la carte 570, configurée pour l'utilisateur.
    fn admins_for(space_admin: bool, comp_admin: bool) -> FakeAdminAccess {
        let utilisateur = EntityId::try_new(UTILISATEUR).unwrap();
        let mut port = FakeAdminAccess::new();
        if space_admin {
            port = port.space_admin(&utilisateur, &EntityId::try_new(SPACE).unwrap());
        }
        if comp_admin {
            port = port.competition_admin(&utilisateur, &EntityId::try_new(COMPETITION).unwrap());
        }
        port
    }

    async fn authorize(space_admin: bool, comp_admin: bool, team_data: FakeTeamData) -> bool {
        let admin_access = admins_for(space_admin, comp_admin);
        let deps = AccesRapportDeps {
            admin_access: &admin_access,
            team_data: &team_data,
        };
        is_authorized(&deps, &user(), SPACE, &scope()).await
    }

    fn coaching(teams: Vec<&'static str>) -> FakeTeamData {
        FakeTeamData {
            coached: teams,
            fails: false,
        }
    }

    #[tokio::test]
    async fn admin_d_espace_est_autorise() {
        assert!(authorize(true, false, coaching(vec![])).await);
    }

    #[tokio::test]
    async fn admin_de_competition_est_autorise() {
        assert!(authorize(false, true, coaching(vec![])).await);
    }

    #[tokio::test]
    async fn coach_de_l_equipe_domicile_est_autorise() {
        assert!(authorize(false, false, coaching(vec![HOME])).await);
    }

    #[tokio::test]
    async fn coach_de_l_equipe_exterieure_est_autorise() {
        assert!(authorize(false, false, coaching(vec![AWAY])).await);
    }

    /// Le trou de sécurité que cette carte ferme : un utilisateur connecté mais
    /// étranger aux deux équipes ne doit pas pouvoir publier.
    #[tokio::test]
    async fn utilisateur_etranger_aux_deux_equipes_est_refuse() {
        assert!(!authorize(false, false, coaching(vec!["autre-equipe"])).await);
    }

    /// Un identifiant de compétition illisible ne donne pas l'accès : le
    /// contrôle échoue fermé. L'erreur de lecture du dépôt, elle, est couverte
    /// par les tests de l'adapter commun (carte 570).
    #[tokio::test]
    async fn unreadable_competition_grants_no_access() {
        let admin_access = admins_for(false, true);
        let team_data = coaching(vec![]);
        let deps = AccesRapportDeps {
            admin_access: &admin_access,
            team_data: &team_data,
        };
        let unreadable = PorteeRapport {
            competition_id: "comp-unreadable".to_string(),
            ..scope()
        };
        assert!(!is_authorized(&deps, &user(), SPACE, &unreadable).await);
    }

    // ── `est_administrateur` : sans les coachs (carte 550) ────────────────

    async fn administers(space_admin: bool, comp_admin: bool, team_data: FakeTeamData) -> bool {
        let admin_access = admins_for(space_admin, comp_admin);
        let deps = AccesRapportDeps {
            admin_access: &admin_access,
            team_data: &team_data,
        };
        est_administrateur(&deps, &user(), SPACE, COMPETITION).await
    }

    #[tokio::test]
    async fn space_admin_administers() {
        assert!(administers(true, false, coaching(vec![])).await);
    }

    #[tokio::test]
    async fn competition_admin_administers() {
        assert!(administers(false, true, coaching(vec![])).await);
    }

    /// La différence avec `is_authorized` : le coach d'une équipe du match agit
    /// sur son rapport, mais ne change pas la sélection quand la compétition
    /// interdit le hors-calendrier.
    #[tokio::test]
    async fn match_coach_does_not_administer() {
        assert!(!administers(false, false, coaching(vec![HOME, AWAY])).await);
    }

    #[tokio::test]
    async fn erreur_du_port_equipe_ne_donne_pas_l_acces() {
        let failing = FakeTeamData {
            coached: vec![HOME],
            fails: true,
        };
        assert!(!authorize(false, false, failing).await);
    }
}

/// Carte 624 : le récapitulatif nomme celui qui a publié, pas `created_by`.
#[cfg(test)]
mod published_by_tests {
    use super::*;
    use crate::app::match_report::domain::value_objects::{
        DedicatedFans, FanFactorMod, InducementSpending, MatchGain, MatchReportOrigin,
    };
    use crate::app::match_report::ports::ICoachDataPort;
    use crate::app::shared_kernel::bloodbowl::ids::{CompetitionId, RoundId, SeasonId};
    use crate::app::shared_kernel::identity::ids::{CoachId, SpaceId};

    /// Ne connaît qu'un coach, à qui il donne le nom « DevCoach ».
    struct FakeCoachData {
        coach_id: String,
    }

    #[async_trait::async_trait]
    impl ICoachDataPort for FakeCoachData {
        async fn find_coach_name(&self, coach_id: &str) -> Option<String> {
            (coach_id == self.coach_id).then(|| "DevCoach".to_string())
        }
    }

    fn make_rtp() -> MatchReportReadyToPublish {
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
            version: 5,
            home_gain: MatchGain::try_new(10_000).unwrap(),
            away_gain: MatchGain::try_new(5_000).unwrap(),
            home_no_stalling_bonus: Default::default(),
            away_no_stalling_bonus: Default::default(),
            home_fan_mod: FanFactorMod::try_new(1).unwrap(),
            away_fan_mod: FanFactorMod::try_new(-1).unwrap(),
            summary_title: Some("Titre".to_string()),
            summary_body: Some("Corps".to_string()),
            was_published_before: false,
            unpublished_by: None,
            summary_paragraphs: Default::default(),
            post_match_recorded_by: Default::default(),
            validated_by: Default::default(),
        }
    }

    /// Ce que la ligne « Publié par » afficherait, le port ne connaissant que `known`.
    async fn displayed_publisher(source: &RecapSource<'_>, known: &CoachId) -> Option<String> {
        let coach_data = FakeCoachData {
            coach_id: known.to_string(),
        };
        build_published_by(&coach_data, source.published_by.as_deref()).await
    }

    #[tokio::test]
    async fn published_report_names_its_publisher() {
        let publisher = CoachId::new();
        let (published, _) = make_rtp().publish(publisher);
        let source = RecapSource::from_published(&published);
        let name = displayed_publisher(&source, &publisher).await;
        assert_eq!(name.as_deref(), Some("DevCoach"));
    }

    /// Le créateur est connu du port : s'il était encore lu, son nom s'afficherait.
    #[tokio::test]
    async fn unpublished_report_names_nobody() {
        let rtp = make_rtp();
        let source = RecapSource::from_rtp(&rtp);
        assert_eq!(displayed_publisher(&source, &rtp.created_by).await, None);
    }

    /// Carte 659-A : seul un rapport en « Chacun son équipe » non publié se
    /// valide camp par camp ; publié, il n'a plus rien à valider.
    #[test]
    fn only_an_unpublished_team_entry_report_shows_the_validation() {
        let mut rtp = make_rtp();
        assert!(!RecapSource::from_rtp(&rtp).validates_by_side);
        rtp.entry_mode = crate::app::match_report::domain::value_objects::EntryMode::TeamEntry;
        assert!(RecapSource::from_rtp(&rtp).validates_by_side);
        let (published, _) = rtp.publish(CoachId::new());
        assert!(!RecapSource::from_published(&published).validates_by_side);
    }

    // ── Carte 660 — le bandeau d'un rapport dépublié ────────────────────────

    /// Le bandeau seul, tel que `recap.html` l'inclut.
    #[derive(Template)]
    #[template(path = "recap-unpublished-banner.html")]
    struct BannerTemplate {
        unpublished_banner: Option<UnpublishedBannerVm>,
    }

    /// Le rapport publié puis dépublié par `unpublisher`, dans le mode donné.
    fn unpublished_in(mode: EntryMode, unpublisher: CoachId) -> MatchReportReadyToPublish {
        let mut rtp = make_rtp();
        rtp.entry_mode = mode;
        let (published, _) = rtp.publish(CoachId::new());
        let (back, _) = published
            .unpublish(unpublisher, CorrectionEligibility::Eligible)
            .unwrap();
        back
    }

    /// Le bandeau que rendrait le récapitulatif, le port ne connaissant que
    /// `known`.
    async fn displayed_banner(rtp: &MatchReportReadyToPublish, known: &CoachId) -> String {
        let source = RecapSource::from_rtp(rtp);
        let coach_data = FakeCoachData {
            coach_id: known.to_string(),
        };
        let name = build_unpublished_by(&coach_data, source.unpublished_by.as_deref()).await;
        let banner = UnpublishedBannerVm::of_correction(
            source.was_published_before,
            source.validates_by_side,
            name,
        );
        BannerTemplate {
            unpublished_banner: banner,
        }
        .render()
        .unwrap()
    }

    /// En « Chacun son équipe », le bandeau nomme qui a dépublié et demande
    /// les deux validations.
    #[tokio::test]
    async fn a_team_entry_banner_names_who_unpublished() {
        let visitor = CoachId::new();
        let rtp = unpublished_in(EntryMode::TeamEntry, visitor);
        let html = displayed_banner(&rtp, &visitor).await;
        assert!(
            html.contains("D&eacute;publi&eacute; par DevCoach"),
            "{html}"
        );
        assert!(html.contains("revalider par les deux camps"), "{html}");
        assert!(!html.contains("en cours de correction"), "{html}");
    }

    /// Un nom que le port ne connaît pas n'est pas inventé.
    #[tokio::test]
    async fn an_unknown_unpublisher_is_not_named() {
        let rtp = unpublished_in(EntryMode::TeamEntry, CoachId::new());
        let html = displayed_banner(&rtp, &CoachId::new()).await;
        assert!(html.contains("D&eacute;publi&eacute; &mdash;"), "{html}");
        assert!(!html.contains("publi&eacute; par"), "{html}");
    }

    /// En « Je saisis tout », le bandeau reste celui d'avant.
    #[tokio::test]
    async fn a_solo_entry_banner_is_unchanged() {
        let coach = CoachId::new();
        let rtp = unpublished_in(EntryMode::SoloEntry, coach);
        let html = displayed_banner(&rtp, &coach).await;
        assert!(
            html.contains("Ce rapport est en cours de correction."),
            "{html}"
        );
        assert!(!html.contains("DevCoach"), "{html}");
        assert!(!html.contains("revalider"), "{html}");
    }

    /// Ni un rapport publié, ni un rapport jamais dépublié n'ont de bandeau.
    #[tokio::test]
    async fn no_banner_outside_a_correction() {
        let rtp = make_rtp();
        let html = displayed_banner(&rtp, &rtp.created_by).await;
        assert!(!html.contains("ms-unpublished-banner"), "{html}");
        let (published, _) = rtp.publish(CoachId::new());
        assert_eq!(RecapSource::from_published(&published).unpublished_by, None);
    }

    // ── Carte 685 — un tiers lit le rapport publié ──────────────────────────

    /// Le récapitulatif de `source` tel que `build_recap_template` le
    /// compose, sans ports : les droits d'écriture sont ceux qu'on lui passe.
    fn recap_of(source: &RecapSource<'_>, can_write: bool, bar: Option<AdminBarVm>) -> String {
        let routes = AppRoutes::default();
        let result = MatchResultVm::from_domain(&[], &[], source.summary_title.clone(), None);
        RecapTemplate {
            space_id: "space".to_string(),
            match_report_id: "report".to_string(),
            is_published: source.published_by.is_some(),
            can_write,
            round_context: None,
            published_by: None,
            home_banner: build_team_banner(TeamInfoDto::default(), 0, 0),
            away_banner: build_team_banner(TeamInfoDto::default(), 0, 0),
            gains_fan: GainsFanVm {
                home_gain_kpo: 0,
                away_gain_kpo: 0,
                home_no_stalling_bonus: false,
                away_no_stalling_bonus: false,
                no_stalling_bonus_kpo: NoStallingBonus::AMOUNT_KPO,
                home_fan_mod: 0,
                away_fan_mod: 0,
            },
            timeline_halves: HalfTimelineVm::all_from_domain(&[], &[]),
            mvps: vec![],
            injuries: vec![],
            performances: vec![],
            admin_bar: bar,
            unpublished_banner: None,
            publish_url: "/publish".to_string(),
            withdraw_validation_url: "/withdraw".to_string(),
            validation_widget_url: "/validation".to_string(),
            back_to_step5_url: "/step5".to_string(),
            competition_url: "/competition".to_string(),
            home_team_detail_url: "/team".to_string(),
            summary_paragraphs: vec![],
            validation: None,
            result,
            app_routes: routes,
        }
        .render()
        .unwrap()
    }

    /// La zone de correction qu'aurait un coach qui écrit.
    fn writer_bar() -> Option<AdminBarVm> {
        let zone = build_correction_zone(
            &CorrectionEligibility::Eligible,
            &TeamInfoDto::default(),
            &TeamInfoDto::default(),
            "/unpublish".to_string(),
        );
        AdminBarVm::build(Some(zone), None)
    }

    /// Un tiers n'écrit pas et n'administre pas : ni barre, ni « Corriger »,
    /// ni « Publier », ni bloc de validation — le résultat et le retour aux
    /// résultats seulement.
    #[test]
    fn a_third_party_reads_a_published_recap_without_writing() {
        let mut rtp = make_rtp();
        rtp.entry_mode = EntryMode::TeamEntry;
        let (published, _) = rtp.publish(CoachId::new());
        let source = RecapSource::from_published(&published);
        assert!(!source.validates_by_side);
        let html = recap_of(&source, false, AdminBarVm::build(None, None));
        for absent in [
            "ms-admin-bar",
            "Corriger le rapport",
            "/unpublish",
            "Publier",
        ] {
            assert!(!html.contains(absent), "{absent} : {html}");
        }
        for absent in ["ms-validation", "/validation", "/step5", "/publish"] {
            assert!(!html.contains(absent), "{absent} : {html}");
        }
        assert!(html.contains("Retour aux r&eacute;sultats"), "{html}");
    }

    /// Le témoin : la même page, pour qui écrit, montre bien « Corriger ».
    #[test]
    fn a_writer_sees_the_correction_on_the_same_recap() {
        let (published, _) = make_rtp().publish(CoachId::new());
        let source = RecapSource::from_published(&published);
        let html = recap_of(&source, true, writer_bar());
        assert!(html.contains("Corriger le rapport"), "{html}");
        assert!(html.contains("/unpublish"), "{html}");
    }
}

/// Carte 659-A : publier, en « Chacun son équipe », c'est valider son camp.
#[cfg(test)]
mod side_validation_tests {
    use super::*;
    use crate::app::match_report::domain::error::DomainError;
    use axum::extract::FromRequest;

    async fn form_of(body: &'static str, content_type: Option<&str>) -> Option<TeamSide> {
        let mut request = axum::http::Request::builder().method("POST");
        if let Some(ct) = content_type {
            request = request.header("content-type", ct);
        }
        let request = request.body(axum::body::Body::from(body)).unwrap();
        requested_side(Form::<PublishForm>::from_request(request, &()).await)
    }

    const FORM: Option<&str> = Some("application/x-www-form-urlencoded");

    /// Le camp de l'admin se lit ; un POST sans corps — le mode A — n'en
    /// demande aucun, et un camp illisible non plus.
    #[tokio::test]
    async fn the_requested_side_is_read_from_the_form() {
        assert_eq!(form_of("team_side=away", FORM).await, Some(TeamSide::Away));
        assert_eq!(form_of("", FORM).await, None);
        assert_eq!(form_of("", None).await, None);
        assert_eq!(form_of("team_side=both", FORM).await, None);
    }

    fn entry(mode: EntryMode) -> RecapAccess {
        RecapAccess {
            scope: PorteeRapport {
                competition_id: "c".into(),
                home_team_id: "h".into(),
                away_team_id: "a".into(),
            },
            entry: EntryScope {
                entry_mode: mode.as_str().to_string(),
                started_by: None,
            },
        }
    }

    /// Le mode A publie comme avant ; le mode B valide.
    #[test]
    fn only_team_entry_validates_by_side() {
        assert!(entry(EntryMode::TeamEntry).validates_by_side());
        assert!(!entry(EntryMode::SoloEntry).validates_by_side());
    }

    fn status(e: ValidateTeamSideError) -> StatusCode {
        validation_response(Err(e), "/recap").status()
    }

    /// Une validation renvoie là d'où elle vient ; un camp déjà validé est un
    /// 409, un après-match manquant un 422.
    #[test]
    fn a_validation_goes_back_and_a_frozen_side_is_a_409() {
        let ok = validation_response(Ok(ValidationStage::Published), "/recap");
        assert_eq!(ok.status(), StatusCode::SEE_OTHER);
        assert_eq!(ok.headers().get("location").unwrap(), "/recap");
        let frozen = DomainError::SideValidated(TeamSide::Home);
        assert_eq!(
            status(ValidateTeamSideError::Domain(frozen)),
            StatusCode::CONFLICT
        );
        let missing = DomainError::PostMatchMissing(TeamSide::Home);
        assert_eq!(
            status(ValidateTeamSideError::Domain(missing)),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    fn withdrawal_status(e: WithdrawTeamSideValidationError) -> StatusCode {
        withdrawal_response(Err(e), "/recap").status()
    }

    /// Carte 659-B : un retrait renvoie là d'où il vient ; un camp non validé
    /// est un 409, un rapport publié aussi.
    #[test]
    fn a_withdrawal_goes_back_and_each_refusal_has_its_status() {
        let ok = withdrawal_response(Ok(()), "/recap");
        assert_eq!(ok.status(), StatusCode::SEE_OTHER);
        assert_eq!(ok.headers().get("location").unwrap(), "/recap");
        use WithdrawTeamSideValidationError as E;
        let not_validated = DomainError::SideNotValidated(TeamSide::Away);
        let cases = [
            (E::Domain(not_validated), StatusCode::CONFLICT),
            (E::Conflict, StatusCode::CONFLICT),
            (E::NotFound, StatusCode::NOT_FOUND),
            (E::NotInCompatibleState, StatusCode::CONFLICT),
            (E::Internal("x".into()), StatusCode::INTERNAL_SERVER_ERROR),
        ];
        for (error, expected) in cases {
            assert_eq!(withdrawal_status(error), expected);
        }
    }

    #[test]
    fn each_validation_refusal_has_its_status() {
        assert_eq!(
            status(ValidateTeamSideError::Conflict),
            StatusCode::CONFLICT
        );
        assert_eq!(
            status(ValidateTeamSideError::NotFound),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            status(ValidateTeamSideError::NotInCompatibleState),
            StatusCode::CONFLICT
        );
        assert_eq!(
            status(ValidateTeamSideError::Internal("x".into())),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}

/// Carte 659-C : le bloc des validations, rechargé en direct.
#[cfg(test)]
mod validation_widget_tests {
    use super::*;
    use crate::app::match_report::domain::value_objects::{
        FanFactorMod, MatchGain, NoStallingBonuses,
    };
    use crate::app::match_report::io::web::view_models::{SideValidationVm, ValidateButtonVm};
    use crate::app::match_report::use_cases::test_doubles::pre_match;
    use crate::app::shared_kernel::identity::ids::CoachId;

    fn ready(mode: EntryMode) -> MatchReportReadyToPublish {
        let mut pm = pre_match();
        pm.entry_mode = mode;
        let gain = MatchGain::try_new(40).unwrap();
        let fan = FanFactorMod::try_new(0).unwrap();
        let bonuses = NoStallingBonuses::default();
        MatchReportReadyToPublish::from_pre_match(&pm, gain, gain, bonuses, fan, fan, None, None)
    }

    fn kind(state: &MatchReportState) -> Result<&'static str, StatusCode> {
        validation_widget_of(state).map(|widget| match widget {
            ValidationWidget::Panel(_) => "panel",
            ValidationWidget::Refresh => "refresh",
            ValidationWidget::Nothing => "nothing",
        })
    }

    /// Prêt à publier en « Chacun son équipe » : le bloc ; en « Je saisis
    /// tout », rien.
    #[test]
    fn a_ready_team_entry_report_renders_the_panel() {
        let team = MatchReportState::ReadyToPublish(ready(EntryMode::TeamEntry));
        assert_eq!(kind(&team), Ok("panel"));
        let solo = MatchReportState::ReadyToPublish(ready(EntryMode::SoloEntry));
        assert_eq!(kind(&solo), Ok("nothing"));
    }

    /// À la publication, la page entière se recharge : le widget le dit par
    /// `HX-Refresh`.
    #[test]
    fn a_published_report_reloads_the_whole_page() {
        let (published, _) = ready(EntryMode::TeamEntry).publish(CoachId::new());
        assert_eq!(kind(&MatchReportState::Published(published)), Ok("refresh"));
        let response = refresh();
        assert_eq!(response.headers().get("HX-Refresh").unwrap(), "true");
    }

    #[test]
    fn a_report_without_recap_is_refused_like_the_recap() {
        let pm = MatchReportState::PreMatch(pre_match());
        assert_eq!(kind(&pm), Err(StatusCode::NOT_FOUND));
    }

    fn panel(validated: bool) -> ValidationPanelVm {
        ValidationPanelVm {
            sides: vec![SideValidationVm {
                team_side: "away",
                team_name: "London Rats".into(),
                validated,
                validated_by: validated.then(|| "Morgane".to_string()),
                withdraw_label: validated.then_some("Retirer ma validation"),
            }],
            buttons: vec![ValidateButtonVm {
                team_side: "home",
                label: "Valider les Nains et publier".into(),
            }],
        }
    }

    fn render(validation: ValidationPanelVm, can_write: bool) -> String {
        RecapValidationWidgetTemplate {
            validation: Some(validation),
            can_write,
            publish_url: "/publish".into(),
            withdraw_validation_url: "/withdraw".into(),
            back_to_step5_url: "/step5".into(),
        }
        .render()
        .unwrap()
    }

    /// Le bloc rendu seul porte les validations et les boutons, comme le
    /// récapitulatif les rendait.
    #[test]
    fn the_widget_shows_validations_and_buttons() {
        let html = render(panel(true), true);
        assert!(html.contains(r#"hx-disinherit="*""#), "{html}");
        assert!(html.contains("par Morgane"), "{html}");
        assert!(html.contains("Retirer ma validation"), "{html}");
        assert!(html.contains("Valider les Nains et publier"), "{html}");
        assert!(html.contains(r#"action="/publish""#), "{html}");
        let waiting = render(panel(false), true);
        assert!(waiting.contains("valider"), "{waiting}");
        assert!(!waiting.contains("Retirer ma validation"), "{waiting}");
    }

    /// Qui ne peut pas écrire lit les validations, sans bouton.
    #[test]
    fn a_reader_gets_no_button() {
        let html = render(panel(true), false);
        assert!(html.contains("par Morgane"), "{html}");
        assert!(!html.contains(r#"action="/publish""#), "{html}");
    }
}
