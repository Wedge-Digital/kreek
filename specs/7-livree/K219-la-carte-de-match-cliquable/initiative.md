---
id: K219
title: "La carte de match cliquable"
status: done
---

# K219 — La carte de match cliquable

Amélioration demandée le 2026-12-05 : sur mobile, dans « Mes matchs », il faut
viser un bouton pleine largeur sous la carte du prochain match pour le
commencer. Ajustement d'écran, sans nouvel écran : ni grilling ni maquette.
Gardée hors initiative du home repo, sur décision de l'humain.

## Tickets

- `688-la-carte-de-match-mene-a-son-action` — La carte de match mène à son action

**Livrée le 2026-12-05** : `cargo test` vert (2896 réussis) ; suite e2e
complète : 596 réussis, 7 ignorés, 8 erreurs de mise en place dans
`test_roster_edition.py` (409 au jet des erreurs coûteuses), sans rapport
avec la carte — le fichier repasse seul, 8 sur 8, deux fois.
