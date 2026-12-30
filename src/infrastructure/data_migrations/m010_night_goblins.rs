//! Carte 691 — ouvrir les Gobelins de la Nuit aux saisons déjà réglées.
//!
//! # Pourquoi une migration
//!
//! Une saison **recopie** la liste de ses rosters au moment où l'on règle ses
//! tiers. Un roster ajouté au corpus ensuite n'apparaît donc que dans les
//! saisons créées après lui.
//!
//! # Où elle l'ajoute
//!
//! Dans le tier qui contient déjà les Gobelins, l'équipe la plus proche. C'est
//! ce qui respecte à la fois le classement choisi par le commissaire et les
//! listes volontairement fermées : une saison qui n'autorise pas les Gobelins
//! — une ligue réservée au Chaos, par exemple — reste telle quelle.
//!
//! # Ce qu'elle ne touche pas
//!
//! Rien d'autre que cette liste, et seulement par ajout. Le JSON est modifié
//! en place, sans passer par `CompetitionRules` : le relire puis le réécrire
//! par le domaine poserait des valeurs par défaut dans les saisons anciennes.
//!
//! Les brouillons d'équipe portent leur propre copie des règles : ceux qui sont
//! déjà ouverts gardent la leur.
//!
//! # Un corpus sans cette équipe
//!
//! Le corpus est fourni par l'exploitant, et le jeu de démonstration n'a pas
//! les Gobelins de la Nuit. Y inscrire un roster inconnu casserait la création
//! d'équipe : la migration le dit en `warn` et ne fait rien. Elle est marquée
//! quand même — les références doivent être à jour **avant** ce démarrage.

use crate::infrastructure::data_migrations::DataMigration;
use crate::state::AppState;
use async_trait::async_trait;
use serde_json::Value;
use sqlx::{Postgres, Transaction};

const NIGHT_GOBLIN: &str = "NIGHT_GOBLIN";
const GOBLIN: &str = "GOBLIN";

pub struct OpenNightGoblins;

#[async_trait]
impl DataMigration for OpenNightGoblins {
    fn nom(&self) -> &'static str {
        "691-gobelins-de-la-nuit"
    }

    async fn executer(
        &self,
        state: &AppState,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<usize, String> {
        if state
            .references
            .repository
            .find_team_by_uid(NIGHT_GOBLIN)
            .is_none()
        {
            tracing::warn!("le corpus ne connaît pas les Gobelins de la Nuit, rien à faire");
            return Ok(0);
        }
        open_in_every_season(tx).await
    }
}

async fn open_in_every_season(tx: &mut Transaction<'_, Postgres>) -> Result<usize, String> {
    let seasons: Vec<(String, Value)> = sqlx::query_as(
        "SELECT id, rules FROM competition_seasons
         WHERE rules IS NOT NULL
         ORDER BY id
         FOR UPDATE",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| format!("lecture des saisons : {e}"))?;

    let mut touched = 0;
    for (season_id, mut rules) in seasons {
        if !add_beside_goblins(&mut rules) {
            continue;
        }
        sqlx::query("UPDATE competition_seasons SET rules = $2 WHERE id = $1")
            .bind(&season_id)
            .bind(&rules)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("écriture de la saison {season_id} : {e}"))?;
        touched += 1;
    }
    Ok(touched)
}

/// Ajoute le roster au tier des Gobelins. `false` si la saison n'a pas à
/// changer : aucun tier ne les autorise, ou le roster y est déjà — dans
/// n'importe quel tier, puisqu'il ne peut figurer que dans un seul.
fn add_beside_goblins(rules: &mut Value) -> bool {
    let Some(tiers) = rules.get_mut("tiers").and_then(Value::as_array_mut) else {
        return false;
    };
    if tiers.iter().any(|tier| allows(tier, NIGHT_GOBLIN)) {
        return false;
    }
    let Some(rosters) = tiers
        .iter_mut()
        .find(|tier| allows(tier, GOBLIN))
        .and_then(|tier| tier.get_mut("rosters"))
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    rosters.push(Value::from(NIGHT_GOBLIN));
    true
}

