---
id: 683-les-tests-e2e-de-la-navigation-mobile
parent: I6-E1-KR
ticket: I6-E1-KR-T4
status: ready
---

# Les tests e2e de la navigation mobile

**Epic :** I6-E1-KR · **Besoins :** I6-B6 · **Dépend de :** 682

## Le constat

- Les tests qui touchent la barre mobile la gardent par `.mobile-tabbar`
  (`test_recruitment_phase`, `test_dismissals_phase`) ou par l'onglet « Matchs »
  (`test_my_matches`, `test_competition_hors_calendrier`) : tous deux inchangés.
- Les tests sur ordinateur passent par `.sub-menu-btn`, inchangé.
- À vérifier : aucun test ne passe par l'onglet « Compte », le 👤 de l'en-tête ou
  les onglets « Compétitions », « Équipes » et « Mes équipes » de la barre.

## Ce qui change

- **`tests/e2e/test_mobile_navigation.py`** (nouveau) : les scénarios S1 à S7 de
  I6-E1, en viewport mobile sauf S7 :
  - S1 : les cinq onglets dans l'ordre, chacun ouvre sa page ;
  - S2 : l'onglet actif sur chaque page du tableau, dont la fiche d'une équipe
    (Équipes) et sa création (Moi) ;
  - S3 : « Moi » montre le pseudonyme ; « Créer une équipe » mène à la création ;
  - S4 : un coach de deux espaces voit l'espace courant marqué ; toucher l'autre
    ouvre son accueil ;
  - S5 : « Se déconnecter » ramène à la connexion ;
  - S6 : pas de 👤 dans l'en-tête ; le nom de l'espace ouvre le tiroir ;
  - S7 : sur ordinateur, la barre latérale est inchangée et `/me` s'ouvre.
- Les tests existants qui passeraient par un onglet retiré : ajustés.
- `tests/impact-map.toml` : l'entrée du nouveau fichier.

## Règles et invariants

- Aucune attente fixe ; `cliquer_quand_cable` sur le contenu injecté.
- Un coach dédié par scénario qui change d'espace ou se déconnecte (base de test
  partagée).

## Tests

Cette carte est le test.

## Conséquences sur les données de production

Aucune.

## Terminé quand

`test_mobile_navigation` passe, et la suite e2e complète reste verte.
