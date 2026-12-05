---
id: 689-le-roster-et-le-coach-sous-chaque-equipe
parent: K220
status: done
---

# Le roster et le coach sous chaque équipe

**Priorité : moyenne** · **Dépend de :** —

## Le constat

L'onglet Calendrier d'une compétition (`competition-tab-calendrier.html`, ligne
`.cal-row`) ne montre que le nom et le logo des équipes : on ne sait pas qui
joue, donc qui contacter pour organiser le match. L'onglet Résultats affiche
« roster · coach » sous chaque équipe (`match-widget.html`, `.match-team-sub`),
mais le masque sous 768 px (`match-widget.css:114`), comme « Mes matchs » qui
utilise le même composant : sur téléphone, aucun des trois écrans ne nomme le
coach.

## Ce qui change

- **Calendrier** : sous le nom de chaque équipe, une ligne « Humains · Alice »
  (roster · coach), même style que Résultats (`--text-tiny`, `--dark-3`),
  alignée à droite pour l'équipe visiteuse.
- **Mobile** : la ligne reste visible sous 768 px dans le Calendrier, dans
  Résultats et dans « Mes matchs ». La règle `display: none` de
  `match-widget.css` est retirée.

## Règles et invariants

- Les données sont déjà lues : la ligne de requête du calendrier porte
  `home_roster_name` / `home_coach_name` (et `away_…`). `MatchCalendrierVm`
  gagne `home_roster`, `home_coach`, `away_roster`, `away_coach`. Aucune requête
  ni aucun port ne change.
- Sur 390 px, nom et sous-ligne se tronquent avec « … » sur une ligne
  (`min-width: 0` sur le bloc texte, `text-overflow: ellipsis`). Ils ne
  repoussent ni le logo ni le « VS », et la ligne ne passe pas sur deux lignes.
- Le lien de saisie de la ligne (`.cal-row-link`) et son recouvrement ne
  changent pas.
- Un coach dont le nom est introuvable affiche ce que la requête rend : même
  repli que Résultats, rien d'inventé.

## Tests

- **Unitaire** (`calendrier_tab_controller.rs`) : le rendu d'une ligne contient
  « Humains · Alice » et « … · Bob » pour l'équipe visiteuse.
- **E2E** : dans un test existant du calendrier, la ligne d'un match montre le
  roster et le coach des deux équipes, en 1280 px et en 390×844 ; en 390×844,
  la sous-ligne de Résultats est visible. `tests/impact-map.toml` mis à jour.

## Conséquences sur les données de production

Aucune : présentation seule.

## Terminé quand

Sur un téléphone, l'onglet Calendrier d'une compétition dit pour chaque match
qui joue quelle équipe, et Résultats aussi ; la suite e2e complète reste verte.

## Notes de livraison

- **Un coach sans nom** : la suite e2e crée ses équipes avec un `coach_name`
  vide (K190, `build_and_submit_team_http`) — 622 matchs sur 669 de la base
  e2e. La ligne affichait alors « Zéphyriens · ». Le séparateur n'est plus
  rendu que si le coach a un nom, dans le calendrier comme dans
  `match-widget.html` (Résultats, Mes matchs, matchs d'une équipe). Sur la
  base de démo, copie de la production : aucun nom vide (0 sur 278 équipes,
  0 sur 764 matchs).
- **L'e2e n'éprouve donc pas le nom du coach**, seulement le roster et
  l'absence de séparateur orphelin ; le rendu « Humains · Alice » est éprouvé
  par les tests unitaires du calendrier. K190 lèvera cette limite.
- **Résultats en mobile** : la base e2e n'a pas de match joué dans la
  compétition du test ; la visibilité mobile de la sous-ligne du composant
  partagé est éprouvée dans « Mes matchs » (S6), qui l'emploie.
- **L'ordre de l'équipe visiteuse** : le calendrier rend « Orques · Bob »,
  Résultats « Bob · Orques » (en miroir). Laissé tel que la carte l'a validé.
