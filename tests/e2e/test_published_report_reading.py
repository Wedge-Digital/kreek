"""Tests E2E : lire le compte rendu d'un match publié (carte 685).

Un coach de l'espace qui n'a pas joué un match en lit le compte rendu, une
fois publié, depuis l'onglet Résultats de la compétition. Les tests unitaires
éprouvent la règle de lecture (`may_read_recap`), le rendu du récapitulatif
sans écriture et les trois règles de lien ; aucun ne voit l'onglet, son lien
et la page d'arrivée ensemble, sous l'identité d'un tiers.

**Un coach inscrit par le test, et pas un compte semé.** DevCoach est admin de
l'espace : il lit tout, depuis toujours. E2E Coach 01 à 03 tiennent les
équipes de chaque `build_full_competition` : sur une base partagée, rien ne
garantit qu'ils ne coachent pas l'un des deux camps. Le lecteur est donc un
coach neuf, membre simple d'« Espace E2E », que nul autre test ne partage. Son
pseudonyme commence par `Zz` : `_space_coach_ids` (competition_lifecycle)
range les membres par pseudonyme et distribue les équipes aux premiers ; rangé
en dernier, il ne décale personne (cf. `test_mobile_navigation`).

**Une compétition dédiée, quatre équipes, une journée** : deux appariements.
L'un est joué et publié — il doit mener au récapitulatif ; l'autre est démarré
sans être publié — en cours, il mène à la saisie et le lecteur n'y a pas de
lien. Sans ce second match, le test passerait aussi bien si les liens
s'ouvraient à tous, quel que soit le statut.

**Les clics** : l'onglet Résultats est un `hx-get`, cliqué par
`cliquer_quand_cable` ; le lien du match est une ancre ordinaire.

Prérequis : `make e2e-server` (port 3211, base kreek_e2e), `make seed_e2e`.
"""

import time

import pytest
import requests
from playwright.sync_api import Page, expect

from competition_lifecycle import BASE_URL, build_full_competition
from db_helpers import query_db
from htmx_helpers import cliquer_quand_cable
from match_report_helpers import create_draft, play_match
from realtime_helpers import SEED_PASSWORD, log_in

NAME_PREFIX = "ZzReportReader"
RESULTS_TAB = ".tabs .tab[data-tab='resultats']"


# ── Le décor ──────────────────────────────────────────────────────────────────

def _register() -> str:
    """Inscrit un coach neuf, au mot de passe des comptes semés : `log_in` le
    connecte ensuite comme eux. Rend son pseudonyme."""
    name = f"{NAME_PREFIX}{time.time_ns()}"
    resp = requests.post(
        f"{BASE_URL}/auth/register",
        data={
            "coach_name": name,
            "email": f"{name.lower()}@example.test",
            "password": SEED_PASSWORD,
            "password_confirm": SEED_PASSWORD,
        },
        timeout=15,
    )
    redirect = resp.headers.get("HX-Redirect", "")
    assert redirect.endswith("/auth/register/success"), (
        f"inscription de {name} : {resp.status_code} {resp.text[:300]}"
    )
    return name


def _join_space(browser, name: str, space_id: str) -> None:
    """Le coach rejoint l'espace de la suite, par la route de l'adhésion."""
    page = browser.new_context().new_page()
    try:
        log_in(page, name)
        resp = page.request.post(
            f"{BASE_URL}/app/space/join",
            data={"space_ids": [space_id]},
            headers={"HX-Request": "true"},
        )
        assert resp.ok, f"adhésion : {resp.status} {resp.text()[:300]}"
    finally:
        page.context.close()


def _pairs(round_id: str) -> list[tuple[str, str]]:
    rows = query_db(
        "SELECT home_team_id || '|' || away_team_id FROM competition_match_day_pairings "
        f"WHERE match_day_id = '{round_id}' ORDER BY id"
    )
    return [tuple(row.strip().split("|")) for row in rows]


