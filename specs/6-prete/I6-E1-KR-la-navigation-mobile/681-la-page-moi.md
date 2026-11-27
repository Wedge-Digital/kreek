---
id: 681-la-page-moi
parent: I6-E1-KR
ticket: I6-E1-KR-T2
status: ready
---

# La page « Moi »

**Epic :** I6-E1-KR · **Besoins :** I6-B2 · **Dépend de :** 680
**Maquette :** `assets/rawpages/html/app-mobile-me.html`

## Le constat

- Aucune page ne regroupe le compte du coach. Sur mobile, l'onglet « Compte » et le
  👤 de l'en-tête mènent droit à la déconnexion (`src/web/templates/app-menu.html:98`
  et `:145-148`).
- Le pseudonyme est dans la session (`auth::domain::user::User.coach_name`).
- Les pages de l'hôte sous un espace passent par `space_scope` et étendent
  `app-layout.html`.

## Ce qui change

- **Route** `/app/{space_id}/me` (`web::routes::path::ME`, `Routes::me(space_id)`),
  sous `require_auth` et `space_scope`, servie par l'hôte (`src/web`). Route
  ordinaire : elle s'ouvre aussi sur ordinateur.
- **La page**, qui étend `app-layout.html`, dans l'ordre de la maquette :
  - l'identité : initiale en avatar, pseudonyme, « Coach · {nom de l'espace} » ;
  - « Mes équipes » : une ligne « Créer une équipe », vers
    `team_creation.draft_team(space_id)` ;
  - « Mes espaces » : le widget de 680, chargé avec l'espace courant ;
  - « Se déconnecter », bouton en contour vers `auth.logout()`.
- Pas d'administration (elle reste sur ordinateur).
- CSS : une feuille de page dans le bundle, scopée, sans style inline. Libellés au
  vouvoiement (règle 19).

## Fichiers touchés

`src/web/routes.rs`, `src/web/router.rs`, `src/web/` (contrôleur neuf),
`src/web/templates/` (gabarit neuf), `main.rs` si la route doit entrer dans le
périmètre de `space_scope`, une feuille CSS et `src/web/css_bundle.rs`.

## Règles et invariants

- Le contrôleur ne lit qu'un BC par port : le nom de l'espace vient de `spaces`,
  la liste est le widget de `spaces`.
- Un espace dont le coach n'est pas membre : `404`. Ce n'est pas `space_scope` qui
  le refuse — il ne contrôle que l'appartenance des ressources du chemin à l'espace,
  pas celle du coach —, mais la lecture du nom de l'espace parmi ceux du coach. La
  question des autres pages d'espace est remontée au home repo (I30).

## Tests

Unitaires : le rendu (pseudonyme, initiale, liens de création et de déconnexion,
widget chargé avec l'espace courant), la route. Le parcours navigateur est la 683.

## Conséquences sur les données de production

Aucune : lecture seule.

## Terminé quand

`/app/{space_id}/me` montre le pseudonyme du coach, « Créer une équipe », ses
espaces avec l'espace courant marqué, et « Se déconnecter ».
