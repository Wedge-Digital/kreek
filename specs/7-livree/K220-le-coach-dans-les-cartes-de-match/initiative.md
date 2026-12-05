---
id: K220
title: "Le coach dans les cartes de match"
status: done
---

# K220 — Le coach dans les cartes de match

Amélioration demandée le 2026-12-05 : l'onglet Calendrier d'une compétition ne
dit pas quel coach joue chaque équipe, contrairement à l'onglet Résultats — qui
le masque lui-même sur téléphone. Ajustement d'écran, sans nouvel écran : ni
grilling ni maquette. Gardée hors initiative du home repo, sur décision de
l'humain.

## Tickets

- `689-le-roster-et-le-coach-sous-chaque-equipe` — Le roster et le coach sous chaque équipe

**Livrée le 2026-12-05** : `cargo test` vert (2896 réussis) ; suite e2e
complète : 596 réussis, 7 ignorés, 8 erreurs de mise en place dans
`test_roster_edition.py` (409 au jet des erreurs coûteuses), sans rapport
avec la carte — le fichier repasse seul, 8 sur 8, deux fois.
