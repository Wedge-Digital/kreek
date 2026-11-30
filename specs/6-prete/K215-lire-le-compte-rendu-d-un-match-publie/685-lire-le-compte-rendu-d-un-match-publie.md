---
id: 685-lire-le-compte-rendu-d-un-match-publie
parent: K215
status: approved
---

# Lire le compte rendu d'un match publié

**Priorité : haute** · **Dépend de :** —

## Le constat

Un coach de l'espace qui n'a pas joué un match ne peut pas en lire le compte rendu,
même publié. Il y arrive d'ordinaire par l'onglet Résultats d'une compétition.
Deux verrous, qui suivent la même règle — admin de l'espace, admin de la
compétition, ou coach d'une des deux équipes :

- **la page** : `get_recap` (`match_report/io/web/recap_controller.rs`) répond
  `403` via `is_authorized` (`match_report/use_cases/match_report_access_service.rs`) ;
- **les liens** : trois listes de `competitions` retirent le lien d'un match à un
  tiers, et la carte n'est pas cliquable :
  - l'onglet **Résultats** d'une compétition (`competitions/io/web/resultats_view.rs`,
    `ResultAuthorization::allows`) ;
  - l'onglet **Matchs** de la fiche d'une équipe (`widgets/team_matches_widget.rs`,
    par le même calcul) ;
  - les **derniers résultats** de l'accueil (`latest_results_view.rs`,
    `LatestResultsAuthorization::allows`).

Dans la projection de `competitions`, `match_status = 'completed'` ⇔ compte rendu
publié, et `match_report_url` vise alors le récapitulatif
(`match_report_published_listener.rs`). Dépublier repasse le match en
`in_progress` ; annuler efface le lien.

## Ce qui change

- **`match_report`** : le récapitulatif d'un compte rendu **publié**
  (`MatchReportState::Published`) est lisible par tout coach connecté. Un compte
  rendu prêt à publier mais non publié (`ReadyToPublish`) reste réservé, comme
  aujourd'hui, aux admins et aux deux coachs.
- **Rien ne change pour l'écriture** : publier, valider son camp, retirer sa
  validation, corriger, dépublier gardent leur règle (`can_write`,
  `sides_writable_by`, les gardes des `POST`). Un tiers ne voit ni bouton, ni zone
  de correction, ni widget de validation.
- **`competitions`** : dans les trois listes, un match `completed` porte son lien
  pour tous. Les matchs à venir et en cours gardent le filtre actuel : ils mènent
  à la saisie.

## Règles et invariants

- La lecture publique ne concerne que l'état `Published` ; aucun autre état ne
  s'ouvre à un tiers.
- Une seule définition de la règle de lecture dans `match_report` (le service
  d'accès), pas un prédicat de plus dans le contrôleur.
- L'appartenance du coach à l'espace n'est pas contrôlée ici, pas plus qu'ailleurs :
  c'est l'initiative I30 du home repo.

## Tests

- **Unitaires** : la règle de lecture (tiers sur `Published` : oui ; tiers sur
  `ReadyToPublish` : non ; admins et coachs du match : inchangés) ; le rendu du
  récapitulatif pour un tiers, sans bouton d'écriture ; les trois règles de lien
  (tiers sur un match `completed` : lien ; tiers sur `in_progress` ou à venir :
  pas de lien).
- **E2E** : un coach qui n'a pas joué le match ouvre l'onglet Résultats de la
  compétition, touche le match publié et lit le récapitulatif — sans « Corriger »
  ni « Dépublier ». Entrée dans `tests/impact-map.toml`.

## Conséquences sur les données de production

Aucune : lecture seule, pas de migration.

## Terminé quand

Un coach qui n'a pas joué un match publié l'ouvre depuis l'onglet Résultats et en
lit le compte rendu, sans pouvoir y écrire ; la suite e2e complète reste verte.
