use crate::app::match_report::domain::value_objects::{CorrectionBlocker, TeamSide};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum DomainError {
    /// Une Haine a été portée sur une blessure qui n'en permet pas.
    HatredNotAllowedForInjury,
    SameTeam,
    InvalidEventSequence,
    EmptyEventStream,
    InvalidD3Roll(u8),
    BudgetExceeded {
        spent: u32,
        budget: u32,
    },
    MaxQtyExceeded {
        uid: String,
        qty: u8,
        max_qty: u8,
    },
    /// Un achat dont aucune spécification ne porte l'uid.
    ///
    /// C'est une incohérence d'appelant, jamais une donnée à ignorer : le coup
    /// de pouce a été facturé au coach, et le filtrer le faisait disparaître
    /// sans un mot (carte 406).
    UnknownInducement {
        uid: String,
    },
    StarPlayerLimitExceeded,
    StarPlayerConflict {
        uid: String,
    },
    TeamValuesNotRecorded,
    InvalidTurn(u8),
    ActionNotFound(String),
    TooManyMercenaries {
        requested: u8,
        max: u8,
    },
    CorrectionNotAllowed(CorrectionBlocker),
    /// Un rapport annulé n'a plus de journée à changer (carte 557).
    ReportCancelled,
    /// Des actions de match sont enregistrées : les coups de pouce ne
    /// s'annulent plus, les joueurs temporaires qu'elles désignent
    /// disparaîtraient (carte 626).
    MatchAlreadyStarted,
    /// Aucune des deux équipes n'a validé ses coups de pouce (carte 626).
    NoInducementsToCancel,
    /// L'équipe a déjà validé ses coups de pouce — achats ou « Passer » : ils
    /// ne se changent plus que par l'annulation (carte 627, R2).
    InducementsAlreadyRecorded,
    /// L'outsider envoie ses achats avant que le favori ait validé les siens :
    /// son budget se calculerait sans les dépenses du favori (carte 627, R9).
    TopdogHasNotChosen,
    /// Le camp a déjà son MVP, quel que soit son tour : on le supprime avant
    /// d'en désigner un autre (carte 637).
    MvpAlreadyRecorded,
    /// Un MVP envoyé comme une action de match : il n'entre que par son étape,
    /// et la règle « un par camp, au tour 16 » n'a pas de porte de service
    /// (carte 637).
    MvpOutsideMvpStep,
    /// Le tirage se fait parmi **six** joueurs désignés, ni plus ni moins
    /// (carte 638, R8). Porte le nombre reçu.
    DrawNeedsSixPlayers(usize),
    /// Un même joueur désigné deux fois pour le tirage (carte 638).
    DuplicateDesignatedPlayer,
    /// Un MVP tiré au sort est définitif, même en correction (carte 638,
    /// décision du 2026-11-01).
    DrawnMvpIsFinal,
    /// Un camp n'a pas son MVP : l'après-match ne se clôt pas sans (carte
    /// 638, décision du 2026-11-02). La règle vaut à la saisie, jamais au
    /// rejeu.
    MvpMissing(TeamSide),
    /// Le camp a déjà lancé son fan factor (carte 654) : un second jet est
    /// refusé, ce qui rend sûr le réessai sur conflit de la carte 653. La
    /// correction d'un jet en « Chacun son équipe » n'est pas couverte.
    FanFactorAlreadyRecorded(TeamSide),
    /// Un fan factor (carte 654) ou un après-match (carte 658) d'un camp dans
    /// un rapport qui n'est pas en « Chacun son équipe ».
    NotTeamEntry,
    /// Les deux jets d'un coup dans un rapport en « Chacun son équipe » : ils
    /// écraseraient celui de l'autre coach (carte 654).
    TeamEntryFanFactorBySide,
    /// Une action avant le coup d'envoi, en « Chacun son équipe » (carte 656,
    /// § 12.3 de E22) : les deux fans factors et les coups de pouce offerts ne
    /// sont pas tous enregistrés. La règle vaut à la saisie, jamais au rejeu.
    MatchNotStarted,
    /// Une action effacée hors des camps où l'auteur écrit (carte 656, R6 de
    /// E22). Porte le camp de l'action.
    ActionOutsideSide(TeamSide),
    /// L'après-match des deux camps d'un coup dans un rapport en « Chacun son
    /// équipe » : il écraserait celui de l'autre coach (carte 658).
    TeamEntryPostMatchBySide,
    /// Un titre de résumé envoyé pour le visiteur : le titre est au domicile
    /// (carte 658, R8 de E22).
    TitleIsHomeOnly,
    /// Une écriture dans un camp validé, ou une seconde validation du même
    /// camp : un camp validé est figé (carte 659-A, § 12.5 de E22). La couche
    /// web le rend en 409.
    SideValidated(TeamSide),
    /// Une validation de camp sans l'après-match de ce camp (carte 659-A, R9
    /// de E22).
    PostMatchMissing(TeamSide),
    /// Le retrait de la validation d'un camp qui n'est pas validé (carte
    /// 659-B, § 12.5 de E22). La couche web le rend en 409.
    SideNotValidated(TeamSide),
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HatredNotAllowedForInjury => {
                write!(f, "cette blessure ne permet pas de désigner une Haine")
            }
            Self::SameTeam => write!(f, "les deux équipes doivent être différentes"),
            Self::InvalidEventSequence => write!(f, "séquence d'événements invalide"),
            Self::ReportCancelled => write!(f, "le rapport est annulé"),
            Self::MatchAlreadyStarted => write!(
                f,
                "le match a commencé : les coups de pouce ne s'annulent plus une fois une action enregistrée"
            ),
            Self::NoInducementsToCancel => {
                write!(f, "aucune équipe n'a encore validé ses coups de pouce")
            }
            Self::InducementsAlreadyRecorded => write!(
                f,
                "Les coups de pouce de cette équipe sont validés. Pour les changer, annulez ceux des deux équipes."
            ),
            Self::TopdogHasNotChosen => {
                write!(f, "Le favori choisit ses coups de pouce en premier.")
            }
            Self::MvpAlreadyRecorded => write!(
                f,
                "Cette équipe a déjà son MVP. Supprimez-le pour en désigner un autre."
            ),
            Self::MvpOutsideMvpStep => {
                write!(f, "Le MVP se désigne à l'étape MVP, après le match.")
            }
            Self::DrawNeedsSixPlayers(n) => write!(
                f,
                "Désignez exactement 6 joueurs pour le tirage ({n} désignés)."
            ),
            Self::DuplicateDesignatedPlayer => {
                write!(f, "Un même joueur ne peut être désigné deux fois.")
            }
            Self::DrawnMvpIsFinal => {
                write!(f, "Ce MVP a été tiré au sort : le tirage est définitif.")
            }
            Self::MvpMissing(TeamSide::Home) => {
                write!(f, "L'équipe à domicile n'a pas encore son MVP.")
            }
            Self::MvpMissing(TeamSide::Away) => {
                write!(f, "L'équipe visiteuse n'a pas encore son MVP.")
            }
            Self::FanFactorAlreadyRecorded(_) => {
                write!(f, "Le fan factor de cette équipe est déjà enregistré.")
            }
            Self::NotTeamEntry => write!(
                f,
                "Cette saisie se fait par camp, en « Chacun son équipe » seulement."
            ),
            Self::TeamEntryFanFactorBySide => write!(
                f,
                "En « Chacun son équipe », chaque coach saisit le fan factor de son équipe."
            ),
            Self::MatchNotStarted => write!(
                f,
                "Le match n'a pas commencé : les deux avant-matchs et les coups de pouce doivent être enregistrés."
            ),
            Self::ActionOutsideSide(_) => {
                write!(f, "Cette action appartient à l'autre équipe.")
            }
            Self::TeamEntryPostMatchBySide => write!(
                f,
                "En « Chacun son équipe », chaque coach saisit l'après-match de son équipe."
            ),
            Self::TitleIsHomeOnly => {
                write!(f, "Le titre du résumé revient à l'équipe à domicile.")
            }
            Self::SideValidated(_) => write!(
                f,
                "Cette équipe a validé son camp : il ne se modifie plus."
            ),
            Self::PostMatchMissing(_) => write!(
                f,
                "Enregistrez l'après-match de cette équipe avant de la valider."
            ),
            Self::SideNotValidated(_) => write!(
                f,
                "Cette équipe n'a pas validé son camp : il n'y a rien à retirer."
            ),
            Self::EmptyEventStream => write!(f, "aucun événement dans le stream"),
            Self::InvalidD3Roll(v) => write!(f, "jet de D3 invalide : {v} (attendu 1, 2 ou 3)"),
            Self::BudgetExceeded { spent, budget } => {
                write!(
                    f,
                    "budget dépassé : {spent} kPo dépensés pour {budget} kPo disponibles"
                )
            }
            Self::MaxQtyExceeded { uid, qty, max_qty } => {
                write!(f, "quantité invalide pour {uid} : {qty} (max {max_qty})")
            }
            Self::UnknownInducement { uid } => {
                write!(f, "coup de pouce inconnu du tier : {uid}")
            }
            Self::StarPlayerLimitExceeded => write!(f, "maximum 2 star players par équipe"),
            Self::StarPlayerConflict { uid } => {
                write!(f, "star player {uid} déjà recruté par l'équipe adverse")
            }
            Self::TeamValuesNotRecorded => {
                write!(f, "les team values ne sont pas encore enregistrées")
            }
            Self::InvalidTurn(v) => write!(f, "tour invalide : {v} (attendu 1..=16)"),
            Self::ActionNotFound(id) => write!(f, "action introuvable : {id}"),
            Self::TooManyMercenaries { requested, max } => {
                write!(f, "trop de mercenaires : {requested} demandés, max {max}")
            }
            // Sans nom d'équipe : le domaine ne connaît que le camp concerné.
            Self::CorrectionNotAllowed(blocker) => match blocker {
                CorrectionBlocker::SppAlreadySpent { .. } => {
                    write!(f, "correction impossible : des SPP ont déjà été dépensés")
                }
                CorrectionBlocker::PhaseAdvanced { .. } => {
                    write!(
                        f,
                        "correction impossible : une équipe a quitté la phase d'amélioration"
                    )
                }
                CorrectionBlocker::LaterMatchPublished { .. } => {
                    write!(
                        f,
                        "correction impossible : une équipe a publié un match plus récent"
                    )
                }
                CorrectionBlocker::EligibilityUnknown => {
                    write!(
                        f,
                        "correction impossible : l'éligibilité n'a pas pu être vérifiée"
                    )
                }
            },
        }
    }
}
