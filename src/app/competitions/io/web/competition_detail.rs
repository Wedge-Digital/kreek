use crate::app::auth::auth_backend::AuthSession;
use crate::app::competitions::use_cases::competition_admin_access_service::peut_administrer;
use crate::app::routes::AppRoutes;
use crate::app::shared_kernel::bloodbowl::ids::{CompetitionId, SeasonId};
use crate::app::shared_kernel::identity::ids::SpaceId;
use crate::state::AppState;
use askama::Template;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};

use crate::app::shared_kernel::identity::cloudinary;
use crate::common::initials::initials;

// ── Full-page template ────────────────────────────────────────────────────────

#[derive(Template)]
#[template(path = "competition-detail.html")]
pub struct CompetitionDetailTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub competition_id: String,
    pub season_id: String,
    pub competition_name: String,
    pub competition_logo: Option<String>,
    pub competition_initials: String,
    pub season_name: String,
    pub admin_names: Vec<String>,
    pub is_admin: bool,
    pub hors_calendrier_interdit: bool,
    pub active_tab: &'static str,
}

impl IntoResponse for CompetitionDetailTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

// ── Fragment templates ────────────────────────────────────────────────────────

#[derive(Template)]
#[template(path = "competition-tab-standings.html")]
pub struct StandingsTabTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub competition_id: String,
    pub season_id: String,
}

#[derive(Template)]
#[template(path = "competition-tab-detailed-standings.html")]
pub struct DetailedStandingsTabTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub competition_id: String,
    pub season_id: String,
}

#[derive(Template)]
#[template(path = "competition-tab-teams.html")]
pub struct TeamsTabTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub season_id: String,
}

/// L'onglet Statistiques n'accueille que le widget de `match_report`, qui
/// calcule et rend lui-même les tableaux de la saison (carte 474).
#[derive(Template)]
#[template(path = "competition-tab-stats.html")]
pub struct StatsTabTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub season_id: String,
}

impl IntoResponse for StandingsTabTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(h) => Html(h).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}
impl IntoResponse for DetailedStandingsTabTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(h) => Html(h).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}
impl IntoResponse for TeamsTabTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(h) => Html(h).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}
impl IntoResponse for StatsTabTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(h) => Html(h).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

// ── Shared loader ─────────────────────────────────────────────────────────────

pub(crate) struct PageBase {
    pub(crate) competition_name: String,
    pub(crate) competition_logo: Option<String>,
    pub(crate) competition_initials: String,
    pub(crate) season_name: String,
    pub(crate) admin_names: Vec<String>,
    pub(crate) admin_ids: Vec<String>,
    /// Vrai dès qu'**une** compétition de l'espace interdit les matchs hors
    /// calendrier (carte 550). Porté par `PageBase` et non passé à `full_page` :
    /// sept appelants s'en servent, et la lecture est déjà faite ici, en async.
    ///
    /// La règle est celle de l'espace et non celle de cette compétition, parce
    /// que le bouton mène à `new_match_report(space_id)` — un formulaire où le
    /// coach choisit lui-même la compétition.
    pub(crate) hors_calendrier_interdit: bool,
}