fn allows(tier: &Value, roster: &str) -> bool {
    tier.get("rosters")
        .and_then(Value::as_array)
        .is_some_and(|rosters| rosters.iter().any(|r| r == roster))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::data_migrations::appliquer;
    use serde_json::json;

    /// Des champs voisins sont posés exprès : ils doivent ressortir intacts.
    fn rules(tiers: &[&[&str]]) -> Value {
        let tiers: Vec<Value> = tiers
            .iter()
            .enumerate()
            .map(|(i, rosters)| {
                json!({
                    "name": format!("Tier {}", i + 1),
                    "budget": 1000 + i,
                    "starting_xp": 0,
                    "rosters": rosters,
                    "inducements": ["BRIBES"],
                    "star_players": ["GRAK_AND_CRUMBLEBERRY"],
                })
            })
            .collect();
        json!({ "tiers": tiers, "ranking_rules": { "win_points": 3 } })
    }

    #[test]
    fn a_single_tier_receives_the_roster_and_nothing_else_changes() {
        let mut season = rules(&[&["AMAZON", "GOBLIN", "ORC"]]);
        assert!(add_beside_goblins(&mut season));
        assert_eq!(
            season,
            rules(&[&["AMAZON", "GOBLIN", "ORC", "NIGHT_GOBLIN"]])
        );
    }

    #[test]
    fn with_several_tiers_it_joins_the_one_of_the_goblins() {
        let mut season = rules(&[&["ORC"], &["SKAVEN"], &["GOBLIN", "OGRE"]]);
        assert!(add_beside_goblins(&mut season));
        assert_eq!(
            season,
            rules(&[&["ORC"], &["SKAVEN"], &["GOBLIN", "OGRE", "NIGHT_GOBLIN"]])
        );
    }

    /// Une ligue réservée au Chaos reste réservée au Chaos.
    #[test]
    fn a_season_without_goblins_is_left_untouched() {
        let mut season = rules(&[&["CHAOS_CHOSEN", "KHORNE", "NURGLE"]]);
        let before = season.clone();
        assert!(!add_beside_goblins(&mut season));
        assert_eq!(season, before);
    }

    /// Le commissaire l'a déjà placé ailleurs : le remettre près des Gobelins
    /// le ferait figurer dans deux tiers, ce que le domaine refuse.
    #[test]
    fn a_roster_already_placed_in_another_tier_is_not_added_twice() {
        let mut season = rules(&[&["NIGHT_GOBLIN"], &["GOBLIN"]]);
        let before = season.clone();
        assert!(!add_beside_goblins(&mut season));
        assert_eq!(season, before);
    }

    #[test]
    fn a_season_without_any_tier_is_left_untouched() {
        for mut season in [rules(&[]), json!({}), Value::Null] {
            assert!(!add_beside_goblins(&mut season));
        }
    }

    async fn season(pool: &sqlx::PgPool, id: &str, rules: Option<Value>) {
        sqlx::query(
            "INSERT INTO competitions (id, name, space_id, logo)
             VALUES ('competition', 'Ligue', 'space', '')
             ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO competition_seasons (id, competition_id, name, rules)
             VALUES ($1, 'competition', 'Saison', $2)",
        )
        .bind(id)
        .bind(rules)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn rules_of(pool: &sqlx::PgPool, id: &str) -> Option<Value> {
        sqlx::query_scalar("SELECT rules FROM competition_seasons WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[sqlx::test]
    async fn only_the_seasons_open_to_goblins_are_written(pool: sqlx::PgPool) {
        season(&pool, "open", Some(rules(&[&["GOBLIN"]]))).await;
        season(&pool, "closed", Some(rules(&[&["VAMPIRE"]]))).await;
        season(&pool, "draft", None).await;

        let mut tx = pool.begin().await.unwrap();
        let touched = open_in_every_season(&mut tx).await.unwrap();
        tx.commit().await.unwrap();

        assert_eq!(touched, 1);
        assert_eq!(
            rules_of(&pool, "open").await,
            Some(rules(&[&["GOBLIN", "NIGHT_GOBLIN"]]))
        );
        assert_eq!(
            rules_of(&pool, "closed").await,
            Some(rules(&[&["VAMPIRE"]]))
        );
        assert_eq!(rules_of(&pool, "draft").await, None);
    }

    /// Le corpus de démonstration ne connaît pas l'équipe : aucune saison ne
    /// doit se mettre à citer un roster introuvable.
    #[sqlx::test]
    async fn a_corpus_without_the_team_changes_nothing(pool: sqlx::PgPool) {
        season(&pool, "open", Some(rules(&[&["GOBLIN"]]))).await;
        let state = crate::compose(crate::config::AppConfig::for_tests(), pool.clone()).await;

        appliquer(&state, &pool, vec![Box::new(OpenNightGoblins)])
            .await
            .unwrap();

        assert_eq!(rules_of(&pool, "open").await, Some(rules(&[&["GOBLIN"]])));
    }
}
