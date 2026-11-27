use crate::app::auth::auth_backend::AuthSession;
use crate::app::routes::AppRoutes;
use crate::app::shared_kernel::bloodbowl::admin_access::is_admin;
use crate::app::shared_kernel::identity::ids::SpaceId;
use crate::state::AppState;
use askama::Template;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActiveSection {
    /// L'accueil de l'espace et ses articles (carte 682).
    Home,
    Competitions,
    MatchReport,
    /// « Mes matchs » (carte 677) : la page de l'onglet mobile « Matchs ».
    MyMatches,
    /// La création d'une équipe (`team/create`) et sa construction
    /// (`team/{id}/build`).
    CreateTeam,
    MyTeams,
    /// La fiche d'une équipe : `team/{id}/detail` (BC `team_creation`), et
    /// `teams/{id}` avec ses sous-pages — trésorerie, matchs… (BC `teams`).
    /// Distinguée de la construction depuis la carte 682, elle allume
    /// « Mes équipes ».
    TeamDetail,
    /// La page « Moi » du coach (carte 681).
    Me,
}

#[derive(Template, Default)]
#[template(path = "app-menu.html")]
pub struct AppMenu {
    pub app_routes: AppRoutes,
    pub space_name: Option<String>,
    pub space_id: Option<String>,
    pub space_logo: Option<String>,
    pub active_section: Option<ActiveSection>,
    /// Gouverne l'entrée « Administration ».
    pub peut_administrer: bool,
    /// Cache « Saisir un Match » du sous-menu desktop (carte 550). L'onglet
    /// mobile, lui, mène désormais à « Mes matchs » et reste visible : c'est
    /// la page qui masque « Nouveau match » (carte 677).
    pub hors_calendrier_interdit: bool,
}

impl AppMenu {
    /// L'onglet mobile « Accueil » (carte 682).
    fn home_active(&self) -> bool {
        matches!(self.active_section, Some(ActiveSection::Home))
    }

    /// L'entrée « Les Compétitions » de la barre latérale, et l'onglet mobile
    /// « Ligue » (carte 682).
    fn competitions_active(&self) -> bool {
        matches!(self.active_section, Some(ActiveSection::Competitions))
    }

    /// L'onglet mobile « Matchs » : sur « Mes matchs », et sur la saisie d'un
    /// match, que l'ancien onglet « Match » couvrait (carte 677).
    fn my_matches_active(&self) -> bool {
        matches!(
            self.active_section,
            Some(ActiveSection::MyMatches | ActiveSection::MatchReport)
        )
    }

    /// L'entrée « Créer une équipe » de la barre latérale : la création et la
    /// construction, mais plus la fiche d'une équipe (carte 682).
    fn create_team_active(&self) -> bool {
        matches!(self.active_section, Some(ActiveSection::CreateTeam))
    }

    /// L'entrée « Mes équipes » de la barre latérale, et l'onglet mobile
    /// « Équipes » : la liste et la fiche d'une équipe (carte 682).
    fn my_teams_active(&self) -> bool {
        matches!(
            self.active_section,
            Some(ActiveSection::MyTeams | ActiveSection::TeamDetail)
        )
    }

    /// L'onglet mobile « Moi » : la page « Moi », et la création d'une équipe,
    /// qui s'y ouvre sur mobile (carte 682).
    fn me_active(&self) -> bool {
        matches!(
            self.active_section,
            Some(ActiveSection::Me | ActiveSection::CreateTeam)
        )
    }
}