pub(crate) async fn load_page_base(
    cid: &CompetitionId,
    sid: &SeasonId,
    state: &AppState,
    competition_id: &str,
    space_id: &str,
) -> Result<PageBase, Response> {
    let comp_repo = state.competitions.competition_repository.as_ref();
    let season_repo = state.competitions.season_repository.as_ref();

    let (base_info, season_info) = tokio::join!(
        comp_repo.find_base_info(cid),
        season_repo.find_base_info(sid),
    );

    let base = match base_info {
        Ok(Some(b)) => b,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(e) => {
            tracing::error!("competition_detail find_base_info {competition_id}: {e}");
            return Err(StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    };

    let season_name = match season_info {
        Ok(Some(s)) => s.name,
        Ok(None) => String::new(),
        Err(e) => {
            tracing::warn!("competition_detail find_base_info season {sid}: {e}");
            String::new()
        }
    };
    let competition_initials = initials(&base.name);

    let competition_logo = base
        .logo
        .map(|url| cloudinary::transform(&url, "c_fill,w_200,h_200,q_auto,f_auto"));

    Ok(PageBase {
        competition_name: base.name,
        competition_logo,
        competition_initials,
        season_name,
        admin_names: base.admin_names,
        admin_ids: base.admin_ids,
        hors_calendrier_interdit: state.hors_calendrier.un_espace_interdit(space_id).await,
    })
}

/// Traduit l'`AuthSession` et le chemin en les termes du service d'accès.
///
/// Un visiteur anonyme, ou un identifiant que le chemin a mal formé, n'ouvre
/// rien : dans les deux cas la question ne se pose pas, et la réponse est non.
async fn peut_administrer_cette_competition(
    auth_session: &AuthSession,
    space_id: &str,
    competition_id: &str,
    state: &AppState,
) -> bool {
    let Some(user) = auth_session.user.as_ref() else {
        return false;
    };
    let Ok(space) = SpaceId::try_new(space_id) else {
        return false;
    };
    let Ok(competition) = CompetitionId::try_new(competition_id) else {
        return false;
    };
    peut_administrer(
        state.competitions.admin_access.as_ref(),
        &user.id,
        &space,
        &competition,
    )
    .await
}

/// Le droit d'administrer est **calculé ici**, jamais reçu en paramètre.
///
/// Il l'était, et six des sept appelants passaient `false` en dur — le bouton
/// d'administration disparaissait dès qu'on entrait par un onglet, y compris
/// pour qui l'administrait (carte 544). Le rendre inexprimable par la
/// signature confie le verrou au compilateur : un huitième onglet ajouté
/// demain naîtra gardé.
pub(crate) async fn full_page(
    pb: PageBase,
    space_id: String,
    competition_id: String,
    season_id: String,
    active_tab: &'static str,
    auth_session: &AuthSession,
    state: &AppState,
) -> Response {
    let is_admin =
        peut_administrer_cette_competition(auth_session, &space_id, &competition_id, state).await;
    CompetitionDetailTemplate {
        app_routes: AppRoutes::default(),
        space_id,
        competition_id,
        season_id,
        competition_name: pb.competition_name,
        competition_logo: pb.competition_logo,
        competition_initials: pb.competition_initials,
        season_name: pb.season_name,
        admin_names: pb.admin_names,
        hors_calendrier_interdit: pb.hors_calendrier_interdit,
        is_admin,
        active_tab,
    }
    .into_response()
}

// ── Handlers ──────────────────────────────────────────────────────────────────

pub async fn get_competition_detail(
    auth_session: AuthSession,
    Path((space_id, competition_id, season_id)): Path<(String, String, String)>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let cid = match CompetitionId::try_new(&competition_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let sid = match SeasonId::try_new(&season_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };

    let pb = match load_page_base(&cid, &sid, &state, &competition_id, &space_id).await {
        Ok(v) => v,
        Err(r) => return r,
    };

    full_page(
        pb,
        space_id,
        competition_id,
        season_id,
        "standings",
        &auth_session,
        &state,
    )
    .await
}

pub async fn get_tab_standings(
    Path((space_id, competition_id, season_id)): Path<(String, String, String)>,
    auth_session: AuthSession,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !crate::web::htmx::veut_la_page_entiere(&headers) {
        return StandingsTabTemplate {
            app_routes: AppRoutes::default(),
            space_id,
            competition_id,
            season_id,
        }
        .into_response();
    }
    let cid = match CompetitionId::try_new(&competition_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let sid = match SeasonId::try_new(&season_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let pb = match load_page_base(&cid, &sid, &state, &competition_id, &space_id).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    full_page(
        pb,
        space_id,
        competition_id,
        season_id,
        "standings",
        &auth_session,
        &state,
    )
    .await
}

pub async fn get_tab_detailed_standings(
    Path((space_id, competition_id, season_id)): Path<(String, String, String)>,
    auth_session: AuthSession,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !crate::web::htmx::veut_la_page_entiere(&headers) {
        return DetailedStandingsTabTemplate {
            app_routes: AppRoutes::default(),
            space_id,
            competition_id,
            season_id,
        }
        .into_response();
    }
    let cid = match CompetitionId::try_new(&competition_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let sid = match SeasonId::try_new(&season_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let pb = match load_page_base(&cid, &sid, &state, &competition_id, &space_id).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    full_page(
        pb,
        space_id,
        competition_id,
        season_id,
        "detailed-standings",
        &auth_session,
        &state,
    )
    .await
}

pub async fn get_tab_teams(
    Path((space_id, competition_id, season_id)): Path<(String, String, String)>,
    auth_session: AuthSession,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !crate::web::htmx::veut_la_page_entiere(&headers) {
        return TeamsTabTemplate {
            app_routes: AppRoutes::default(),
            space_id,
            season_id,
        }
        .into_response();
    }
    let cid = match CompetitionId::try_new(&competition_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let sid = match SeasonId::try_new(&season_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let pb = match load_page_base(&cid, &sid, &state, &competition_id, &space_id).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    full_page(
        pb,
        space_id,
        competition_id,
        season_id,
        "teams",
        &auth_session,
        &state,
    )
    .await
}

pub async fn get_tab_stats(
    Path((space_id, competition_id, season_id)): Path<(String, String, String)>,
    auth_session: AuthSession,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !crate::web::htmx::veut_la_page_entiere(&headers) {
        return StatsTabTemplate {
            app_routes: AppRoutes::default(),
            space_id,
            season_id,
        }
        .into_response();
    }
    let cid = match CompetitionId::try_new(&competition_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let sid = match SeasonId::try_new(&season_id) {
        Ok(id) => id,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let pb = match load_page_base(&cid, &sid, &state, &competition_id, &space_id).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    full_page(
        pb,
        space_id,
        competition_id,
        season_id,
        "stats",
        &auth_session,
        &state,
    )
    .await
}
