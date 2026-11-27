use crate::app::auth::auth_backend::AuthSession;
use crate::app::shared_kernel::identity::ids::SpaceId;
use crate::app::spaces::context::SpacesContext;
use crate::app::spaces::domain::space_repository_port::space_repository_port::SpaceSummary;
use crate::app::spaces::io::web::host_layout::ISpacesHostLayout;
use crate::app::spaces::routes::Routes;
use askama::Template;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

/// Une ligne de la liste : un espace du coach.
pub struct SpaceRowVm {
    pub name: String,
    pub logo: String,
    pub home_url: String,
    pub is_current: bool,
}

#[derive(Template)]
#[template(path = "widgets/spaces-list.html")]
pub struct SpacesList {
    pub routes: Routes,
    pub content_target: String,
    pub spaces: Vec<SpaceRowVm>,
}

impl IntoResponse for SpacesList {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

/// `current` est posé dans l'URL par la page hôte. Un identifiant mal formé
/// est refusé par l'extracteur (400) ; un identifiant bien formé qui n'est pas
/// un espace du coach ne marque simplement aucune ligne.
#[derive(Deserialize, Default)]
pub struct SpacesListQuery {
    pub current: Option<SpaceId>,
}

/// Contrairement au tiroir, l'espace courant n'est pas déduit de la page
/// affichée : la page hôte le désigne. Il se reconnaît donc sur la page « Moi »,
/// qui n'est l'accueil d'aucun espace.
fn is_current(space: &SpaceSummary, current: Option<&SpaceId>) -> bool {
    current.is_some_and(|c| SpaceId::try_new(&space.id).is_ok_and(|id| id == *c))
}

fn to_row(
    space: SpaceSummary,
    current: Option<&SpaceId>,
    host_layout: &dyn ISpacesHostLayout,
) -> SpaceRowVm {
    SpaceRowVm {
        is_current: is_current(&space, current),
        home_url: host_layout.space_home(&space.id),
        logo: space.logo.thumbnail(100, 100),
        name: space.name,
    }
}

fn build_widget(
    spaces: Vec<SpaceSummary>,
    current: Option<&SpaceId>,
    host_layout: &dyn ISpacesHostLayout,
) -> SpacesList {
    SpacesList {
        routes: Routes,
        content_target: host_layout.content_target(),
        spaces: spaces
            .into_iter()
            .map(|s| to_row(s, current, host_layout))
            .collect(),
    }
}

pub async fn get_spaces_list(
    auth_session: AuthSession,
    State(ctx): State<SpacesContext>,
    Query(query): Query<SpacesListQuery>,
) -> impl IntoResponse {
    let Some(user) = auth_session.user else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let spaces = ctx
        .space_repository
        .find_by_coach_id(&user.id)
        .await
        .unwrap_or_default();
    build_widget(spaces, query.current.as_ref(), ctx.host_layout.as_ref()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shared_kernel::identity::ids::CloudinaryImage;
    use crate::app::spaces::io::web::host_layout::{CoachPrefill, UploadField};

    const CURRENT: &str = "01HZY00000000000000000000A";
    const OTHER: &str = "01HZY00000000000000000000B";
    const FOREIGN: &str = "01HZY00000000000000000000C";

    struct FakeHostLayout;

    impl ISpacesHostLayout for FakeHostLayout {
        fn coach_creation_widget(&self, _: CoachPrefill<'_>) -> String {
            unimplemented!("la liste ne rend aucun formulaire")
        }
        fn space_url(&self, space_id: &str) -> String {
            format!("https://hote.test/espace/{space_id}")
        }
        fn app_url(&self) -> String {
            "https://hote.test".to_string()
        }
        fn password_reset_action(&self) -> String {
            unimplemented!("la liste ne réinitialise aucun mot de passe")
        }
        fn wrap_page(&self, _content: String) -> Response {
            unimplemented!("la liste ne rend jamais de page complète")
        }
        fn content_target(&self) -> String {
            "#app-content".to_string()
        }
        fn space_home(&self, space_id: &str) -> String {
            // Volontairement quelconque : ce BC ne connaît pas la forme de
            // l'accueil, il rend la chaîne que l'hôte lui donne.
            format!("/hote/{space_id}/accueil")
        }
        fn unauthenticated_redirect(&self) -> String {
            "/auth".to_string()
        }
        fn upload_widget(&self, _field: UploadField<'_>) -> String {
            unimplemented!("la liste n'affiche aucun champ d'upload")
        }
    }

    fn space(id: &str, name: &str) -> SpaceSummary {
        SpaceSummary {
            id: id.to_string(),
            name: name.to_string(),
            logo: CloudinaryImage::try_new("https://res.cloudinary.com/demo/logo.png").unwrap(),
        }
    }

    fn id(s: &str) -> SpaceId {
        SpaceId::try_new(s).unwrap()
    }

    fn render(current: Option<&SpaceId>) -> String {
        let spaces = vec![
            space(CURRENT, "Tribu Celtique"),
            space(OTHER, "Ligue de Condate"),
        ];
        build_widget(spaces, current, &FakeHostLayout)
            .render()
            .unwrap()
    }

    fn query(uri: &str) -> Option<SpacesListQuery> {
        let uri: axum::http::Uri = uri.parse().unwrap();
        Query::<SpacesListQuery>::try_from_uri(&uri)
            .ok()
            .map(|q| q.0)
    }

    #[test]
    fn la_requete_lit_l_espace_courant_dans_l_url() {
        let q = query(&Routes.spaces_list(CURRENT)).unwrap();
        assert_eq!(q.current, Some(id(CURRENT)));
    }

    #[test]
    fn la_requete_sans_current_ne_designe_aucun_espace() {
        assert!(query("/app/spaces/list").unwrap().current.is_none());
    }

    #[test]
    fn la_requete_refuse_un_current_mal_forme() {
        assert!(query("/app/spaces/list?current=pas-un-id").is_none());
    }

    #[test]
    fn l_espace_designe_est_courant() {
        assert!(is_current(&space(CURRENT, "A"), Some(&id(CURRENT))));
    }

    #[test]
    fn l_espace_courant_se_reconnait_quelle_que_soit_la_casse() {
        let lower = CURRENT.to_lowercase();
        assert!(is_current(&space(&lower, "A"), Some(&id(CURRENT))));
    }

    #[test]
    fn un_autre_espace_n_est_pas_courant() {
        assert!(!is_current(&space(OTHER, "B"), Some(&id(CURRENT))));
    }

    #[test]
    fn sans_current_aucun_espace_n_est_courant() {
        assert!(!is_current(&space(CURRENT, "A"), None));
    }

    #[test]
    fn la_ligne_mene_a_l_accueil_fourni_par_l_hote() {
        let row = to_row(space(OTHER, "B"), Some(&id(CURRENT)), &FakeHostLayout);
        assert_eq!(row.home_url, format!("/hote/{OTHER}/accueil"));
        assert_eq!(row.name, "B");
        assert!(!row.is_current);
    }

    #[test]
    fn la_ligne_de_l_espace_courant_est_marquee() {
        let row = to_row(space(CURRENT, "A"), Some(&id(CURRENT)), &FakeHostLayout);
        assert!(row.is_current);
    }

    #[test]
    fn un_current_etranger_ne_marque_aucune_ligne() {
        let widget = build_widget(
            vec![space(CURRENT, "A"), space(OTHER, "B")],
            Some(&id(FOREIGN)),
            &FakeHostLayout,
        );
        assert!(widget.spaces.iter().all(|s| !s.is_current));
    }

    #[test]
    fn le_widget_cible_la_zone_de_contenu_de_l_hote() {
        let widget = build_widget(vec![], None, &FakeHostLayout);
        assert_eq!(widget.content_target, "#app-content");
        assert!(widget.spaces.is_empty());
    }

    #[test]
    fn le_rendu_marque_l_espace_courant_sans_lien() {
        let html = render(Some(&id(CURRENT)));
        assert_eq!(html.matches("Espace courant").count(), 1);
        assert_eq!(html.matches("mb-row--current").count(), 1);
        assert!(!html.contains(&format!("/hote/{CURRENT}/accueil")));
    }

    #[test]
    fn le_rendu_mene_les_autres_espaces_a_leur_accueil() {
        let html = render(Some(&id(CURRENT)));
        assert!(html.contains(&format!("hx-get=\"/hote/{OTHER}/accueil\"")));
        assert!(html.contains("space:changed"));
    }

    #[test]
    fn le_rendu_sans_current_lie_tous_les_espaces() {
        let html = render(None);
        assert!(!html.contains("Espace courant"));
        assert!(html.contains(&format!("hx-get=\"/hote/{CURRENT}/accueil\"")));
    }

    #[test]
    fn le_rendu_finit_par_rechercher_puis_creer_une_ligue() {
        let html = render(None);
        let search = html.find("Rechercher une ligue").unwrap();
        let create = html.find("Créer une ligue").unwrap();
        assert!(search < create);
        assert!(html.contains(&format!("hx-get=\"{}\"", Routes.space_all())));
        assert!(html.contains(&format!("hx-get=\"{}\"", Routes.register_space())));
    }

    #[test]
    fn le_rendu_isole_le_widget_de_la_page_hote() {
        assert!(render(None).contains("hx-disinherit=\"*\""));
    }
}
