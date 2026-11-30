use crate::app::auth::domain::user::User;
use crate::app::competitions::domain::match_day_repository_port::PairingDisplayDto;
use crate::app::routes::AppRoutes;
use crate::app::shared_kernel::bloodbowl::admin_access::is_admin;
use crate::app::shared_kernel::bloodbowl::ids::CompetitionId;
use crate::app::shared_kernel::identity::ids::SpaceId;
use crate::state::AppState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use std::collections::{BTreeMap, HashSet};

pub struct MatchResultatVm {
    pub home_name: String,
    pub home_roster: String,
    pub home_coach: String,
    pub home_logo: Option<String>,
    pub home_initials: String,
    pub away_name: String,
    pub away_roster: String,
    pub away_coach: String,
    pub away_logo: Option<String>,
    pub away_initials: String,
    pub is_in_progress: bool,
    pub is_completed: bool,
    pub home_score: Option<u32>,
    pub away_score: Option<u32>,
    pub home_cas: Option<u32>,
    pub away_cas: Option<u32>,
    pub report_url: Option<String>,
    /// « Journée 3 », quand la liste n'a pas d'en-tête de groupe pour le dire.
    ///
    /// `None` sur l'onglet compétition, où l'en-tête de journée le porte déjà —
    /// le répéter dans chacun des six blocs du groupe serait du bruit.
    pub round_label: Option<String>,
    /// Victoire, nul ou défaite, **du point de vue d'une équipe de référence**.
    ///
    /// `None` sur l'onglet compétition, où la question n'a pas de sens : il n'y
    /// a pas d'équipe de référence. `None` aussi sur un match non joué.
    ///
    /// **Une `Option` et non un booléen ni une chaîne vide** : « pas d'équipe de
    /// référence » et « match nul » sont deux choses, qu'un `String::new()`
    /// confondrait.
    pub outcome: Option<MatchOutcome>,
}

/// Ce que le match **est** pour l'équipe consultée, pas comment il s'affiche.
/// Le gabarit en tire sa lettre et sa classe ; c'est lui qui décide de la
/// couleur, pas le view model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOutcome {
    Win,
    Draw,
    Loss,
}

pub struct JourneeResultatsVm {
    pub label: String,
    pub matches: Vec<MatchResultatVm>,
}

/// Autorisation à cliquer sur une ligne de résultat pour naviguer vers le
/// rapport de match. `is_admin` (admin d'espace ou de compétition) autorise
/// toutes les lignes ; sinon seules les lignes où l'utilisateur coache l'une
/// des deux équipes sont autorisées.
pub struct ResultAuthorization {
    pub is_admin: bool,
    pub my_team_ids: HashSet<String>,
}

impl ResultAuthorization {
    /// Utilisée par l'onglet admin — l'accès à la page admin est déjà
    /// conditionné à être admin d'espace ou de compétition en amont
    /// (`render_admin_page`), donc toutes les lignes y sont autorisées.
    pub fn unrestricted() -> Self {
        Self {
            is_admin: true,
            my_team_ids: HashSet::new(),
        }
    }

    pub fn allows(&self, home_team_id: &str, away_team_id: &str) -> bool {
        self.is_admin
            || self.my_team_ids.contains(home_team_id)
            || self.my_team_ids.contains(away_team_id)
    }

    /// La ligne porte-t-elle son lien (carte 685) ? Un match joué mène au
    /// compte rendu publié, que tout coach lit ; à venir ou en cours, il mène
    /// à la saisie, et garde le filtre d'`allows`.
    pub fn links(&self, row: &PairingDisplayDto) -> bool {
        is_published_result(&row.match_status) || self.allows(&row.home_team_id, &row.away_team_id)
    }
}

/// Un match `completed` est un match dont le compte rendu est publié : la
/// projection ne pose ce statut qu'à la publication
/// (`match_report_published_listener`), et la dépublication le ramène à
/// `in_progress` (`match_report_unpublished_listener`). Son `match_report_url`
/// vise alors le récapitulatif.
pub fn is_published_result(match_status: &str) -> bool {
    match_status == "completed"
}

