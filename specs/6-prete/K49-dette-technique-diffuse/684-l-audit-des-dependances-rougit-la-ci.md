---
id: 684-l-audit-des-dependances-rougit-la-ci
parent: K49
status: done
---

# L'audit des dépendances rougit la CI

**Priorité : haute** · **Fichiers :** `Cargo.lock`, `.cargo/audit.toml`

## Le constat

Le job « Audit des dépendances » (`make audit`, `cargo audit --deny warnings`)
échoue sur demo depuis le 2026-11-25 ; les autres jobs passent. Trois avis RustSec
parus depuis, sur des crates **compilées** (`cargo tree -i <crate> -e normal`) :

| Crate | Avis | Tirée par | Correctif |
|---|---|---|---|
| `cookie` 0.18.2 | RUSTSEC-2026-0594 — nonces des cookies privés répétés après un fork (6.5) | `tower-cookies` ← `axum-login`, `tower-sessions` | 0.18.3 |
| `url` 2.5.8 | RUSTSEC-2026-0592 — dépassement de pile dans `Url::origin()` sur des `blob:` imbriqués | `reqwest`, `sqlx` | 2.5.9 |
| `chrono` 0.4.45 | RUSTSEC-2026-0543 — non maintenue, sans faille connue | dépendance directe | aucun |

## Ce qui change

- `cargo update -p cookie` (0.18.3) et `cargo update -p url --precise 2.5.9`
  (entraîne `form_urlencoded` 1.2.3) : le verrou seul, `Cargo.toml` ne change pas.
- `chrono` : avis ignoré dans `.cargo/audit.toml`, avec son motif et sa date —
  exposition assumée. Son remplacement est l'initiative I31 du home repo.

## Terminé quand

`make audit` passe, `make test` et `make lint` restent verts, et la CI de demo
repasse au vert.