impl IntoResponse for AppMenu {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

fn path_parts(current_url: &str) -> Option<Vec<&str>> {
    let path = match current_url.find("://") {
        Some(i) => current_url[i + 3..]
            .find('/')
            .map(|j| &current_url[i + 3 + j..])?,
        None => current_url,
    };
    let path = path.split('?').next()?.split('#').next()?;
    Some(path.trim_start_matches('/').split('/').collect())
}

fn extract_space_id(current_url: &str) -> Option<String> {
    let parts = path_parts(current_url)?;
    // /app/{ulid}/... — le space_id est un ULID de 26 caractères
    if parts.len() >= 3 && parts[0] == "app" && parts[1].len() == 26 {
        Some(parts[1].to_string())
    } else {
        None
    }
}

fn extract_active_section(current_url: &str) -> Option<ActiveSection> {
    let parts = path_parts(current_url)?;
    if parts.len() >= 3 && parts[0] == "app" && parts[1].len() == 26 {
        match parts[2] {
            "home" => Some(ActiveSection::Home),
            "competitions" => Some(ActiveSection::Competitions),
            "match-report" => Some(ActiveSection::MatchReport),
            "my-matches" => Some(ActiveSection::MyMatches),
            "me" => Some(ActiveSection::Me),
            "team" => team_section(&parts[3..]),
            "teams" => Some(ActiveSection::TeamDetail),
            _ => None,
        }
    } else {
        None
    }
}

/// La section d'une page `/team/…`, d'après les segments qui suivent `team`.
///
/// Un chemin inconnu n'allume rien. Avant la carte 682, tout ce qui n'était pas
/// `list` allumait « Créer une équipe » — et la fiche d'une équipe passait
/// ainsi pour une création.
fn team_section(rest: &[&str]) -> Option<ActiveSection> {
    match rest {
        ["list"] => Some(ActiveSection::MyTeams),
        ["create"] | [_, "build"] => Some(ActiveSection::CreateTeam),
        [_, "detail"] => Some(ActiveSection::TeamDetail),
        _ => None,
    }
}

/// Ce que le menu a besoin de savoir de l'espace courant.
///
/// Une struct et non un uplet : à six champs, `let (a, b, c, d, e, f) = …`
/// ne se relit plus, et rien n'empêche d'en intervertir deux.
struct ContexteEspace {
    nom: String,
    id: String,
    logo: String,
    section: Option<ActiveSection>,
    peut_administrer: bool,
    /// Vrai dès qu'**une** compétition de l'espace interdit les matchs hors
    /// calendrier (carte 550). L'entrée « Saisir un Match » du sous-menu
    /// desktop disparaît alors pour tout le monde.
    hors_calendrier_interdit: bool,
}

/// `None` quand il n'y a pas d'espace courant — pas connecté, URL sans espace,
/// ou espace auquel le coach n'appartient pas. Le menu se rend alors sans rien.
async fn contexte_espace(
    auth_session: AuthSession,
    state: &AppState,
    headers: &HeaderMap,
) -> Option<ContexteEspace> {
    let user = auth_session.user?;
    let current_url = headers
        .get("hx-current-url")
        .and_then(|v| v.to_str().ok())?;
    let sid = extract_space_id(current_url)?;
    let section = extract_active_section(current_url);

    let spaces = state
        .spaces
        .space_repository
        .find_by_coach_id(&user.id)
        .await
        .ok()?;
    let space = spaces.into_iter().find(|s| s.id == sid)?;

    // Le profil est relu à chaque rendu du menu, jamais mis en cache : une
    // rétrogradation doit faire disparaître l'entrée au rafraîchissement
    // suivant, pas à la reconnexion. L'option hors-calendrier suit la même
    // règle, et pour la même raison — décocher doit se voir tout de suite.
    //
    // La règle est celle de tout kreek, sans compétition : admin de l'espace,
    // ou le compte exploitant — dont l'exception vit dans l'adapter, et non plus
    // ici (carte 572).
    let space_id_vo = SpaceId::try_new(&sid).ok()?;
    let peut_administrer =
        is_admin(state.admin_access.as_ref(), &user.id, &space_id_vo, None).await;

    let hors_calendrier_interdit = state.hors_calendrier.un_espace_interdit(&sid).await;

    Some(ContexteEspace {
        nom: space.name,
        id: sid,
        logo: space.logo.thumbnail(64, 64),
        section,
        peut_administrer,
        hors_calendrier_interdit,
    })
}

pub async fn app_menu(
    auth_session: AuthSession,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let ctx = contexte_espace(auth_session, &state, &headers).await;

    AppMenu {
        space_name: ctx.as_ref().map(|c| c.nom.clone()),
        space_id: ctx.as_ref().map(|c| c.id.clone()),
        space_logo: ctx.as_ref().map(|c| c.logo.clone()),
        active_section: ctx.as_ref().and_then(|c| c.section.clone()),
        peut_administrer: ctx.as_ref().is_some_and(|c| c.peut_administrer),
        hors_calendrier_interdit: ctx.as_ref().is_some_and(|c| c.hors_calendrier_interdit),
        ..Default::default()
    }
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::{extract_active_section, extract_space_id, team_section, ActiveSection, AppMenu};
    use crate::app::routes::AppRoutes;
    use askama::Template;

    const ULID: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

    // --- extract_space_id ---

    #[test]
    fn extrait_space_id_depuis_url_complete() {
        let id = extract_space_id(&format!("http://localhost:3000/app/{ULID}/home"));
        assert_eq!(id, Some(ULID.into()));
    }

    #[test]
    fn extrait_space_id_depuis_chemin_seul() {
        let id = extract_space_id(&format!("/app/{ULID}/home"));
        assert_eq!(id, Some(ULID.into()));
    }

    #[test]
    fn extrait_space_id_sur_toute_page_espace() {
        let id = extract_space_id(&format!("/app/{ULID}/competitions"));
        assert_eq!(id, Some(ULID.into()));
    }

    #[test]
    fn ignore_query_string() {
        let id = extract_space_id(&format!("/app/{ULID}/home?foo=bar"));
        assert_eq!(id, Some(ULID.into()));
    }

    #[test]
    fn ignore_fragment() {
        let id = extract_space_id(&format!("/app/{ULID}/home#section"));
        assert_eq!(id, Some(ULID.into()));
    }

    #[test]
    fn retourne_none_si_second_segment_pas_ulid() {
        let id = extract_space_id("/app/space/create");
        assert_eq!(id, None);
    }

    #[test]
    fn retourne_none_si_chemin_trop_court() {
        let id = extract_space_id("/app/home");
        assert_eq!(id, None);
    }

    #[test]
    fn retourne_none_sur_chemin_hors_app() {
        let id = extract_space_id("/auth/login");
        assert_eq!(id, None);
    }

    // --- extract_active_section ---

    #[test]
    fn section_competitions_sur_competition() {
        let s = extract_active_section(&format!("/app/{ULID}/competitions"));
        assert_eq!(s, Some(ActiveSection::Competitions));
    }

    #[test]
    fn section_create_team_sur_team_create() {
        let s = extract_active_section(&format!("/app/{ULID}/team/create"));
        assert_eq!(s, Some(ActiveSection::CreateTeam));
    }

    #[test]
    fn section_create_team_sur_team_build() {
        let s = extract_active_section(&format!(
            "/app/{ULID}/team/01ARZ3NDEKTSV4RRFFQ69G5FAV/build"
        ));
        assert_eq!(s, Some(ActiveSection::CreateTeam));
    }

    #[test]
    fn section_my_teams_sur_team_list() {
        let s = extract_active_section(&format!("/app/{ULID}/team/list"));
        assert_eq!(s, Some(ActiveSection::MyTeams));
    }

    #[test]
    fn section_my_matches_sur_mes_matchs() {
        let s = extract_active_section(&format!("/app/{ULID}/my-matches"));
        assert_eq!(s, Some(ActiveSection::MyMatches));
    }

    /// L'onglet « Matchs » est actif sur sa page, et sur la saisie d'un match
    /// — que l'ancien onglet « Match » couvrait.
    #[test]
    fn l_onglet_matchs_est_actif_sur_mes_matchs_et_sur_la_saisie() {
        let menu = |section| AppMenu {
            active_section: section,
            ..Default::default()
        };
        assert!(menu(Some(ActiveSection::MyMatches)).my_matches_active());
        assert!(menu(Some(ActiveSection::MatchReport)).my_matches_active());
        assert!(!menu(Some(ActiveSection::Competitions)).my_matches_active());
        assert!(!menu(None).my_matches_active());
    }

    #[test]
    fn section_home_on_space_home() {
        let s = extract_active_section(&format!("/app/{ULID}/home"));
        assert_eq!(s, Some(ActiveSection::Home));
    }

    /// Les articles vivent sous l'accueil : l'onglet « Accueil » les couvre.
    #[test]
    fn section_home_on_an_article() {
        let s = extract_active_section(&format!("/app/{ULID}/home/articles/{ULID}"));
        assert_eq!(s, Some(ActiveSection::Home));
    }

    #[test]
    fn section_me_on_me_page() {
        let s = extract_active_section(&format!("/app/{ULID}/me"));
        assert_eq!(s, Some(ActiveSection::Me));
    }

    #[test]
    fn section_match_report_on_match_report() {
        let s = extract_active_section(&format!("/app/{ULID}/match-report/new"));
        assert_eq!(s, Some(ActiveSection::MatchReport));
    }

    #[test]
    fn section_team_detail_on_team_sheet() {
        let s = extract_active_section(&format!("/app/{ULID}/team/{ULID}/detail"));
        assert_eq!(s, Some(ActiveSection::TeamDetail));
    }

    #[test]
    fn section_none_on_unknown_team_path() {
        assert_eq!(extract_active_section(&format!("/app/{ULID}/team")), None);
        let s = extract_active_section(&format!("/app/{ULID}/team/{ULID}/roster/x/players"));
        assert_eq!(s, None);
    }

    /// La fiche du BC `teams` est une fiche d'équipe comme `team/{id}/detail`.
    #[test]
    fn section_team_detail_on_teams_sheet() {
        let s = extract_active_section(&format!("/app/{ULID}/teams/{ULID}"));
        assert_eq!(s, Some(ActiveSection::TeamDetail));
    }

    #[test]
    fn section_team_detail_on_teams_sub_pages() {
        for sub in ["tresorerie", "matchs"] {
            let s = extract_active_section(&format!("/app/{ULID}/teams/{ULID}/{sub}"));
            assert_eq!(s, Some(ActiveSection::TeamDetail), "{sub}");
        }
    }

    #[test]
    fn section_none_on_other_space_page() {
        let s = extract_active_section(&format!("/app/{ULID}/admin"));
        assert_eq!(s, None);
    }

    #[test]
    fn section_none_hors_espace() {
        let s = extract_active_section("/auth/login");
        assert_eq!(s, None);
    }

    // --- team_section ---

    #[test]
    fn team_section_maps_each_known_path() {
        assert_eq!(team_section(&["list"]), Some(ActiveSection::MyTeams));
        assert_eq!(team_section(&["create"]), Some(ActiveSection::CreateTeam));
        assert_eq!(
            team_section(&[ULID, "build"]),
            Some(ActiveSection::CreateTeam)
        );
        assert_eq!(
            team_section(&[ULID, "detail"]),
            Some(ActiveSection::TeamDetail)
        );
        assert_eq!(team_section(&[]), None);
        assert_eq!(team_section(&[ULID, "submit"]), None);
    }

    // --- prédicats ---

    const ALL_SECTIONS: [ActiveSection; 8] = [
        ActiveSection::Home,
        ActiveSection::Competitions,
        ActiveSection::MatchReport,
        ActiveSection::MyMatches,
        ActiveSection::CreateTeam,
        ActiveSection::MyTeams,
        ActiveSection::TeamDetail,
        ActiveSection::Me,
    ];

    fn menu_on(section: Option<ActiveSection>) -> AppMenu {
        AppMenu {
            active_section: section,
            space_id: Some(ULID.into()),
            ..Default::default()
        }
    }

    /// Les sections pour lesquelles un prédicat est vrai.
    fn lit_by(pred: fn(&AppMenu) -> bool) -> Vec<ActiveSection> {
        ALL_SECTIONS
            .into_iter()
            .filter(|s| pred(&menu_on(Some(*s))))
            .collect()
    }

    #[test]
    fn home_tab_is_lit_on_home_only() {
        assert_eq!(lit_by(AppMenu::home_active), [ActiveSection::Home]);
        assert!(!menu_on(None).home_active());
    }

    #[test]
    fn league_tab_is_lit_on_competitions_only() {
        assert_eq!(
            lit_by(AppMenu::competitions_active),
            [ActiveSection::Competitions]
        );
    }

    #[test]
    fn teams_tab_and_my_teams_entry_are_lit_on_list_and_sheet() {
        let lit = lit_by(AppMenu::my_teams_active);
        assert_eq!(lit, [ActiveSection::MyTeams, ActiveSection::TeamDetail]);
        assert!(!menu_on(None).my_teams_active());
    }

    #[test]
    fn me_tab_is_lit_on_me_and_team_creation() {
        assert_eq!(
            lit_by(AppMenu::me_active),
            [ActiveSection::CreateTeam, ActiveSection::Me]
        );
        assert!(!menu_on(None).me_active());
    }

    /// La correction de la carte 682 : la fiche d'une équipe n'allume plus
    /// « Créer une équipe ».
    #[test]
    fn create_team_entry_is_lit_on_creation_only() {
        assert_eq!(
            lit_by(AppMenu::create_team_active),
            [ActiveSection::CreateTeam]
        );
    }

    /// Un onglet mobile et un seul par section ; aucun sans section.
    #[test]
    fn exactly_one_mobile_tab_per_section() {
        let tabs: [fn(&AppMenu) -> bool; 5] = [
            AppMenu::home_active,
            AppMenu::my_teams_active,
            AppMenu::my_matches_active,
            AppMenu::competitions_active,
            AppMenu::me_active,
        ];
        for s in ALL_SECTIONS {
            let lit = tabs.iter().filter(|t| t(&menu_on(Some(s)))).count();
            assert_eq!(lit, 1, "{s:?}");
        }
        assert!(tabs.iter().all(|t| !t(&menu_on(None))));
    }

    // --- rendu ---

    fn render(section: Option<ActiveSection>) -> String {
        menu_on(section).render().expect("le menu se rend")
    }

    /// Le balisage de la barre mobile, découpé onglet par onglet.
    fn mobile_tabs(html: &str) -> Vec<String> {
        let bar = html
            .split("class=\"mobile-tabbar\"")
            .nth(1)
            .expect("barre mobile");
        bar.split("<div class=\"mobile-tab")
            .skip(1)
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn mobile_tabbar_has_five_tabs_in_order_with_targets() {
        let r = AppRoutes::default();
        let expected = [
            ("Accueil", r.news.space_home(ULID)),
            ("Équipes", r.team_creation.my_teams(ULID)),
            ("Matchs", r.competitions.my_matches(ULID)),
            ("Ligue", r.competitions.all_competitions(ULID)),
            ("Moi", r.web.me(ULID)),
        ];
        let tabs = mobile_tabs(&render(None));
        assert_eq!(tabs.len(), 5);
        for (tab, (label, url)) in tabs.iter().zip(expected) {
            assert!(tab.contains(&format!(">{label}</span>")), "{tab}");
            assert!(tab.contains(&format!("hx-get=\"{url}\"")), "{tab}");
            assert!(tab.contains("hx-target=\"#app-content\""), "{tab}");
            assert!(tab.contains("hx-push-url=\"true\""), "{tab}");
        }
    }

    #[test]
    fn mobile_tabbar_lights_the_current_tab() {
        let tabs = mobile_tabs(&render(Some(ActiveSection::TeamDetail)));
        let active: Vec<bool> = tabs.iter().map(|t| t.starts_with(" active")).collect();
        assert_eq!(active, [false, true, false, false, false]);
    }

    #[test]
    fn mobile_tabbar_no_longer_carries_logout_or_creation() {
        let r = AppRoutes::default();
        let bar = render(None)
            .split("class=\"mobile-tabbar\"")
            .nth(1)
            .unwrap()
            .to_string();
        assert!(!bar.contains(r.auth.logout()));
        assert!(!bar.contains(&r.team_creation.draft_team(ULID)));
        assert!(!bar.contains("Mes équipes"));
    }

    #[test]
    fn mobile_header_has_no_account_button() {
        let html = render(None);
        let header = html
            .split("class=\"mobile-header\"")
            .nth(1)
            .and_then(|h| h.split("Mobile tab bar").next())
            .expect("en-tête mobile");
        assert!(!header.contains("mobile-header-btn"), "{header}");
        assert!(!header.contains("👤"), "{header}");
        assert!(header.contains("@click=\"drawerOpen = !drawerOpen\""));
    }

    /// Les entrées allumées de la barre latérale, par libellé.
    fn lit_sidebar_entries(section: ActiveSection) -> Vec<String> {
        let html = render(Some(section));
        let side = html.split("Mobile header").next().unwrap().to_string();
        side.split("<div class=\"sub-menu-btn active\"")
            .skip(1)
            .map(|b| b.split("hx-push-url=\"true\">").nth(1).unwrap_or(""))
            .map(|b| b.split('<').next().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn sidebar_lights_my_teams_on_team_sheet() {
        assert_eq!(
            lit_sidebar_entries(ActiveSection::TeamDetail),
            ["Mes équipes"]
        );
        assert_eq!(lit_sidebar_entries(ActiveSection::MyTeams), ["Mes équipes"]);
    }

    /// De l'URL au rendu : la fiche `teams/{id}` allume « Mes équipes » dans la
    /// barre latérale et « Équipes », seul, dans la barre mobile.
    #[test]
    fn teams_sheet_url_lights_my_teams_and_teams_tab() {
        let section = extract_active_section(&format!("/app/{ULID}/teams/{ULID}"));
        assert_eq!(lit_sidebar_entries(section.unwrap()), ["Mes équipes"]);
        let tabs = mobile_tabs(&render(section));
        let active: Vec<bool> = tabs.iter().map(|t| t.starts_with(" active")).collect();
        assert_eq!(active, [false, true, false, false, false]);
    }

    #[test]
    fn sidebar_is_unchanged_elsewhere() {
        let lit = lit_sidebar_entries;
        assert_eq!(lit(ActiveSection::CreateTeam), ["Créer une équipe"]);
        assert_eq!(lit(ActiveSection::Competitions), ["Les Compétitions"]);
        for s in [
            ActiveSection::Home,
            ActiveSection::Me,
            ActiveSection::MyMatches,
            ActiveSection::MatchReport,
        ] {
            assert!(lit(s).is_empty(), "{s:?}");
        }
    }
}