/// Calcule l'autorisation de l'utilisateur courant pour la page publique des
/// résultats : admin de l'espace ou de la compétition (`is_admin`, la règle
/// de tout kreek), ou coach d'une des équipes inscrites cette saison.
pub async fn compute_authorization(
    state: &AppState,
    user: &User,
    space_id: &SpaceId,
    competition_id: &CompetitionId,
    season_id: &str,
) -> ResultAuthorization {
    // La règle de tout kreek (carte 572) : admin de l'espace ou de la
    // compétition, par identifiant.
    let is_admin = is_admin(
        state.competitions.admin_access.as_ref(),
        &user.id,
        space_id,
        Some(competition_id),
    )
    .await;

    let my_team_ids = if is_admin {
        HashSet::new()
    } else {
        let user_id_str = user.id.to_string();
        state
            .competitions
            .team_info_port
            .find_enrolled_teams(season_id)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.coach_id == user_id_str)
            .map(|t| t.team_id)
            .collect()
    };

    ResultAuthorization {
        is_admin,
        my_team_ids,
    }
}

pub async fn load_resultats(
    state: &AppState,
    season_id: &str,
    cursor: Option<i32>,
) -> Result<Vec<PairingDisplayDto>, Response> {
    state
        .competitions
        .match_day_repository
        .list_resultats(season_id, cursor, 3)
        .await
        .map_err(|e| {
            tracing::error!("resultats_view: list_resultats: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        })
}

/// Les matchs d'une équipe, **à plat** et dans l'ordre que la requête a posé.
///
/// Pas de `build_journees` ici : une équipe joue un match par journée, et
/// grouper donnerait quinze groupes d'un match, chacun titré « 1 match ». Le
/// libellé de journée entre dans le bloc à la place, par le `round_label` de la
/// carte 476.
///
/// L'ordre vient du `ORDER BY` et n'est pas retouché — le retrier ici en
/// ferait une seconde vérité, qui divergerait de la requête le jour où l'une
/// des deux changerait.
pub fn build_team_matches(
    rows: Vec<PairingDisplayDto>,
    authz: &ResultAuthorization,
    team_id: &str,
    space_id: &str,
) -> Vec<MatchResultatVm> {
    rows.into_iter()
        .map(|row| to_resultat_vm(row, authz, Some(team_id), space_id))
        .collect()
}

/// Le bloc d'un match **sans lien** vers le rapport, son libellé de journée
/// dedans — pour « Mes matchs » (carte 677), où c'est le bouton d'action qui
/// mène au rapport, et où la liste est plate comme celle d'une équipe.
///
/// L'équipe de référence est celle qui reçoit : elle ne sert ici qu'à poser le
/// libellé, la pastille d'issue n'existant pas sur un match à jouer.
pub fn build_unlinked_match(row: PairingDisplayDto) -> MatchResultatVm {
    let no_link = ResultAuthorization {
        is_admin: false,
        my_team_ids: HashSet::new(),
    };
    let reference = row.home_team_id.clone();
    // Un match joué porte son lien pour tous (carte 685) : le bloc de « Mes
    // matchs », lui, n'en porte jamais.
    MatchResultatVm {
        report_url: None,
        ..to_resultat_vm(row, &no_link, Some(&reference), "")
    }
}

pub fn build_journees(
    rows: Vec<PairingDisplayDto>,
    max_rounds: usize,
    authz: &ResultAuthorization,
    space_id: &str,
) -> (Vec<JourneeResultatsVm>, Option<i32>) {
    let mut by_round: BTreeMap<i32, (String, Vec<MatchResultatVm>)> = BTreeMap::new();
    for row in rows {
        let entry = by_round
            .entry(row.round_position)
            .or_insert_with(|| (row.round_name.clone(), Vec::new()));
        entry.1.push(to_resultat_vm(row, authz, None, space_id));
    }

    let mut journees: Vec<(i32, JourneeResultatsVm)> = by_round
        .into_iter()
        .map(|(pos, (label, matches))| (pos, JourneeResultatsVm { label, matches }))
        .collect();

    journees.sort_by(|a, b| b.0.cmp(&a.0));
    journees.truncate(max_rounds);

    let next_cursor = if journees.len() == max_rounds {
        journees.last().map(|(pos, _)| *pos)
    } else {
        None
    };

    (journees.into_iter().map(|(_, j)| j).collect(), next_cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_allows_any_match() {
        let authz = ResultAuthorization::unrestricted();
        assert!(authz.allows("any-home", "any-away"));
    }

    #[test]
    fn coach_of_home_team_is_allowed() {
        let authz = ResultAuthorization {
            is_admin: false,
            my_team_ids: HashSet::from(["team-a".to_string()]),
        };
        assert!(authz.allows("team-a", "team-b"));
    }

    #[test]
    fn coach_of_away_team_is_allowed() {
        let authz = ResultAuthorization {
            is_admin: false,
            my_team_ids: HashSet::from(["team-b".to_string()]),
        };
        assert!(authz.allows("team-a", "team-b"));
    }

    // ── La pastille V/N/D (carte 477) ────────────────────────────────────────

    fn rencontre(
        domicile: &str,
        exterieur: &str,
        score: Option<(i32, i32)>,
        statut: &str,
    ) -> PairingDisplayDto {
        PairingDisplayDto {
            pairing_id: "p1".into(),
            round_id: "r1".into(),
            round_name: "Journée 3".into(),
            round_position: 3,
            round_date_start: None,
            round_date_end: None,
            round_day_type: "fixed_date".into(),
            home_team_id: domicile.into(),
            home_team_name: "Domicile".into(),
            home_roster_name: "Nains".into(),
            home_coach_name: "Castor".into(),
            home_logo_url: None,
            home_initials: "DO".into(),
            away_team_id: exterieur.into(),
            away_team_name: "Extérieur".into(),
            away_roster_name: "Elfes".into(),
            away_coach_name: "Brume".into(),
            away_logo_url: None,
            away_initials: "EX".into(),
            match_status: statut.into(),
            home_score: score.map(|(h, _)| h),
            away_score: score.map(|(_, a)| a),
            home_casualties: Some(0),
            away_casualties: Some(0),
            match_report_url: None,
        }
    }

    fn vm_pour(row: PairingDisplayDto, equipe: &str) -> MatchResultatVm {
        to_resultat_vm(
            row,
            &ResultAuthorization::unrestricted(),
            Some(equipe),
            "01ARZ3NDEKTSV4RRFFQ69G5FAW",
        )
    }

    #[test]
    fn une_victoire_a_domicile_donne_la_pastille_v() {
        let vm = vm_pour(rencontre("A", "B", Some((3, 1)), "completed"), "A");
        assert_eq!(vm.outcome, Some(MatchOutcome::Win));
    }

    /// **Le test qui compte.**
    ///
    /// Une inversion de `is_home` donne une pastille fausse **une fois sur
    /// deux** — la moitié où l'équipe se déplace. Le défaut ressemble alors à
    /// une donnée corrompue et non à une erreur de code, et se cherche du
    /// mauvais côté. C'est le seul test que le précédent ne couvre pas : un
    /// `home_score` lu quel que soit le camp passerait l'autre.
    #[test]
    fn une_victoire_a_l_exterieur_donne_aussi_la_pastille_v() {
        let vm = vm_pour(rencontre("B", "A", Some((1, 3)), "completed"), "A");
        assert_eq!(vm.outcome, Some(MatchOutcome::Win));
    }

    #[test]
    fn une_defaite_se_lit_des_deux_cotes() {
        assert_eq!(
            vm_pour(rencontre("A", "B", Some((1, 3)), "completed"), "A").outcome,
            Some(MatchOutcome::Loss)
        );
        assert_eq!(
            vm_pour(rencontre("B", "A", Some((3, 1)), "completed"), "A").outcome,
            Some(MatchOutcome::Loss)
        );
    }

    #[test]
    fn un_score_egal_donne_la_pastille_n() {
        let vm = vm_pour(rencontre("A", "B", Some((2, 2)), "completed"), "A");
        assert_eq!(vm.outcome, Some(MatchOutcome::Draw));
    }

    /// `None`, et surtout **pas « N »** : un match qui n'a pas eu lieu n'est pas
    /// un match nul.
    #[test]
    fn un_match_a_venir_n_a_pas_de_pastille() {
        let vm = vm_pour(rencontre("A", "B", None, "upcoming"), "A");
        assert_eq!(vm.outcome, None);
        // Ni un match en cours, dont le score n'est pas encore acquis.
        let vm = vm_pour(rencontre("A", "B", Some((1, 0)), "in_progress"), "A");
        assert_eq!(vm.outcome, None);
    }

    /// Sans équipe de référence — l'onglet compétition — la question n'a pas de
    /// sens, et le libellé de journée est déjà porté par l'en-tête de groupe.
    #[test]
    fn sans_equipe_de_reference_ni_pastille_ni_libelle_de_journee() {
        let vm = to_resultat_vm(
            rencontre("A", "B", Some((3, 1)), "completed"),
            &ResultAuthorization::unrestricted(),
            None,
            "01ARZ3NDEKTSV4RRFFQ69G5FAW",
        );
        assert_eq!(vm.outcome, None);
        assert_eq!(vm.round_label, None);
    }

    #[test]
    fn avec_une_equipe_de_reference_le_libelle_de_journee_entre_dans_le_bloc() {
        let vm = vm_pour(rencontre("A", "B", Some((3, 1)), "completed"), "A");
        assert_eq!(vm.round_label.as_deref(), Some("Journée 3"));
    }

    /// La liste plate garde l'ordre de la requête : le retrier ici créerait une
    /// seconde vérité, qui divergerait le jour où l'une des deux changerait.
    #[test]
    fn la_liste_plate_garde_l_ordre_de_la_requete() {
        let rows = vec![
            rencontre("A", "B", Some((1, 0)), "in_progress"),
            rencontre("C", "A", None, "upcoming"),
            rencontre("A", "D", Some((2, 2)), "completed"),
        ];
        let vms = build_team_matches(
            rows,
            &ResultAuthorization::unrestricted(),
            "A",
            "01ARZ3NDEKTSV4RRFFQ69G5FAW",
        );

        assert_eq!(vms.len(), 3);
        assert_eq!(
            vms.iter().map(|v| v.outcome).collect::<Vec<_>>(),
            vec![None, None, Some(MatchOutcome::Draw)]
        );
    }

    // ── Le lien vers le rapport ──────────────────────────────────────────────

    /// **Le cas qui manquait.**
    ///
    /// Un match à venir n'a pas de `match_report_url` — la projection ne la pose
    /// qu'à la confirmation du rapport. Sa ligne n'était donc pas cliquable dans
    /// l'onglet Matchs d'une équipe, seul écran à afficher les trois statuts.
    #[test]
    fn un_match_a_venir_mene_quand_meme_a_son_rapport() {
        let vm = vm_pour(rencontre("A", "B", None, "upcoming"), "A");

        let url = vm.report_url.expect("un match à venir doit être cliquable");
        assert!(url.contains("p1"), "l'URL doit viser l'appariement : {url}");
    }

    /// Quand la projection porte l'adresse directe, c'est elle qui sert : le
    /// repli évite une redirection, il ne la provoque pas.
    #[test]
    fn l_adresse_directe_est_preferee_au_repli() {
        let mut row = rencontre("A", "B", Some((2, 1)), "completed");
        row.match_report_url = Some("/rapport/direct".to_string());

        let vm = vm_pour(row, "A");

        assert_eq!(vm.report_url.as_deref(), Some("/rapport/direct"));
    }

    /// L'autorisation prime sur les deux : sans droit, aucune adresse, pas même
    /// le repli.
    #[test]
    fn sans_autorisation_aucune_adresse_meme_a_venir() {
        let vm = to_resultat_vm(
            rencontre("A", "B", None, "upcoming"),
            &ResultAuthorization {
                is_admin: false,
                my_team_ids: HashSet::from(["team-c".to_string()]),
            },
            Some("A"),
            "01ARZ3NDEKTSV4RRFFQ69G5FAW",
        );

        assert_eq!(vm.report_url, None);
    }

    /// « Mes matchs » (carte 677) : le bloc ne mène nulle part — c'est le
    /// bouton qui le fait —, mais il porte sa journée.
    #[test]
    fn an_unlinked_match_has_no_link_but_its_round_label() {
        let mut row = rencontre("A", "B", None, "upcoming");
        row.match_report_url = Some("/rapport/direct".to_string());

        let vm = build_unlinked_match(row);

        assert_eq!(vm.report_url, None);
        assert_eq!(vm.round_label.as_deref(), Some("Journée 3"));
        assert_eq!(vm.outcome, None);
    }

    // ── Carte 685 — le compte rendu publié se lit par tous ──────────────────

    /// Un coach qui ne joue ni A ni B.
    fn third_party() -> ResultAuthorization {
        ResultAuthorization {
            is_admin: false,
            my_team_ids: HashSet::from(["team-c".to_string()]),
        }
    }

    /// Le lien que verrait un tiers sur un match A–B au statut donné.
    fn third_party_link(statut: &str) -> Option<String> {
        let mut row = rencontre("A", "B", Some((2, 1)), statut);
        row.match_report_url = Some("/rapport/recap".to_string());
        to_resultat_vm(row, &third_party(), None, "01ARZ3NDEKTSV4RRFFQ69G5FAW").report_url
    }

    #[test]
    fn a_third_party_links_a_completed_match_to_its_report() {
        assert_eq!(
            third_party_link("completed").as_deref(),
            Some("/rapport/recap")
        );
    }

    #[test]
    fn a_third_party_gets_no_link_on_a_match_in_progress_or_to_come() {
        assert_eq!(third_party_link("in_progress"), None);
        assert_eq!(third_party_link("upcoming"), None);
    }

    #[test]
    fn only_a_completed_match_is_a_published_result() {
        assert!(is_published_result("completed"));
        for statut in ["upcoming", "ready", "in_progress"] {
            assert!(!is_published_result(statut), "{statut}");
        }
    }

    #[test]
    fn links_follows_allows_outside_a_completed_match() {
        let coach = ResultAuthorization {
            is_admin: false,
            my_team_ids: HashSet::from(["A".to_string()]),
        };
        let in_progress = rencontre("A", "B", None, "in_progress");
        assert!(coach.links(&in_progress));
        assert!(!third_party().links(&in_progress));
        assert!(third_party().links(&rencontre("A", "B", Some((1, 0)), "completed")));
    }

    /// « Mes matchs » : même joué, le bloc ne porte pas de lien.
    #[test]
    fn an_unlinked_completed_match_still_has_no_link() {
        let mut row = rencontre("A", "B", Some((2, 1)), "completed");
        row.match_report_url = Some("/rapport/recap".to_string());
        assert_eq!(build_unlinked_match(row).report_url, None);
    }

    #[test]
    fn coach_of_neither_team_is_not_allowed() {
        let authz = ResultAuthorization {
            is_admin: false,
            my_team_ids: HashSet::from(["team-c".to_string()]),
        };
        assert!(!authz.allows("team-a", "team-b"));
    }
}

/// L'adresse où mène une ligne de match.
///
/// `match_report_url` quand la projection le porte — c'est le lien direct vers
/// la saisie, sans redirection. **Sinon `from_pairing`**, qui résout le rapport
/// de l'appariement à la volée.
///
/// # Pourquoi le repli existe
///
/// La projection ne pose `match_report_url` **qu'à la confirmation** du
/// rapport. Un match à venir n'en a donc aucune, et sa ligne n'était pas
/// cliquable — c'est ce qui manquait à l'onglet Matchs d'une équipe, qui
/// affiche les trois statuts là où l'onglet Résultats n'en montre que deux.
///
/// L'onglet Calendrier n'avait pas le défaut parce qu'il construisait déjà
/// `from_pairing` lui-même, sans jamais lire `match_report_url`. Les deux
/// écrans faisaient la même chose de deux façons ; il n'en reste qu'une.
fn lien_du_rapport(row: &PairingDisplayDto, space_id: &str) -> String {
    row.match_report_url.clone().unwrap_or_else(|| {
        AppRoutes::default()
            .match_report
            .from_pairing(space_id, &row.pairing_id)
    })
}

/// Le view model d'un match.
///
/// `reference` est l'équipe dont on regarde la fiche, ou `None` sur une page de
/// compétition. Elle décide des deux champs de la carte 476 : la pastille se
/// dérive de son point de vue, et le libellé de journée entre dans le bloc
/// parce qu'une liste d'équipe est plate.
///
/// **Un seul paramètre pour deux décisions**, alors qu'elles sont distinctes en
/// principe — la pastille dépend d'une équipe de référence, le libellé du fait
/// que la liste n'a pas d'en-tête de groupe. Les deux coïncident chez les deux
/// seuls appelants ; les séparer inventerait un relevé d'équipe groupé par
/// journée, que rien ne demande.
fn to_resultat_vm(
    row: PairingDisplayDto,
    authz: &ResultAuthorization,
    reference: Option<&str>,
    space_id: &str,
) -> MatchResultatVm {
    let is_completed = row.match_status == "completed";
    let is_in_progress = row.match_status == "in_progress";
    let outcome = reference.and_then(|equipe| issue_pour(&row, equipe, is_completed));
    let round_label = reference.map(|_| row.round_name.clone());
    let report_url = authz.links(&row).then(|| lien_du_rapport(&row, space_id));
    MatchResultatVm {
        home_name: row.home_team_name,
        home_roster: row.home_roster_name,
        home_coach: row.home_coach_name,
        home_logo: row.home_logo_url,
        home_initials: row.home_initials,
        away_name: row.away_team_name,
        away_roster: row.away_roster_name,
        away_coach: row.away_coach_name,
        away_logo: row.away_logo_url,
        away_initials: row.away_initials,
        is_in_progress,
        is_completed,
        home_score: row.home_score.map(|v| v as u32),
        away_score: row.away_score.map(|v| v as u32),
        home_cas: row.home_casualties.map(|v| v as u32),
        away_cas: row.away_casualties.map(|v| v as u32),
        report_url,
        round_label,
        outcome,
    }
}

/// Victoire, nul ou défaite **du point de vue de `equipe`**.
///
/// # Le sens de `is_home` est ce qui compte ici
///
/// L'inverser donne une pastille fausse une fois sur deux — la moitié où
/// l'équipe reçoit. Le défaut ressemble alors à une donnée corrompue et non à
/// une erreur de code, et se cherche du mauvais côté.
///
/// Un match non joué n'a pas d'issue : ni `None` par défaut ni « nul », mais
/// l'absence — et c'est la même absence que celle d'une page de compétition,
/// où la question n'a pas d'équipe pour se poser.
fn issue_pour(row: &PairingDisplayDto, equipe: &str, is_completed: bool) -> Option<MatchOutcome> {
    if !is_completed {
        return None;
    }
    let recoit = row.home_team_id == equipe;
    let (pour, contre) = match recoit {
        true => (row.home_score?, row.away_score?),
        false => (row.away_score?, row.home_score?),
    };
    Some(match pour.cmp(&contre) {
        std::cmp::Ordering::Greater => MatchOutcome::Win,
        std::cmp::Ordering::Equal => MatchOutcome::Draw,
        std::cmp::Ordering::Less => MatchOutcome::Loss,
    })
}
