---
id: 687-relire-et-retenter-les-gestes-d-inscription-sur-conflit
parent: K218
status: approved
---

# Relire et retenter les gestes d'inscription sur conflit de version

**Priorité : haute** · **Dépend de :** —

## Le constat

`test_my_teams_page.py` tombait en erreur, seul comme dans la suite :
`reject_enrollment : 500`. L'équipe venait d'être soumise ; son flux
d'événements montre `TeamCreated` (v1) puis `TeamValueRecomputed` (v2), écrit
34 ms plus tard par l'écouteur du recalcul de valeur. Le rejet avait lu la v1
et appendu à la v1 : `ConcurrentWrite`, rendu en 500. Le même rejet, rejoué
plus tard, passait.

La même forme — lire, décider, appender à la version lue, sans nouvel essai —
est celle des trois gestes d'inscription : valider (`approve_enrollment`, aussi
appelé par l'inscription automatique, qui suit la création de près), rejeter
(`reject_enrollment`), renvoyer (`dismiss_team`).

## Le correctif

Le remède de la carte 664 (recalcul de valeur), rendu commun :
`use_cases/decide_and_append.rs` relit l'équipe, redemande la décision à
l'agrégat sur l'état relu, et appende — au plus trois fois sur
`ConcurrentWrite`. Un refus de l'agrégat ne se retente pas ; au-delà de trois
conflits, l'erreur sort telle quelle et se journalise comme avant. Chaque
nouvel essai est annoncé en `warn` sous `kreek::`.

Les trois use cases délèguent à ce helper ; leurs types d'erreur et leurs
appelants ne changent pas.

## Les tests

- `decide_and_append` : ajout du premier coup ; relecture et succès après un
  conflit ; succès à la dernière tentative ; abandon après trois conflits, sans
  rien écrire ; un refus n'est pas retenté ; équipe introuvable.
- Les trois use cases : correspondance des erreurs ; un conflit ne fait plus
  échouer le rejet ni la validation (qui écrit bien `TeamEnrolled`) ; la
  validation refuse une équipe déjà inscrite.
- e2e : `test_my_teams_page.py`, qui tombait, repasse (trois passes).

## Checklist

- [x] `decide_and_append` et ses tests
- [x] `approve_enrollment`, `reject_enrollment`, `dismiss_team` délèguent
- [x] `make lint`, `make test`, `make check-arch`
- [x] `test_my_teams_page.py` vert, trois passes
