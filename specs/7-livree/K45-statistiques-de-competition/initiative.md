---
id: K45
title: "Statistiques d'une compétition — brancher le panneau"
status: done
conception: docs/specs/statistiques-de-competition/
---

# K45 — Statistiques d'une compétition — brancher le panneau

Initiative créée à la migration vers le kanban de la spec factory (2026-11-19), à partir de la conception de la fonctionnalité `docs/specs/statistiques-de-competition/` (workflow feature). Ses cartes y sont listées dans les `08-cards.md`.

Conception : [`docs/specs/statistiques-de-competition/`](../../../docs/specs/statistiques-de-competition/)

**Révisée le 2026-11-30** : les statistiques sont calculées et servies par
`match_report` (décision de l'humain), en six tableaux — les quatre d'origine,
plus Top Agressions et Top Passes, sans flop. `competitions` accueille le widget.
Les cartes 474 et 475, réécrites, font foi sur la conception.

## Tickets

- `474-le-panneau-de-statistiques-lit-les-vrais-matchs` — `match_report` fournit les statistiques de la saison
- `475-les-tests-e2e-du-panneau-de-statistiques` — Les tests E2E du panneau de statistiques

**Livrée le 2026-12-01** : suite e2e complète verte (602 réussis, 7 ignorés),
après correction du montage de la 475 — le sens d'un match suivait le tirage
des appariements — et du conflit de version des gestes d'inscription (K218),
que la même suite avait révélé.
