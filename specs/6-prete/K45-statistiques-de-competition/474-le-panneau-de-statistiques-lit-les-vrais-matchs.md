---
id: 474-le-panneau-de-statistiques-lit-les-vrais-matchs
parent: K45
status: approved
---

# `match_report` fournit les statistiques de la saison

**Épic :** aucune · **Ordre :** 1 · **Dépend de :** rien
**Conception :** `docs/specs/statistiques-de-competition/README.md` (révisée par
cette carte, qui fait foi)
**Remplace :** la carte `13-mock-data-competition-detail`

> **Réécrite le 2026-11-30.** Une première réalisation (commit `be30b878`, non
> intégré) calculait les statistiques dans `competitions`, à partir de sa
> projection d'affichage. Décision de l'humain : **les statistiques de match
> relèvent de `match_report`**, qui les calcule sur ses propres tables et sert
> lui-même les tableaux. `competitions` ne fait qu'accueillir le widget.

## Objectif

L'onglet Statistiques d'une compétition affiche **six tableaux** calculés sur les
comptes rendus publiés de la saison consultée, et non cinq coachs inventés
identiques pour toutes les compétitions.

## Le constat

`get_tab_stats` (`competitions/io/web/competition_detail.rs`) sert de la donnée
fictive **en production**, à ses deux sorties (fragment et page pleine) :
`mock_top_tds()`, `mock_top_casualties()`, `mock_flop_tds()`,
`mock_flop_casualties()`.

## La donnée est chez `match_report`

| Table | Ce qu'elle porte |
|---|---|
| `match_report_proj` | par compte rendu : `season_id`, `home_team_id`, `away_team_id`, `phase` |
| `match_report_actions` | par action : `match_report_id`, `team_side` (`home` / `away`), `action_json`, `is_deleted` |

`action_json` vaut `"Touchdown"`, `"Sortie"`, `"Agression"`, `"Passe"`,
`"Lancer"`, `"Mvp"`, ou un objet `{"Blesse": {…}}`.

**Vérifié en production le 2026-11-30**, en lecture seule : les 346 comptes
rendus `Published` ont tous des actions (4075 au total), et sur les 335 que l'on
peut rapprocher de l'affichage des résultats, le nombre d'actions `Touchdown`
égale le score affiché — **aucun écart**. C'est attendu : le score publié est
déjà `count_touchdowns` des actions (`app_event_publisher.rs`).

### Ce qui compte, et ce qui ne compte pas