def _wait_status(round_id: str, home: str, status: str, timeout_s: int = 20) -> None:
    """La projection de `competitions` suit le rapport par app event : elle est
    asynchrone. On attend le statut du match, interrogé en base."""
    deadline = time.time() + timeout_s
    rows: list[str] = []
    while time.time() < deadline:
        rows = query_db(
            "SELECT match_status FROM competition_match_display_proj "
            f"WHERE round_id = '{round_id}' AND home_team_id = '{home}'"
        )
        if rows and rows[0].strip() == status:
            return
        time.sleep(0.3)
    raise AssertionError(f"match de {home} : {rows} au lieu de {status} après {timeout_s}s")


@pytest.fixture(scope="module")
def published(browser, space_id) -> dict:
    """Un match publié et un match en cours, dans une compétition où le
    lecteur n'a aucune équipe."""
    reader = _register()
    _join_space(browser, reader, space_id)

    ctx = build_full_competition(browser, space_id, num_teams=4, num_rounds=1)
    round_id = ctx["round_ids"][0].strip()
    pairs = _pairs(round_id)
    assert len(pairs) == 2, f"deux appariements attendus, {len(pairs)} obtenus"
    (played_home, played_away), (ongoing_home, ongoing_away) = pairs

    mr_id = play_match(space_id, ctx, round_id, played_home, played_away, home_td=2)
    create_draft(space_id, ctx, round_id, ongoing_home, ongoing_away)
    _wait_status(round_id, played_home, "completed")
    _wait_status(round_id, ongoing_home, "in_progress")
    return {**ctx, "space_id": space_id, "reader": reader, "mr_id": mr_id}


def _results_url(ctx: dict) -> str:
    return (
        f"{BASE_URL}/app/{ctx['space_id']}/competitions/"
        f"{ctx['competition_id']}/{ctx['season_id']}"
    )


# ── Le scénario ───────────────────────────────────────────────────────────────

def test_a_coach_who_did_not_play_reads_the_published_report(page: Page, published):
    """Depuis l'onglet Résultats, le lecteur touche le match publié et en lit le
    récapitulatif, sans rien pour y écrire ; le match en cours, lui, ne mène
    nulle part pour lui."""
    log_in(page, published["reader"])
    page.goto(_results_url(published), wait_until="load")
    cliquer_quand_cable(page, RESULTS_TAB)

    # La classe d'état est portée par le bloc lui-même : on le désigne en CSS,
    # un `filter(has=…)` ne chercherait que parmi ses descendants.
    expect(page.locator("#tab-content .match-widget")).to_have_count(2, timeout=10000)
    ongoing = page.locator("#tab-content .match-widget.match-widget--in-progress")
    played = page.locator("#tab-content .match-widget:not(.match-widget--in-progress)")
    expect(ongoing).to_have_count(1)
    expect(played).to_have_count(1)
    expect(ongoing.locator(".match-widget-link")).to_have_count(0)
    expect(played.locator(".match-widget-link")).to_have_count(1)

    played.locator(".match-widget-link").click()
    page.wait_for_url(f"**/match-report/{published['mr_id']}/recap", timeout=10000)

    expect(page.locator(".ms-hero")).to_be_visible(timeout=10000)
    expect(page.get_by_text("Retour aux résultats")).to_be_visible()
    expect(page.locator(".ms-admin-bar")).to_have_count(0)
    expect(page.locator(".ms-correct-btn")).to_have_count(0)
    expect(page.get_by_text("Corriger le rapport")).to_have_count(0)
    expect(page.get_by_text("Dépublier")).to_have_count(0)
    expect(page.locator("[hx-post*='unpublish']")).to_have_count(0)
    expect(page.locator("form[action*='recap/publish']")).to_have_count(0)
    expect(page.locator(".ms-validation-live, .ms-validation-widget")).to_have_count(0)
