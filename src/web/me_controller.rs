//! La page « Moi » (carte 681) — le compte du coach, dans un espace.
//!
//! **Page de l'hôte** : elle ne lit qu'un BC, `spaces`, pour le nom de l'espace
//! courant ; le pseudonyme vient de la session. La liste des espaces est le
//! widget de `spaces` (carte 680), que la page compose sans le connaître.
//!
//! Le nom de l'espace est cherché parmi les espaces **du coach** : un espace
//! dont il n'est pas membre n'en fait pas partie, et la page rend `404`.
//! `space_scope` ne contrôle que l'appartenance des ressources à l'espace, pas
//! celle du coach — c'est donc cette lecture qui ferme la porte.

use crate::app::auth::auth_backend::AuthSession;
use crate::app::routes::AppRoutes;
use crate::app::shared_kernel::identity::coach_name::CoachName;
use crate::app::shared_kernel::identity::ids::{CoachId, SpaceId};
use crate::app::spaces::domain::space_repository_port::space_repository_port::{
    ISpaceRepository, SpaceRepositoryError, SpaceSummary,
};
use crate::state::AppState;
use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};

/// L'en-tête de la page : qui est le coach, et dans quel espace.
pub struct IdentityVm {
    pub coach_name: String,
    pub initial: String,
    pub space_name: String,
}

#[derive(Template)]
#[template(path = "me-page.html")]
pub struct MePageTemplate {
    pub app_routes: AppRoutes,
    pub space_id: String,
    pub identity: IdentityVm,
}

