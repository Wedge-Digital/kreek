---
id: 686-figer-la-colonne-du-numero-dans-le-tableau-des-joueurs
parent: K217
status: approved
---

# Figer la colonne du numéro dans le tableau des joueurs

**Priorité : moyenne** · **Dépend de :** —

## Le constat

Sur mobile, le tableau des joueurs de la page d'équipe (onglet « Joueurs &
Staff ») défile à l'horizontale dans `.player-table-scroll`. Dès qu'on part vers
les caractéristiques, les compétences, les SPP ou la valeur, on perd le numéro du
joueur dont on lit la ligne.

Le tableau est celui du widget `players` :
`src/app/players/io/web/templates/player-table-fragment.html`, stylé par
`assets/static/css/widgets/players-widget.css` (colonne `.player-col-jersey` /
`.cell-jersey`, cadre `.player-table-frame` et ses dégradés `has-more-left` /
`has-more-right`).

## Ce qui change

La colonne « # » reste collée au bord gauche pendant le défilement horizontal,
en-tête compris ; le reste du tableau glisse sous elle. Le numéro seul : le nom
n'est pas figé (décision de l'humain).

## Règles et invariants

- **Fond opaque** : la cellule figée prend la couleur de sa ligne — alternance
  des lignes, survol, joueur absent (`player-absent`) — pour que rien ne défile
  en transparence dessous.
- **Séparation** : un léger trait ou une ombre à droite de la colonne figée,
  visible quand le tableau a défilé.
- **Dégradé de gauche** (`has-more-left`) : il commence après la colonne figée et
  ne la voile pas.
- **Mode édition** : la poignée de glisser-déposer (`drag-handle-cell`), qui
  précède le numéro, est figée avec lui ; le champ du numéro reste saisissable,
  et la mise en évidence d'un doublon (`has-duplicate`) reste visible.
- **Ordinateur** : aucun changement visible quand le tableau tient en largeur.
- CSS dans la feuille du widget, chargée par le bundle ; pas de JavaScript ajouté
  si `position: sticky` suffit.

## Tests

- **E2E**, en viewport mobile : on fait défiler le tableau à fond vers la droite ;
  la cellule « # » de la première ligne garde sa position horizontale et reste
  visible, l'en-tête « # » aussi. En mode édition, le champ du numéro reste
  saisissable après défilement. Entrée dans `tests/impact-map.toml`.

## Conséquences sur les données de production

Aucune : présentation seule.

## Terminé quand

Sur mobile, on fait défiler le tableau des joueurs jusqu'à la valeur sans perdre
le numéro du joueur ; la suite e2e complète reste verte.
