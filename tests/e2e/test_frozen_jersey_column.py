"""Tests E2E — la colonne du numéro reste figée sur mobile (carte 686).

Sous 768 px, le tableau des joueurs de la fiche d'équipe défile à l'horizontale
dans `.player-table-scroll`. La colonne « # » est en `position: sticky` : elle
doit garder sa place pendant que le reste glisse dessous, en-tête compris, et
son champ doit rester saisissable en mode édition.

Ce que seul un navigateur voit : la règle CSS peut exister et ne rien figer —
un ancêtre en `overflow`, une cellule recouverte par sa voisine. Le test mesure
donc des positions à l'écran et ce qui se trouve réellement sous le doigt.

Prérequis : serveur kreek lancé en dev (BYPASS_AUTH=true), `make seed_e2e`.
"""

import re

import pytest
from playwright.sync_api import Page, expect

from competition_lifecycle import BASE_URL, build_full_competition

MOBILE = {"width": 390, "height": 844}

# Le tableau du staff porte lui aussi `player-table` : tout est préfixé par la
# racine du widget joueurs.
WIDGET = ".players-widget"
FRAME = f"{WIDGET} .player-table-frame"
SCROLL = f"{WIDGET} .player-table-scroll"
HEADER_JERSEY = f"{WIDGET} th.player-col-jersey"
FIRST_ROW = f"{WIDGET} tbody tr.player-table-row"


@pytest.fixture(scope="module")
def team_ctx(browser, space_id):
    """Une compétition dédiée : l'équipe enrôlée est « Prête à jouer », seul
    état où le bandeau propose « Modifier l'effectif ». Rien n'est enregistré,
    l'effectif n'est donc jamais modifié."""
    full = build_full_competition(browser, space_id, num_teams=2, num_rounds=1)
    return {"space_id": space_id, "team_id": full["team_ids"][0]}


def _open_on_mobile(page: Page, ctx: dict) -> None:
    # Le viewport est posé **avant** la navigation : le tableau doit naître
    # étroit, comme sur un téléphone.
    page.set_viewport_size(MOBILE)
    page.goto(f"{BASE_URL}/app/{ctx['space_id']}/teams/{ctx['team_id']}", wait_until="load")
    expect(page.locator(FIRST_ROW).first).to_be_visible(timeout=10000)
    # En 390 × 844, le tableau commence sous le bas de l'écran : on l'y ramène,
    # sans quoi « dans le viewport » et `elementFromPoint` échouent pour une
    # raison qui n'a rien à voir avec la colonne figée. Posé juste sous
    # `.mobile-header`, fixe, qui recouvrirait sinon l'en-tête du tableau.
    page.locator(SCROLL).evaluate(
        """el => {
            const header = document.querySelector('.mobile-header');
            const offset = header ? header.getBoundingClientRect().bottom : 0;
            window.scrollBy(0, el.getBoundingClientRect().top - offset - 8);
        }"""
    )


def _scroll_to_the_end(page: Page) -> None:
    """Défile à fond vers la droite, puis attend que le script du fragment l'ait
    vu — `has-more-left` sur le cadre est la condition, pas une durée."""
    page.evaluate(
        "s => { const el = document.querySelector(s); el.scrollLeft = el.scrollWidth; }",
        SCROLL,
    )
    expect(page.locator(FRAME)).to_have_class(re.compile(r"\bhas-more-left\b"))


def _x(locator) -> float:
    return locator.bounding_box()["x"]


def _is_on_top(page: Page, locator) -> bool:
    """Vrai si l'élément est bien celui qu'on touche en son centre : visible à
    l'écran, et recouvert par aucune des colonnes qui défilent dessous."""
    return locator.evaluate(
        """el => {
            const r = el.getBoundingClientRect();
            const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
            return hit !== null && (hit === el || el.contains(hit));
        }"""
    )


def _assert_table_scrolled(page: Page, name_cell, name_x_before: float) -> None:
    # Sans cette contre-épreuve, un tableau qui tiendrait en largeur ne
    # défilerait pas, et le numéro « resterait en place » sans rien prouver.
    assert page.evaluate("s => document.querySelector(s).scrollLeft", SCROLL) > 0
    assert _x(name_cell) < name_x_before - 50, "le reste de la ligne doit avoir défilé"


def test_jersey_column_stays_put_while_scrolling(page: Page, team_ctx):
    _open_on_mobile(page, team_ctx)
    row = page.locator(FIRST_ROW).first
    jersey, name = row.locator(".cell-jersey"), row.locator(".cell-name")
    header = page.locator(HEADER_JERSEY)
    jersey_x, header_x, name_x = _x(jersey), _x(header), _x(name)

    _scroll_to_the_end(page)
    _assert_table_scrolled(page, name, name_x)

    assert _x(jersey) == pytest.approx(jersey_x, abs=1), "la cellule « # » a bougé"
    assert _x(header) == pytest.approx(header_x, abs=1), "l'en-tête « # » a bougé"
    expect(jersey).to_be_in_viewport()
    expect(header).to_be_in_viewport()
    assert _is_on_top(page, jersey.locator(".display-value")), "le numéro est recouvert"
    assert _is_on_top(page, header), "l'en-tête « # » est recouvert"


def test_jersey_input_stays_editable_after_scrolling(page: Page, team_ctx):
    _open_on_mobile(page, team_ctx)
    page.locator(".roster-edit-trigger-btn").click()
    expect(page.locator(f"{WIDGET} .player-table")).to_have_class(re.compile(r"\bedit-mode\b"))

    rows = page.locator(FIRST_ROW)
    first_input = rows.nth(0).locator(".jersey-input")
    second_input = rows.nth(1).locator(".jersey-input")
    input_x, name_x = _x(first_input), _x(rows.nth(0).locator(".cell-name"))

    _scroll_to_the_end(page)
    _assert_table_scrolled(page, rows.nth(0).locator(".cell-name"), name_x)

    assert _x(first_input) == pytest.approx(input_x, abs=1), "le champ du numéro a bougé"
    assert _is_on_top(page, first_input), "le champ du numéro est recouvert"
    # `click` vérifie aussi que l'élément reçoit le clic à cet endroit.
    first_input.click()
    first_input.fill("98")
    expect(first_input).to_have_value("98")

    # Le doublon reste signalé sur la colonne figée.
    second_input.fill("98")
    second_input.dispatch_event("input")
    expect(page.locator(f"{WIDGET} .cell-jersey.has-duplicate")).to_have_count(2)
    expect(rows.nth(1).locator(".cell-jersey.has-duplicate .jersey-input")).to_be_in_viewport()
