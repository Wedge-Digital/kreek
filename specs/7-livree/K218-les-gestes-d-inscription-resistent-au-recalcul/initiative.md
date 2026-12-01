---
id: K218
title: "Les gestes d'inscription résistent au recalcul de valeur"
status: done
---

# K218 — Les gestes d'inscription résistent au recalcul de valeur

Défaut trouvé le 2026-12-01 par la suite e2e complète, pendant la livraison de
K45 : le rejet d'une inscription répondait 500 sur une équipe tout juste
soumise. Correction côté produit, sans nouvel écran : ni grilling ni maquette.

## Tickets

- `687-relire-et-retenter-les-gestes-d-inscription-sur-conflit` — Relire et retenter les gestes d'inscription sur conflit de version

**Livrée le 2026-12-01** : `make test` vert (2893 réussis) ; suite e2e
complète verte (602 réussis, 7 ignorés), `test_my_teams_page.py` compris.
