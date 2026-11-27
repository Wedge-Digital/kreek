---
id: 682-la-barre-mobile-a-cinq-onglets
parent: I6-E1-KR
ticket: I6-E1-KR-T3
status: ready
---

# La barre mobile à cinq onglets

**Epic :** I6-E1-KR · **Besoins :** I6-B1, I6-B3, I6-B5 · **Dépend de :** 681
**Maquette :** `assets/rawpages/html/app-mobile-shell.js` (sans les badges, I29)

## Le constat

- La barre mobile (`src/web/templates/app-menu.html:103-150`) montre Compétitions ·
  Matchs · Équipes (création d'équipe) · Mes équipes · Compte (déconnexion).
- L'onglet actif vient de `extract_active_section` (`src/web/app_menu.rs:90`) :
  tout `/team/…` hors `list` allume « Créer une équipe », y compris la fiche d'une
  équipe ; l'accueil n'a pas de section.
- L'en-tête mobile porte un 👤 vers la déconnexion (`app-menu.html:98`).
- La barre latérale sur ordinateur lit les mêmes `ActiveSection`
  (`create_team_active`, `my_teams_active`).

## Ce qui change

- **La barre** : 🏠 Accueil (`news.space_home`) · 🛡️ Équipes (`my_teams`) ·
  🏈 Matchs (`my_matches`, inchangé) · 🏆 Ligue (`all_competitions`) · 👤 Moi
  (`web.me`, 681). Même `hx-*` que les onglets actuels.
- **L'onglet actif**, selon l'epic : `home` → Accueil ; `team/list` et
  `team/{id}/detail` → Équipes ; `my-matches` et `match-report` → Matchs ;
  `competitions` → Ligue ; `me`, `team/create` et `team/{id}/build` → Moi.
  Sections nouvelles ou affinées dans `ActiveSection` (`Home`, `Me`, la fiche
  d'équipe distinguée de la création).
- **La barre latérale ne change pas** : « Créer une équipe » reste allumé sur la
  création et la construction, « Mes équipes » sur la liste. Seule correction : la
  fiche d'une équipe allume « Mes équipes », et non plus « Créer une équipe ».
- **L'en-tête** : le 👤 disparaît ; le nom de l'espace ouvre toujours le tiroir.

## Fichiers touchés

`src/web/app_menu.rs`, `src/web/templates/app-menu.html`, la feuille du menu mobile
si les cinq onglets demandent un ajustement.

## Règles et invariants

- Les onglets restent dans l'ordre Accueil, Équipes, Matchs, Ligue, Moi.
- Un onglet et un seul est actif sur une page d'espace couverte par le tableau ;
  aucun ailleurs.

## Tests

Unitaires : `extract_active_section` pour chaque ligne du tableau (dont
`team/{id}/detail` et `team/{id}/build`), les prédicats d'onglet, le rendu de la
barre (cinq onglets, ordre, cibles), l'absence du 👤, la barre latérale inchangée.
Le parcours navigateur est la 683.

## Conséquences sur les données de production

Aucune. Sur mobile, « Créer une équipe » passe dans « Moi », la déconnexion aussi.

## Terminé quand

Sur mobile, la barre montre les cinq onglets dans l'ordre, chacun vers sa page,
l'onglet de la page courante actif ; l'en-tête n'a plus de 👤.
