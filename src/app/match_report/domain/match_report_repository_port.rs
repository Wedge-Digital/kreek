use crate::app::match_report::domain::events::MatchReportDomainEvent;
use crate::app::match_report::domain::match_report_state::MatchReportState;
use crate::app::match_report::domain::value_objects::TeamSide;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchActionRow {
    pub action_id: String,
    /// Le camp de l'action : le journal montre les deux (carte 635).
    pub team_side: TeamSide,
    pub turn_number: i16,
    pub player_id: String,
    pub player_type: String,
    pub action_json: serde_json::Value,
    pub player_display_name: String,
    pub player_position: String,
    /// Qui l'a saisie, `None` pour une action sans événement correspondant —
    /// jamais un auteur inventé (carte 635).
    pub recorded_by: Option<String>,
    /// Le nombre de désignés d'un MVP tiré au sort, `None` pour toute autre
    /// action — un MVP saisi à la main, ou d'avant le tirage (carte 638).
    pub draw_size: Option<i16>,
}

/// Le mode de saisie d'un rapport et celui qui l'a démarré, lus sur la
/// projection (carte 631). DTO de lecture : `started_by` est vide tant que le
/// rapport n'est qu'un brouillon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryModeRow {
    pub entry_mode: String,
    pub started_by: Option<String>,
}

/// L'état de saisie du rapport rattaché à un appariement (carte 676). DTO de
/// lecture : ce qu'il faut pour décider de l'action d'un coach — la phase et
/// le démarreur pour l'avancement, la portée et le mode pour
/// `can_write_report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingEntryRow {
    pub pairing_id: String,
    pub match_report_id: String,
    pub competition_id: String,
    pub home_team_id: String,
    pub away_team_id: String,
    pub phase: String,
    pub entry_mode: String,
    /// Vide tant que le rapport n'est qu'un brouillon.
    pub started_by: Option<String>,
}

#[derive(Debug)]
pub enum RepositoryError {
    ConcurrentWrite,
    Serialization(serde_json::Error),
    Deserialization(serde_json::Error),
    Database(sqlx::Error),
    Rehydration(String),
}

impl std::fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConcurrentWrite => write!(f, "écriture concurrente détectée"),
            Self::Serialization(e) => write!(f, "erreur de sérialisation : {e}"),
            Self::Deserialization(e) => write!(f, "erreur de désérialisation : {e}"),
            Self::Database(e) => write!(f, "erreur base de données : {e}"),
            Self::Rehydration(e) => write!(f, "erreur de rehydratation : {e}"),
        }
    }
}

#[async_trait]
pub trait IMatchReportRepository: Send + Sync {
    async fn append(
        &self,
        match_report_id: &str,
        event: &MatchReportDomainEvent,
        expected_version: u64,
    ) -> Result<u64, RepositoryError>;

    /// L'espace auquel appartient ce rapport, ou `None` s'il n'existe pas
    /// (carte 324).
    ///
    /// Lue depuis la projection : `find_by_id` rejoue l'agrégat depuis l'event
    /// store, ce qui est hors de prix pour un contrôle exécuté à chaque
    /// requête.
    async fn find_space_id(&self, match_report_id: &str)
        -> Result<Option<String>, RepositoryError>;

    async fn find_by_id(
        &self,
        match_report_id: &str,
    ) -> Result<Option<MatchReportState>, RepositoryError>;

    /// Ce qu'il faut pour décider de l'accès au rapport : `(compétition,
    /// domicile, extérieur)`. Lu sur la projection, comme `find_space_id` : la
    /// garde des routes de saisie le demande à chaque requête.
    async fn find_access_scope(
        &self,
        match_report_id: &str,
    ) -> Result<Option<(String, String, String)>, RepositoryError>;

    /// Le mode de saisie et le démarreur du rapport, `None` s'il n'existe pas
    /// (carte 631). Lu sur la projection, à côté de `find_access_scope`, pour
    /// la garde de l'écriture qui le demandera à chaque requête.
    async fn find_entry_mode(
        &self,
        match_report_id: &str,
    ) -> Result<Option<EntryModeRow>, RepositoryError>;

    /// Les deux équipes du rapport : `(domicile, extérieur)`.
    ///
    /// Lue sur la projection pour la même raison que `find_space_id` :
    /// `find_by_id` rejoue l'agrégat depuis l'event store, ce qui est hors de
    /// prix pour un panneau rechargé à chaque changement de tour ou de joueur.
    async fn find_team_ids(
        &self,
        match_report_id: &str,
    ) -> Result<Option<(String, String)>, RepositoryError>;

    async fn append_many(
        &self,
        match_report_id: &str,
        events: Vec<MatchReportDomainEvent>,
        expected_version: u64,
    ) -> Result<u64, RepositoryError>;

    async fn find_id_by_pairing(&self, pairing_id: &str)
        -> Result<Option<String>, RepositoryError>;

    /// Phase courante des rapports rattachés à ces pairings, pour ceux qui en
    /// ont un. DTO de lecture : `(pairing_id, phase)`.
    ///
    /// En lot, et non un appel par pairing : l'appelant interroge parfois toute
    /// une saison d'un coup (vidage du calendrier).
    async fn find_phases_by_pairings(
        &self,
        pairing_ids: &[String],
    ) -> Result<Vec<(String, String)>, RepositoryError>;

    /// L'état de saisie des rapports **non annulés** de cet espace rattachés à
    /// ces appariements (carte 676). Un appariement sans rapport n'a pas de
    /// ligne.
    ///
    /// En lot, comme `find_phases_by_pairings` : « Mes matchs » interroge tous
    /// les prochains matchs d'un coach d'un coup.
    async fn find_entry_states_by_pairings(
        &self,
        space_id: &str,
        pairing_ids: &[String],
    ) -> Result<Vec<PairingEntryRow>, RepositoryError>;

    async fn find_id_by_round_and_teams(
        &self,
        round_id: &str,
        team_a: &str,
        team_b: &str,
    ) -> Result<Option<String>, RepositoryError>;

    /// Les actions des deux camps, de la plus récente à la plus ancienne
    /// (carte 635).
    async fn find_actions_by_match(
        &self,
        match_report_id: &str,
    ) -> Result<Vec<MatchActionRow>, RepositoryError>;

    /// Cette équipe a-t-elle, dans la saison du rapport, un **autre** rapport
    /// publié **après** lui ?
    ///
    /// Le classement est cumulatif : chaque ligne porte les totaux de l'équipe
    /// après le match. Dépublier un rapport efface ses lignes en supposant
    /// qu'elles sont les dernières de chaque équipe — un match publié depuis
    /// garderait dans ses totaux le match retiré, et la republication le
    /// compterait deux fois. C'est ce qui a gonflé le classement des Crânes
    /// Sanglants à Libourne.
    ///
    /// « Après » se lit sur la **dernière** publication de chaque rapport : un
    /// rapport corrigé puis republié prend la place de son dernier envoi, comme
    /// sa ligne de classement.
    async fn has_later_published_match(
        &self,
        team_id: &str,
        match_report_id: &str,
    ) -> Result<bool, RepositoryError>;
}
