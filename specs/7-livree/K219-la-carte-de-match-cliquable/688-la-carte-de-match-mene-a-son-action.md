---
id: 688-la-carte-de-match-mene-a-son-action
parent: K219
status: done
---

# La carte de match mène à son action

**Priorité : moyenne** · **Dépend de :** 689-le-roster-et-le-coach-sous-chaque-equipe

## Le constat

Dans « Mes matchs » (cartes 677 et 679), le prochain match d'une équipe porte un
bouton pleine largeur sous sa carte : « Commencer », « Continuer » ou « Suivre ».
Sur mobile, toucher la carte ne fait rien et il faut viser le bouton en dessous ;
il double aussi la hauteur de chaque match.

## Ce qui change

- Toute la carte d'un match qui a une action est cliquable et mène à l'URL de
  l'action (`MatchActionVm.url`, inchangée).
- Le bouton disparaît. À la place, une pastille compacte « Commencer › »,
  « Continuer › » ou « Suivre › » s'affiche à droite de la ligne du haut
  (`.my-matches-meta`). Elle est pleine pour Commencer et Continuer, en contour
  pour Suivre, comme le bouton qu'elle remplace : on sait ce que fait le clic
  avant de toucher, et Suivre reste distinct de la saisie.
- Un match sans action (pas le prochain de son équipe) reste inerte : ni lien,
  ni survol, ni pastille.
- Même comportement sur ordinateur et sur mobile : un seul gabarit.

## Règles et invariants

- Lien de recouvrement (`position: absolute; inset: 0`) sur `.my-matches-match`,
  comme `.match-widget-link`, avec un `aria-label` qui nomme l'action et les deux
  équipes. La pastille est décorative (`aria-hidden`) : un seul lien par carte.
- Les dates et le contexte de la ligne du haut ne sont pas tronqués par la
  pastille sur 390 px. Si la place manque, c'est le contexte qui passe à la ligne.
- Le survol et l'appui suivent `.match-widget--clickable`.
- Le bouton « Nouveau match » (hors calendrier) ne change pas.
- La règle de l'action (676) ne change pas : seul le rendu change.

## Tests

- **Unitaire** (`my_matches_widget.rs`) : le rendu d'un match avec action porte
  le lien de recouvrement et la pastille ; celui d'un match sans action n'a ni
  l'un ni l'autre. Le test « Suivre est en contour » porte sur la pastille.
- **E2E** (`tests/e2e/test_my_matches.py`) : l'utilitaire `_button` vise la
  pastille et le lien de carte. S1 à S4 passent en touchant la carte, pas la
  pastille. Un test en viewport 390×844 touche le bloc des équipes et arrive
  sur l'étape attendue. `test_mobile_navigation.py` S6 reste vert.
  `tests/impact-map.toml` mis à jour.

## Conséquences sur les données de production

Aucune : présentation seule.

## Terminé quand

Sur un téléphone, toucher n'importe où sur la carte du prochain match ouvre la
saisie (ou la lecture seule pour Suivre), et la pastille dit laquelle avant le
geste ; la suite e2e complète reste verte.

## Notes de livraison

- Le lien de recouvrement couvre le bloc des équipes : Playwright refuse de
  cliquer ce bloc, le lien interceptant le pointeur — c'est la preuve que le
  toucher arrive au lien. `_follow` vise donc la carte entière aux coordonnées
  du centre du bloc, comme un doigt.
- Le second test de S2 reprend le match en 390×844 : c'est le test mobile de la
  carte. `tests/impact-map.toml` inchangé — l'entrée de `test_my_matches`
  couvrait déjà `competitions`.
