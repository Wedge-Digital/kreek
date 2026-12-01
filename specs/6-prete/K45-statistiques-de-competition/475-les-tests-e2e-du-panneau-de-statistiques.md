---
id: 475-les-tests-e2e-du-panneau-de-statistiques
parent: K45
status: approved
---

# Les tests E2E du panneau de statistiques

**Épic :** aucune · **Ordre :** 2 · **Dépend de :** 474
**Conception :** la carte 474 (réécrite le 2026-11-30), qui fait foi

> **Réécrite le 2026-11-30**, avec la 474 : les statistiques sont calculées et
> servies par `match_report`, en six tableaux ; l'onglet Statistiques de
> `competitions` accueille son widget.

## Objectif

`tests/e2e/test_competition_stats.py`. Vérifier dans un navigateur que les six
tableaux de l'onglet Statistiques montrent les chiffres des comptes rendus
publiés — ce qu'aucun test unitaire ne voit : le widget chargé par l'onglet, la
requête sur les vraies tables de `match_report`, les noms résolus par le port
d'équipe.

## Les scénarios

| Scénario | Ce qu'il prouve |
|---|---|
| `test_stats_tab_shows_six_tables` | le chemin heureux : l'onglet charge le widget, les six titres sont là |
| `test_values_match_published_reports` | **le bout en bout** |
| `test_season_without_match_shows_single_empty_state` | un seul message, aucun tableau |
| `test_mobile_stats_tables_stack_without_overflow` | à 390 px : une colonne, aucune ligne ne déborde, un nom long tronqué et son nombre visible |

## Celui qui porte le poids

**`test_values_match_published_reports`** publie des comptes rendus dont il
connaît les chiffres, puis lit les six tableaux et compare **aux valeurs écrites
en dur** dans le test — jamais relues en base.

Le montage doit contenir :

- **une équipe qui joue une fois à domicile et une fois à l'extérieur** — seul
  montage où une moitié d'`UNION ALL` oubliée se voit, et ce défaut donne des
  totaux exactement divisés par deux, donc plausibles ;
- **une équipe qui inflige beaucoup de sorties en encaissant peu**, pour que
  l'inversion pour / contre la fasse passer d'un tableau à l'autre ;
- **des sorties des deux camps**, pour éprouver la moitié « extérieur » ;
- **une équipe sans agression** : absente du Top Agressions (seuil à 1) ;
- **au moins une passe et une agression** de chaque côté du terrain.

Et un compte rendu **non publié** (brouillon, par `create_draft`) qui porte des
touchdowns : ils ne doivent apparaître nulle part.

## Le montage

- **Une compétition dédiée par module**, par `build_full_competition` : aucune
  donnée partagée, sans quoi les totaux dépendraient de l'ordre d'exécution.
- **`play_match`** (`match_report_helpers.py`) publie un compte rendu au score
  voulu et pose les sorties de l'équipe à domicile (`home_sorties`). Il gagne,
  **au même modèle**, `away_sorties`, `home_fouls`, `away_fouls`,
  `home_passes`, `away_passes` (actions `SORTIE`, `AGRESSION`, `PASSE`), valeur
  par défaut 0 : ses appelants actuels ne changent pas.
- **Une blessure est une `Sortie`** : le montage n'en pose pas d'autre.

## Le mobile

La navigation mobile mène à cet onglet. Sous 768 px, l'onglet se choisit dans le
`kreek-select` `.tab-select` (la barre `.tab` est masquée). Le test vérifie,
après chargement du widget, que `scrollWidth ≤ clientWidth` pour chaque tableau
et qu'un nom d'équipe long est tronqué sans masquer sa valeur.

## Le piège de la fenêtre non câblée

L'onglet et le widget arrivent par swap HTMX. Tout clic qui suit passe par
`cliquer_quand_cable` (`htmx_helpers.py`). **Aucun `sleep`** : on attend des
conditions (le widget rendu, un titre visible), pas une durée.

## Checklist

- [ ] `tests/e2e/test_competition_stats.py`, les quatre scénarios, noms en anglais
- [ ] `play_match` : `away_sorties`, `home_fouls`, `away_fouls`, `home_passes`, `away_passes`, défaut 0
- [ ] Le montage décrit ci-dessus, dont le brouillon qui ne compte pas
- [ ] Le scénario mobile à 390 px, onglet choisi par `.tab-select`
- [ ] `cliquer_quand_cable`, **aucun `sleep`**, sélecteurs uniques (mode strict)
- [ ] Entrée dans `tests/impact-map.toml` (`match_report`, `competitions` au moins)
- [ ] `make e2e` vert
