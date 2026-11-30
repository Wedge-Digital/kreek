---
id: I6-E1-KR
title: "La navigation mobile"
status: done
origine: kreek-homerepo:initiatives/5-realisation/I6-la-navigation-mobile/I6-E1-la-navigation-mobile
---

# I6-E1-KR — La navigation mobile

Epic composant reçue du home repo (`I6-E1`, projection du 2026-11-27). Le besoin,
les décisions et les scénarios S1 à S7 sont dans l'initiative I6 du home repo
(`grilling.md`, `I6-E1-…/epic.md`). **Maquettes :** `assets/rawpages/html/app-mobile-me.html`,
la barre dans `assets/rawpages/html/app-mobile-shell.js` (sans ses badges, reportés
en I29).

## La fonction

Sur mobile, la barre du bas devient Accueil · Équipes · Matchs · Ligue · Moi, et
l'onglet de la page courante s'allume. « Moi » est une page neuve : le pseudonyme
du coach, « Créer une équipe », ses espaces et « Se déconnecter ». Le 👤 de
l'en-tête disparaît. Sur ordinateur, rien ne change.

## Les tickets

| Carte | Ticket | Intitulé | Dépend de |
|---|---|---|---|
| 680 | I6-E1-KR-T1 | La liste des espaces d'un coach | — |
| 681 | I6-E1-KR-T2 | La page « Moi » | 680 |
| 682 | I6-E1-KR-T3 | La barre mobile à cinq onglets | 681 |
| 683 | I6-E1-KR-T4 | Les tests e2e de la navigation mobile | 682 |

## Ce qui commande l'ordre

680 (`spaces`) fournit le widget que 681 pose dans la page « Moi » de l'hôte. 682
mène l'onglet « Moi » vers cette page. 683 rejoue les scénarios.

## Terminé quand

Les scénarios S1 à S7 de `I6-E1` passent dans la suite e2e.

**Livrée le 2026-11-30** : suite e2e complète verte (595 réussis, 7 ignorés).
