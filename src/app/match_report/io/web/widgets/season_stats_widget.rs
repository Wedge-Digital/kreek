//! Les statistiques d'une saison, en widget :
//! `GET /app/{space_id}/match-report/seasons/{season_id}/stats` (carte 474).
//!
//! Chargé par l'onglet Statistiques d'une compétition, qui ne fait que
//! l'accueillir : les statistiques de match relèvent de `match_report`, qui les
//! calcule sur ses propres tables.
//!
//! Lecture ouverte à tout coach connecté de l'espace, comme le compte rendu
//! publié (carte 685).

use crate::app::match_report::domain::match_report_repository_port::RepositoryError;
use crate::app::match_report::io::web::season_stats_view::{
    load_season_stat_tables, SeasonStatTables,
};
use crate::state::AppState;
use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};

#[derive(Template)]
#[template(path = "widgets/season-stats.html")]
pub struct SeasonStatsWidgetTemplate {
    pub tables: SeasonStatTables,
    /// La lecture a échoué : un message d'erreur, **jamais** six tableaux
    /// vides, qu'on prendrait pour une saison sans match.
    pub failed: bool,
}

impl IntoResponse for SeasonStatsWidgetTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => {
                tracing::error!("season-stats.html: {e}");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

pub async fn get_season_stats_widget(
    Path((_space_id, season_id)): Path<(String, String)>,
    State(state): State<AppState>,
) -> Response {
    let ctx = &state.match_report;
    let repo = ctx.season_stats_repo.as_ref();
    let loaded = load_season_stat_tables(repo, ctx.team_data.as_ref(), &season_id).await;
    widget_of(loaded, &season_id).into_response()
}

/// Un échec de lecture se journalise sous `kreek::` et rend le fragment
/// d'erreur. Il part en 200 : htmx ne remplace rien sur un 5xx
/// (`app-layout.html`), et l'onglet resterait sur « Chargement… ».
fn widget_of(
    loaded: Result<SeasonStatTables, RepositoryError>,
    season_id: &str,
) -> SeasonStatsWidgetTemplate {
    match loaded {
        Ok(tables) => SeasonStatsWidgetTemplate {
            tables,
            failed: false,
        },
        Err(e) => {
            tracing::error!("season stats {season_id}: {e}");
            SeasonStatsWidgetTemplate {
                tables: SeasonStatTables::default(),
                failed: true,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::match_report::io::web::season_stats_view::StatRow;

    fn row(team: &str) -> StatRow {
        StatRow {
            rank: 1,
            coach: format!("Coach {team}"),
            team: team.into(),
            value: 4,
        }
    }

    fn render(tables: SeasonStatTables, failed: bool) -> String {
        SeasonStatsWidgetTemplate { tables, failed }
            .render()
            .unwrap()
    }

    /// Chaque tableau porte une équipe à lui, pour vérifier qu'elle sort sous
    /// son propre titre.
    fn six_tables() -> SeasonStatTables {
        SeasonStatTables {
            top_tds: vec![row("TopTd")],
            top_casualties: vec![row("TopCas")],
            flop_tds: vec![row("FlopTd")],
            flop_casualties: vec![row("FlopCas")],
            top_fouls: vec![row("TopFoul")],
            top_passes: vec![row("TopPass")],
        }
    }

    /// Le contenu entre un titre et le suivant.
    fn section<'a>(html: &'a str, title: &str) -> &'a str {
        let start = html.find(title).expect(title);
        let rest = &html[start..];
        let end = rest[1..]
            .find("stats-table-header")
            .map_or(rest.len(), |i| i + 1);
        &rest[..end]
    }

    #[test]
    fn an_empty_season_renders_a_single_message() {
        let html = render(SeasonStatTables::default(), false);

        assert_eq!(html.matches("Aucun match n'a encore été publié").count(), 1);
        assert!(!html.contains("stats-table"));
    }

    #[test]
    fn each_table_is_rendered_under_its_own_title() {
        let html = render(six_tables(), false);

        assert!(section(&html, "Top Touchdowns").contains("TopTd"));
        assert!(section(&html, "Top Blessures").contains("TopCas"));
        assert!(section(&html, "Flop Touchdowns").contains("FlopTd"));
        assert!(section(&html, "Flop Blessures").contains("FlopCas"));
        assert!(section(&html, "Top Agressions").contains("TopFoul"));
        assert!(section(&html, "Top Passes").contains("TopPass"));
    }

    #[test]
    fn a_season_without_fouls_or_passes_says_so_per_table() {
        let tables = SeasonStatTables {
            top_fouls: vec![],
            top_passes: vec![],
            ..six_tables()
        };

        let html = render(tables, false);

        assert!(section(&html, "Top Agressions").contains("Aucune agression enregistrée."));
        assert!(section(&html, "Top Passes").contains("Aucune passe enregistrée."));
        assert!(section(&html, "Top Touchdowns").contains("TopTd"));
    }

    #[test]
    fn the_widget_root_is_isolated_from_its_host() {
        let html = render(six_tables(), false);

        assert!(html.contains(r#"class="season-stats" hx-disinherit="*""#));
    }

    #[test]
    fn a_failed_read_renders_the_error_fragment_not_an_empty_season() {
        let widget = widget_of(Err(RepositoryError::Rehydration("panne".into())), "s");

        let html = widget.render().unwrap();

        assert!(html.contains("momentanément indisponibles"));
        assert!(!html.contains("Aucun match n'a encore été publié"));
    }

    #[test]
    fn a_successful_read_renders_the_tables() {
        let widget = widget_of(Ok(six_tables()), "s");

        assert!(!widget.failed);
        assert_eq!(widget.tables, six_tables());
    }
}