| Tableau | Compté |
|---|---|
| Touchdowns | les actions `"Touchdown"` |
| Blessures | les actions `"Sortie"` — **pas** les `Blesse` (même règle que `count_casualties`, qui alimente l'affichage des résultats) |
| Agressions | les actions `"Agression"` |
| Passes | les actions `"Passe"` — **pas** les `"Lancer"` (lancer de coéquipier) |

**« Pour » et « contre ».** Les actions d'un camp sont ce que **son équipe** a
fait. Ce qu'une équipe **encaisse** est donc ce que l'**autre camp** du même
compte rendu a fait. L'inversion produirait des tableaux plausibles et faux —
mêmes équipes, mêmes nombres, titres échangés : un test la garde (voir Tests).

**Seuls les comptes rendus `Published`.** La phase est lue en direct : un compte
rendu dépublié ou annulé sort des statistiques aussitôt. Les actions
`is_deleted` ne comptent pas.

## La requête — une seule, dans `match_report`

`io/repository/sql/season_team_stats.sql`. Esquisse, à ajuster au schéma exact :

```sql
WITH reports AS (
    SELECT match_report_id, home_team_id, away_team_id
    FROM match_report_proj
    WHERE season_id = $1 AND phase = 'Published'
),
sides AS (  -- deux lignes par compte rendu : chaque équipe et son adversaire
    SELECT match_report_id, home_team_id AS team_id, 'home' AS own, 'away' AS opp FROM reports
    UNION ALL
    SELECT match_report_id, away_team_id, 'away', 'home' FROM reports
),
counts AS (
    SELECT match_report_id, team_side,
           count(*) FILTER (WHERE action_json = '"Touchdown"'::jsonb) AS td,
           count(*) FILTER (WHERE action_json = '"Sortie"'::jsonb)    AS cas,
           count(*) FILTER (WHERE action_json = '"Agression"'::jsonb) AS fouls,
           count(*) FILTER (WHERE action_json = '"Passe"'::jsonb)     AS passes
    FROM match_report_actions
    WHERE NOT is_deleted AND match_report_id IN (SELECT match_report_id FROM reports)
    GROUP BY match_report_id, team_side
)
SELECT s.team_id,
       COALESCE(sum(o.td), 0)::int     AS td_for,
       COALESCE(sum(x.td), 0)::int     AS td_against,
       COALESCE(sum(o.cas), 0)::int    AS cas_for,
       COALESCE(sum(x.cas), 0)::int    AS cas_against,
       COALESCE(sum(o.fouls), 0)::int  AS fouls,
       COALESCE(sum(o.passes), 0)::int AS passes
FROM sides s
LEFT JOIN counts o ON o.match_report_id = s.match_report_id AND o.team_side = s.own
LEFT JOIN counts x ON x.match_report_id = s.match_report_id AND x.team_side = s.opp
GROUP BY s.team_id
```

- **Une requête et non six** : les six tableaux viennent du même instantané et
  restent cohérents entre eux, même si une publication tombe pendant le calcul.
- **Les équipes partent des comptes rendus**, pas des actions : une équipe qui a
  joué sans rien marquer existe, à zéro — elle a sa place dans un Flop.
- **`UNION ALL`** : deux camps identiques par le hasard des chiffres sont deux
  matchs, pas un doublon.
- **`LEFT JOIN` + `COALESCE`** : un camp sans action n'a pas de ligne dans
  `counts` ; sans `COALESCE`, la somme vaudrait `NULL` et l'équipe disparaîtrait.

## Le contrat

```rust
// match_report/domain/season_stats_repository_port.rs
pub struct TeamSeasonStatsDto {
    pub team_id: String,
    pub td_for: u32, pub td_against: u32,
    pub cas_for: u32, pub cas_against: u32,
    pub fouls: u32, pub passes: u32,
}

#[async_trait]
pub trait ISeasonStatsRepository: Send + Sync {
    async fn find_season_team_stats(&self, season_id: &str)
        -> Result<Vec<TeamSeasonStatsDto>, MatchReportRepositoryError>;
}
```

DTO de lecture : les primitives y sont autorisées. **Un port à part, et non une
méthode de plus sur `IMatchReportRepository`**, dont toutes les doublures de test
devraient suivre pour une lecture qu'aucune n'utilise. Implémenté par le dépôt de
`match_report` (type et nom d'erreur à aligner sur l'existant), injecté dans son
contexte.

## Les noms d'équipe et de coach

`match_report_proj` ne porte que des identifiants. Les noms viennent du port
existant **`ITeamDataPort::find_team_info`** (`team_name`, `coach_name`), et
**seulement pour les équipes affichées** — au plus trente, cinq par tableau. On
ne résout pas les noms de toute la saison pour en montrer une partie.

Une équipe que le port ne trouve pas s'affiche **« — »** pour le coach comme pour
l'équipe : un gabarit n'invente aucune valeur (CLAUDE.md, « Un view model
transpose, il ne dérive pas »).

## Les six tableaux

```rust
// match_report/io/web/season_stats_view.rs
pub struct SeasonStatTables {
    pub top_tds: Vec<StatRow>,  pub top_casualties: Vec<StatRow>,
    pub flop_tds: Vec<StatRow>, pub flop_casualties: Vec<StatRow>,
    pub top_fouls: Vec<StatRow>, pub top_passes: Vec<StatRow>,
}
pub struct StatRow { pub rank: u32, pub coach: String, pub team: String, pub value: u32 }
```

| Tableau | Sous-titre | Clé | Seuil |
|---|---|---|---|
| Top Touchdowns | marqués | `td_for` | — |
| Top Blessures | infligées | `cas_for` | — |
| Flop Touchdowns | encaissés | `td_against` | — |
| Flop Blessures | encaissées | `cas_against` | — |
| **Top Agressions** | commises | `fouls` | **≥ 1** |
| **Top Passes** | réussies | `passes` | **≥ 1** |

**Une seule fonction de tri-et-rang**, appelée six fois avec sa clé (et son seuil)
— chaque tableau est un appel, pas une copie :

| Décision | |
|---|---|
| **Cinq lignes** par tableau | `take(5)` |
| **Ex æquo : ordre arbitraire mais stable** | valeur décroissante, puis `team_id` |
| **Rangs** | de 1 à n, consécutifs, même à ex æquo |
| **Global à la saison** | aucun filtre de poule |
| **Agressions et passes : seulement les équipes à 1 ou plus** | les agressions sont rares (161 sur 346 matchs en production) ; un top rempli de zéros n'apprend rien |

**Une structure et non six `Vec`** : six listes positionnelles d'affilée sont la
configuration exacte où deux s'intervertissent sans que le compilateur bronche.

## Les états vides

- **Saison sans compte rendu publié** : **un seul message** à la place des six
  tableaux — « Aucun match n'a encore été publié dans cette saison. » Six en-têtes
  sur six vides se liraient comme six défauts.
- **Saison jouée, mais sans agression** (ou sans passe) : ce tableau-là seul
  affiche « Aucune agression enregistrée. » (ou « Aucune passe enregistrée. »).
  Les quatre premiers tableaux ne peuvent pas être vides si un match est publié.

## L'erreur

Un échec de lecture se journalise sous `kreek::` et rend un **fragment d'erreur**
— jamais six tableaux vides, qu'on prendrait pour une saison sans match.

## Le widget

- **Route** dans `match_report/routes.rs`, au format du BC :
  `/app/{space_id}/match-report/seasons/{season_id}/stats` →
  `Routes::season_stats_widget(space_id, season_id)`.
- **Gabarit** `widgets/season-stats.html`, racine `.season-stats` avec
  `hx-disinherit="*"` (règle 3 des widgets).
- **Lecture** : tout coach connecté de l'espace, comme le compte rendu publié
  (carte 685). L'appartenance à l'espace n'est pas contrôlée ici, pas plus
  qu'ailleurs (initiative I30 du home repo).
- **Contrôleur** : lecture sans intention métier — il appelle le dépôt et le port
  d'équipe par une fonction de chargement testée, comme les onglets de lecture de
  `competitions`. Toute fonction async de `use_cases/` est instrumentée ou porte
  `arch:no-instrument` avec son motif.

## Le CSS

- Le style des tableaux **quitte** `assets/static/css/pages/competition-detail.css`
  (bloc « Stats grid » et ses règles mobiles) pour
  `assets/static/css/widgets/season-stats.css`, sous `.season-stats`, **inscrite
  au bundle** (`src/web/css_bundle.rs`). Rendu identique sur ordinateur.
- Grille 2 colonnes, **une seule sous 768 px**.
- **Mobile** : `.stats-coach` et `.stats-team` tronqués (`min-width: 0`,
  `text-overflow: ellipsis`), nom complet en `title` ; le nombre reste toujours
  visible. Aucune ligne ne déborde à 375 px.

## Ce qui change dans `competitions`

- `competition-tab-stats.html` ne contient plus que le conteneur du widget :
  `hx-get="{{ app_routes.match_report.season_stats_widget(space_id, season_id) }}"`,
  `hx-trigger="load"` — comme `competition-tab-standings.html` accueille
  `classement_widget` de `ranking`.
- `get_tab_stats` ne calcule plus rien ; `StatsTabTemplate` ne porte que ce dont
  le conteneur a besoin.
- `full_page()` perd ses quatre `Vec<StatRow>` ; ses six appelants
  (`competition_detail.rs`, `resultats_tab_controller.rs`,
  `calendrier_tab_controller.rs`) suivent.
- **Disparaissent** : `mock_top_tds`, `mock_top_casualties`, `mock_flop_tds`,
  `mock_flop_casualties`, `mock_teams` (déjà morte) et `TeamCard` (qui ne servait
  qu'à elle), `StatRow` côté `competitions`. Consommateurs vérifiés avant
  suppression (règle 4).

## Reprise de `be30b878`

Le commit non intégré reste lisible dans son worktree
(`.claude/worktrees/agent-ace0fe143205391f0`). On en reprend **par
copier-coller** (règle 5), en n'adaptant que les noms, imports et la clé :

- la fonction de tri-et-rang et ses huit tests ;
- le gabarit des tableaux et l'état vide ;
- le CSS mobile.

La requête, le port, le chargement et le contrôleur sont **réécrits** côté
`match_report` : leur source change.

## Tests

### Unitaires — sans base

| Test | Ce qu'il prouve |
|---|---|
| `top_tds_ranks_by_touchdowns_scored_descending` | le tri nominal |
| `flop_tds_ranks_by_touchdowns_conceded_descending` | le flop est le pire, pas le meilleur |
| `casualties_for_and_against_are_not_swapped` | une équipe qui inflige 20 et encaisse 1 est première du Top, pas du Flop |
| `ranks_start_at_one_and_are_consecutive` | même à ex æquo |
| `two_tied_teams_keep_the_same_order_across_calls` | arbitraire, mais stable |
| `only_five_rows_out_of_twelve_teams` | la borne |
| `fewer_than_five_teams_give_fewer_than_five_rows` | pas de bourrage |
| `no_team_gives_six_empty_tables` | l'état vide de saison |
| `teams_without_fouls_are_left_out_of_top_fouls` | le seuil à 1 (et `…_passes`) |
| `a_season_without_fouls_has_an_empty_fouls_table_only` | le message par tableau |
| `an_unknown_team_is_shown_as_a_dash` | aucun nom inventé |
| `names_are_resolved_only_for_displayed_teams` | trente au plus, pas toute la saison |
| `a_repository_failure_is_an_error_not_an_empty_state` | l'erreur |
| rendu du widget : un seul message pour une saison vide ; chaque tableau sous son titre | le gabarit |

### Intégration — vraie `PgPool` (`#[sqlx::test]`)

| Test | Ce qu'il prouve |
|---|---|
| `a_report_that_is_not_published_does_not_count` | le filtre de phase (brouillon, prêt à publier, annulé) |
| `a_report_from_another_season_does_not_count` | le filtre de saison |
| `a_deleted_action_does_not_count` | `is_deleted` |
| `a_team_counts_its_home_and_away_matches` | le `UNION ALL` — sans lui, des totaux **exactement divisés par deux**, donc plausibles |
| `a_team_without_any_action_still_appears` | les équipes partent des comptes rendus |
| `casualties_for_are_the_teams_and_against_are_the_opponents` | le sens pour / contre, en base |
| `blesse_and_lancer_are_not_counted` | ce qui ne compte pas |

Les fonctions purement HTTP (contrôleur du widget, `get_tab_stats`) sont couvertes
par l'e2e de la carte 475.

## Ce que la carte ne fait pas

- **Aucune statistique de joueur** — autre écran, autre question.
- **Aucun filtre** par poule, journée ou période.
- **Aucun flop** pour les agressions et les passes (décision de l'humain).

## Le point de surveillance

`ranking_lines` (BC `ranking`) cumule aussi des touchdowns, blessures, agressions
et passes, pour le classement. Les deux sources lisent le même compte rendu
publié et ne devraient pas diverger ; si un jour les statistiques et le
classement détaillé se contredisent, c'est la piste.

## Checklist

- [x] `match_report` : `sql/season_team_stats.sql`, `TeamSeasonStatsDto`, `ISeasonStatsRepository`, implémentation et injection dans le contexte
- [x] `season_stats_view.rs` : `SeasonStatTables`, `StatRow`, la fonction de tri-et-rang, le seuil à 1
- [x] Résolution des noms par `ITeamDataPort::find_team_info`, pour les seules équipes affichées, « — » si introuvable
- [x] Route, contrôleur et gabarit du widget, racine `.season-stats` + `hx-disinherit="*"`
- [x] États vides : un message de saison, un message par tableau agressions / passes
- [x] Erreur journalisée, fragment d'erreur et non état vide
- [x] `widgets/season-stats.css` inscrite au bundle, style retiré de `competition-detail.css`, troncature mobile
- [x] `competitions` : l'onglet accueille le widget, `full_page()` allégé, `mock_*` / `mock_teams` / `TeamCard` / `StatRow` supprimés (consommateurs vérifiés)
- [x] Reprise de `be30b878` par copier-coller pour ce qui est repris
- [x] Les tests unitaires et d'intégration ci-dessus, un test par fonction nouvelle, fonctions ≤ 20 lignes
- [ ] `make lint && make test && make check-arch`