impl IntoResponse for MePageTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => {
                tracing::error!("me page render: {e}");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

/// L'initiale de l'avatar : la première lettre du pseudonyme, en capitale.
fn initial_of(coach_name: &CoachName) -> String {
    coach_name
        .to_string()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default()
}

/// Comparé en identifiants et non en chaînes : la casse d'un ULID ne compte pas.
fn is_space(summary: &SpaceSummary, space_id: &SpaceId) -> bool {
    SpaceId::try_new(&summary.id).is_ok_and(|id| id == *space_id)
}

/// Le nom de l'espace parmi ceux du coach ; `None` s'il n'en est pas membre.
async fn current_space_name(
    spaces: &dyn ISpaceRepository,
    coach_id: &CoachId,
    space_id: &SpaceId,
) -> Result<Option<String>, SpaceRepositoryError> {
    let mine = spaces.find_by_coach_id(coach_id).await?;
    Ok(mine
        .into_iter()
        .find(|s| is_space(s, space_id))
        .map(|s| s.name))
}

fn build_page(space_id: String, coach_name: &CoachName, space_name: String) -> MePageTemplate {
    MePageTemplate {
        app_routes: AppRoutes::default(),
        space_id,
        identity: IdentityVm {
            coach_name: coach_name.to_string(),
            initial: initial_of(coach_name),
            space_name,
        },
    }
}

/// Le statut d'une lecture sans nom d'espace : inconnu du coach, ou dépôt en
/// erreur.
fn refusal(read: Result<Option<String>, SpaceRepositoryError>) -> Result<String, StatusCode> {
    match read {
        Ok(Some(name)) => Ok(name),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(e) => {
            tracing::error!("me page, espaces du coach : {e}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub async fn get_me_page(
    auth_session: AuthSession,
    State(state): State<AppState>,
    Path(raw_space_id): Path<String>,
) -> Response {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(space_id) = SpaceId::try_new(&raw_space_id) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let repository = state.spaces.space_repository.as_ref();
    let read = current_space_name(repository, &user.id, &space_id).await;
    match refusal(read) {
        Ok(name) => build_page(raw_space_id, &user.coach_name, name).into_response(),
        Err(status) => status.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shared_kernel::identity::authorization::SpaceProfile;
    use crate::app::shared_kernel::identity::ids::CloudinaryImage;
    use crate::app::spaces::domain::space::Space;
    use crate::app::spaces::domain::space_repository_port::space_repository_port::{
        CandidateRow, SpaceMemberRow,
    };
    use async_trait::async_trait;

    const SPACE: &str = "01HZY00000000000000000000A";
    const OTHER: &str = "01HZY00000000000000000000B";

    /// Ne sait que lister les espaces du coach — seule lecture de la page.
    struct CoachSpaces(Result<Vec<(&'static str, &'static str)>, ()>);

    fn summary(id: &str, name: &str) -> SpaceSummary {
        SpaceSummary {
            id: id.to_string(),
            name: name.to_string(),
            logo: CloudinaryImage::try_new("https://res.cloudinary.com/demo/logo.png").unwrap(),
        }
    }

    #[async_trait]
    impl ISpaceRepository for CoachSpaces {
        async fn find_by_coach_id(
            &self,
            _: &CoachId,
        ) -> Result<Vec<SpaceSummary>, SpaceRepositoryError> {
            match &self.0 {
                Ok(rows) => Ok(rows.iter().map(|(i, n)| summary(i, n)).collect()),
                Err(()) => Err(SpaceRepositoryError::Database("panne".into())),
            }
        }
        async fn save(&self, _: &Space) -> Result<(), SpaceRepositoryError> {
            unimplemented!()
        }
        async fn add_member(
            &self,
            _: &SpaceId,
            _: &CoachId,
            _: &SpaceProfile,
        ) -> Result<(), SpaceRepositoryError> {
            unimplemented!()
        }
        async fn join_spaces(
            &self,
            _: &[SpaceId],
            _: &CoachId,
        ) -> Result<(), SpaceRepositoryError> {
            unimplemented!()
        }
        async fn find_by_id(&self, _: &SpaceId) -> Result<Option<Space>, SpaceRepositoryError> {
            unimplemented!()
        }
        async fn find_member_profile(
            &self,
            _: &CoachId,
            _: &SpaceId,
        ) -> Result<Option<SpaceProfile>, SpaceRepositoryError> {
            unimplemented!()
        }
        async fn find_all(&self) -> Result<Vec<SpaceSummary>, SpaceRepositoryError> {
            unimplemented!()
        }
        async fn list_members_with_profile(
            &self,
            _: &SpaceId,
        ) -> Result<Vec<SpaceMemberRow>, SpaceRepositoryError> {
            unimplemented!()
        }
        async fn update_member_profile(
            &self,
            _: &SpaceId,
            _: &CoachId,
            _: &SpaceProfile,
        ) -> Result<(), SpaceRepositoryError> {
            unimplemented!()
        }
        async fn delete_member(
            &self,
            _: &SpaceId,
            _: &CoachId,
        ) -> Result<(), SpaceRepositoryError> {
            unimplemented!()
        }
        async fn search_platform_coaches(
            &self,
            _: &SpaceId,
            _: &str,
            _: i64,
        ) -> Result<Vec<CandidateRow>, SpaceRepositoryError> {
            unimplemented!()
        }
    }

    fn id(s: &str) -> SpaceId {
        SpaceId::try_new(s).unwrap()
    }

    fn name(s: &str) -> CoachName {
        CoachName::try_new(s).unwrap()
    }

    fn render() -> String {
        build_page(SPACE.into(), &name("yann"), "Tribu Celtique".into())
            .render()
            .unwrap()
    }

    // --- initial_of ---

    #[test]
    fn l_initiale_est_la_premiere_lettre_en_capitale() {
        assert_eq!(initial_of(&name("yann")), "Y");
        assert_eq!(initial_of(&name("Bagouze")), "B");
    }

    #[test]
    fn l_initiale_d_un_pseudonyme_accentue_garde_son_accent() {
        assert_eq!(initial_of(&name("émile")), "É");
    }

    // --- is_space ---

    #[test]
    fn l_espace_se_reconnait_a_son_identifiant() {
        assert!(is_space(&summary(SPACE, "A"), &id(SPACE)));
        assert!(!is_space(&summary(OTHER, "B"), &id(SPACE)));
    }

    #[test]
    fn l_espace_se_reconnait_quelle_que_soit_la_casse() {
        assert!(is_space(&summary(&SPACE.to_lowercase(), "A"), &id(SPACE)));
    }

    // --- current_space_name ---

    #[tokio::test]
    async fn le_nom_est_celui_de_l_espace_du_coach() {
        let repo = CoachSpaces(Ok(vec![(OTHER, "Condate"), (SPACE, "Tribu")]));
        let read = current_space_name(&repo, &CoachId::new(), &id(SPACE)).await;
        assert_eq!(read.unwrap(), Some("Tribu".to_string()));
    }

    #[tokio::test]
    async fn un_espace_dont_le_coach_n_est_pas_membre_n_a_pas_de_nom() {
        let repo = CoachSpaces(Ok(vec![(OTHER, "Condate")]));
        let read = current_space_name(&repo, &CoachId::new(), &id(SPACE)).await;
        assert_eq!(read.unwrap(), None);
    }

    #[tokio::test]
    async fn une_panne_du_depot_remonte() {
        let repo = CoachSpaces(Err(()));
        let read = current_space_name(&repo, &CoachId::new(), &id(SPACE)).await;
        assert!(read.is_err());
    }

    // --- refusal ---

    #[test]
    fn un_nom_lu_passe() {
        assert_eq!(refusal(Ok(Some("Tribu".into()))), Ok("Tribu".to_string()));
    }

    #[test]
    fn un_espace_etranger_rend_404() {
        assert_eq!(refusal(Ok(None)), Err(StatusCode::NOT_FOUND));
    }

    #[test]
    fn une_panne_rend_500() {
        let err = SpaceRepositoryError::Database("panne".into());
        assert_eq!(refusal(Err(err)), Err(StatusCode::INTERNAL_SERVER_ERROR));
    }

    // --- build_page et le rendu ---

    #[test]
    fn la_page_porte_l_identite_du_coach() {
        let page = build_page(SPACE.into(), &name("yann"), "Tribu Celtique".into());
        assert_eq!(page.space_id, SPACE);
        assert_eq!(page.identity.coach_name, "yann");
        assert_eq!(page.identity.initial, "Y");
        assert_eq!(page.identity.space_name, "Tribu Celtique");
    }

    #[test]
    fn le_rendu_montre_le_pseudonyme_l_initiale_et_l_espace() {
        let html = render();
        assert!(html.contains(">yann<"), "{html}");
        assert!(html.contains(">Y<"), "{html}");
        assert!(html.contains("Coach · Tribu Celtique"), "{html}");
    }

    #[test]
    fn le_rendu_mene_a_la_creation_d_equipe_comme_le_menu() {
        let html = render();
        let draft = AppRoutes::default().team_creation.draft_team(SPACE);
        assert!(html.contains("Créer une équipe"));
        assert!(html.contains("Choisir un roster et recruter ses joueurs"));
        assert!(html.contains(&format!("hx-get=\"{draft}\"")), "{html}");
        assert!(html.contains("hx-select=\"#app-content\""));
        assert!(html.contains("hx-push-url=\"true\""));
    }

    #[test]
    fn le_rendu_charge_le_widget_des_espaces_avec_l_espace_courant() {
        let html = render();
        let widget = AppRoutes::default().spaces.spaces_list(SPACE);
        assert!(html.contains(&format!("hx-get=\"{widget}\"")), "{html}");
        assert!(html.contains("hx-trigger=\"load\""));
        assert!(html.contains("hx-disinherit=\"*\""));
    }

    #[test]
    fn le_rendu_propose_la_deconnexion() {
        let html = render();
        let logout = AppRoutes::default().auth.logout();
        assert!(html.contains(&format!("href=\"{logout}\"")), "{html}");
        assert!(html.contains("btn btn-outline"));
    }

    #[test]
    fn le_rendu_suit_l_ordre_de_la_maquette() {
        let html = render();
        let at = |s: &str| html.find(s).unwrap_or_else(|| panic!("{s} absent"));
        assert!(at("Coach · ") < at("Mes équipes"));
        assert!(at("Mes équipes") < at("Mes espaces"));
        assert!(at("Mes espaces") < at("Se déconnecter"));
    }

    #[test]
    fn le_rendu_n_a_ni_administration_ni_style_inline() {
        let html = render();
        assert!(!html.contains("Administration"));
        assert!(!html.contains("style="));
    }
}
