---
id: 680-la-liste-des-espaces-d-un-coach
parent: I6-E1-KR
ticket: I6-E1-KR-T1
status: ready
---

# La liste des espaces d'un coach

**Epic :** I6-E1-KR · **Besoins :** I6-B2 · **Dépend de :** —
**Maquette :** `assets/rawpages/html/app-mobile-me.html`, section « Mes espaces »

## Le constat

- Le seul widget des espaces du coach est celui du tiroir
  (`spaces/io/web/controllers/widgets/spaces_sidebar_widget.rs`,
  `templates/widgets/spaces-sidebar.html`) : des tuiles `league-btn`, avec « + » et
  🔍 en icônes.
- Il reconnaît l'espace courant en comparant la page courante (`HX-Current-URL`) à
  l'accueil de chaque espace (`to_vm`) : hors de l'accueil, aucun espace n'est
  marqué. Sur la page « Moi », il n'en marquerait aucun.

## Ce qui change

- **Un widget « liste »** dans `spaces`, sous une route neuve
  (`/app/spaces/list?current={space_id}`, `Routes::spaces_list(current)`) : les
  espaces du coach en lignes, sur le modèle de la maquette (logo, nom, chevron).
  L'espace passé en `current` est marqué (« Espace courant », ✓) et n'est pas un
  lien ; les autres mènent à leur accueil (`host_layout.space_home`), avec le même
  `hx-*` et le même `space:changed` que les tuiles du tiroir.
- Deux lignes ensuite : « Rechercher une ligue » (`space_all`) et « Créer une
  ligue » (`register_space`), comme dans le tiroir.
- `hx-disinherit="*"` à la racine ; paramètres dans l'URL.
- CSS : les classes de lignes de la maquette, en feuille de composant dans le
  bundle (`css_bundle.rs`), scopée, sans style inline.
- Le widget du tiroir ne change pas.

## Fichiers touchés

`spaces/routes.rs`, `spaces/router.rs`, `spaces/io/web/controllers/widgets/`
(contrôleur neuf), `spaces/io/web/templates/widgets/` (gabarit neuf), une feuille
CSS et `src/web/css_bundle.rs`.

## Règles et invariants

- `spaces` reste extractible : il ne connaît ni la forme de la route « Moi », ni
  celle de l'accueil (fournie par `ISpacesHostLayout`).
- Un `current` qui n'est pas un espace du coach ne marque rien.
- Sans session : 401, comme le tiroir.

## Tests

Unitaires : la vue des lignes (espace courant marqué et sans lien, les autres vers
leur accueil), un `current` étranger, la route. Le parcours navigateur est la 683.

## Conséquences sur les données de production

Aucune : lecture seule.

## Terminé quand

Le widget rend les espaces du coach en lignes, l'espace courant marqué, suivis de
« Rechercher une ligue » et « Créer une ligue ».
