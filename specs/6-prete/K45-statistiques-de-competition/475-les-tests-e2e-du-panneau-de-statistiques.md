---
id: 475-les-tests-e2e-du-panneau-de-statistiques
parent: K45
status: approved
---

# Les tests E2E du panneau de statistiques

**Épic :** aucune · **Ordre :** 2 · **Dépend de :** 474  
**Dépend de** : 474-le-panneau-de-statistiques-lit-les-vrais-matchs
**Conception :** `docs/specs/statistiques-de-competition/README.md`

## Objectif

`tests/e2e/test_competition_stats.py`. Vérifier dans un navigateur que les
chiffres affichés sont ceux des rapports publiés — ce qu'aucun test unitaire ne
voit.

## Les scénarios

| Scénario | Ce qu'il prouve |
|---|---|
| `test_l_onglet_stats_affiche_les_quatre_tableaux` | le chemin heureux, après swap HTMX |
| `test_les_valeurs_correspondent_aux_rapports_publies` | **le bout en bout** |
| `test_une_saison_sans_match_affiche_l_etat_vide` | un seul message, pas quatre |

## Celui qui porte le poids

**`test_les_valeurs_correspondent_aux_rapports_publies`** publie deux rapports
dont il connaît les chiffres, puis lit les quatre tableaux et compare.

Il traverse tout : le listener de publication qui remplit
`competition_match_display_proj`, le `UNION ALL` qui recolle domicile et
extérieur, et les quatre tris.

**Il doit inclure une équipe qui joue une fois à domicile et une fois à
l'extérieur** — c'est le seul montage où une moitié d'`UNION` oubliée se voit,
et ce défaut-là donne des totaux exactement divisés par deux, donc plausibles.

Et **une équipe qui inflige beaucoup en encaissant peu**, pour que l'inversion
pour/contre la fasse basculer d'un tableau à l'autre.

## Le piège de la fenêtre non câblée

L'onglet arrive par swap HTMX. Tout clic qui suit tombe dans la fenêtre où
l'élément est peint mais pas encore câblé — le clic s'y perd sans requête, sans
erreur de console, sans rien.

```python
from htmx_helpers import cliquer_quand_cable
cliquer_quand_cable(page, '.tab[data-tab="stats"]')
```

**Aucun `sleep`.** Une durée fixe n'a aucune marge sur une machine chargée — et
c'est exactement là que la suite échoue.

## Rafraîchissement du 2026-11-30

### Un quatrième scénario : le mobile

| Scénario | Ce qu'il prouve |
|---|---|
| `test_mobile_stats_tables_stack_without_overflow` | à 390 px, les quatre tableaux s'empilent, aucune ligne ne déborde (`scrollWidth ≤ clientWidth`), un nom long est tronqué et son nombre reste visible |

La navigation mobile mène désormais à cet onglet ; la conception ne parlait que
d'ordinateur. Sur mobile, l'onglet se choisit dans le `kreek-select`
`.tab-select`, pas dans la barre `.tab` (masquée sous 768 px).

### Le montage

- **Une compétition dédiée par module**, par `build_full_competition` : aucune
  donnée partagée avec les autres tests, sans quoi les totaux dépendraient de
  l'ordre d'exécution.
- **Les rapports se publient par `play_match`** (`match_report_helpers.py`), qui
  pose les touchdowns et, par `home_sorties`, les sorties de l'équipe à domicile.
  Il lui manque **`away_sorties`** : on l'ajoute, au même modèle — sans lui,
  l'équipe extérieure ne peut rien infliger et la moitié « extérieur » de l'`UNION`
  n'est jamais éprouvée sur les blessures.
- **Une blessure, ici, est une `Sortie`** : `count_casualties` ignore les
  `Blesse`. Le montage n'en pose donc pas d'autre.
- **Les valeurs attendues sont écrites en dur** dans le test, à partir des
  scores qu'il a lui-même joués — jamais relues dans la base.

### Noms des tests

En anglais (règle 18), y compris les trois scénarios ci-dessus :
`test_stats_tab_shows_four_tables`, `test_values_match_published_reports`,
`test_season_without_match_shows_single_empty_state`.

## Checklist

- [ ] `tests/e2e/test_competition_stats.py`, les quatre scénarios, noms en anglais
- [ ] `away_sorties` ajouté à `play_match`
- [ ] Une équipe à domicile **et** à l'extérieur dans le montage, des sorties des deux côtés
- [ ] Une équipe qui inflige beaucoup et encaisse peu
- [ ] Le scénario mobile à 390 px, onglet choisi par `.tab-select`
- [ ] `cliquer_quand_cable`, **aucun `sleep`**
- [ ] Entrée dans `tests/impact-map.toml`
- [ ] `make e2e` vert
