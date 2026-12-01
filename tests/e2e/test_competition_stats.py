"""Tests E2E — l'onglet Statistiques d'une compétition (carte 475).

Les six tableaux sont calculés par `match_report` sur ses comptes rendus
publiés (carte 474) et servis par son widget, que l'onglet de `competitions`
accueille. Ce que seul un navigateur voit : le widget réellement chargé par
l'onglet, la requête sur les vraies tables de `match_report`, les noms résolus
par le port d'équipe.

Les valeurs attendues sont **écrites en dur** ci-dessous, déduites du montage à
la main — jamais relues en base : relire ce que le serveur calcule ne
prouverait que sa cohérence avec lui-même.

Prérequis : serveur kreek de la suite (`make e2e-server`, BYPASS_AUTH),
`make seed_e2e`.
"""

import re
import time

import pytest
import requests
from playwright.sync_api import Page, expect

from competition_lifecycle import BASE_URL, build_full_competition
from db_helpers import query_db
from htmx_helpers import attendre_cablage, cliquer_quand_cable
from match_report_helpers import play_match, record_side_actions, start_match

MOBILE = {"width": 390, "height": 844}

WIDGET = ".season-stats"
TABLE = f"{WIDGET} .stats-table"
STATS_TAB = ".tabs .tab[data-tab='stats']"

# ── Le montage ───────────────────────────────────────────────────────────────
#
# Quatre équipes, A à D, trois comptes rendus publiés :
#
#   M1, journée 1 : A (dom.) – B (ext.)
#   M2, journée 1 : C (dom.) – D (ext.)
#   M3, journée 2 : C (dom.) – A (ext.)
#
# - A joue **une fois à domicile et une fois à l'extérieur** : une moitié
#   d'`UNION ALL` oubliée diviserait ses totaux, sans les rendre absurdes ;
# - A **inflige beaucoup** de sorties (5) **en encaissant peu** (1) : première
#   du Top Blessures, dernière du Flop — une inversion pour / contre l'y
#   ferait changer de tableau ;
# - des sorties, agressions et passes **des deux camps** ;
# - D **n'agresse jamais** : absente du Top Agressions ; C ne passe jamais :
#   absente du Top Passes.
#
# Plus un compte rendu **non publié**, B – D en journée 3, qui porte des
# touchdowns : ils ne doivent compter nulle part.
#
# Aucune égalité dans un même tableau : l'ordre des ex æquo est arbitraire
# (par `team_id`), le test n'aurait rien d'écrit en dur à y comparer.
MATCHES = [
    (0, "A", "B", dict(home_td=1, away_td=0, home_sorties=2, away_sorties=1,
                       home_fouls=1, away_fouls=1, home_passes=1, away_passes=3)),
    (0, "C", "D", dict(home_td=0, away_td=1, home_sorties=3, away_sorties=2,
                       home_fouls=2, away_fouls=0, home_passes=0, away_passes=2)),
    (1, "C", "A", dict(home_td=2, away_td=3, home_sorties=0, away_sorties=3,
                       home_fouls=1, away_fouls=1, home_passes=0, away_passes=0)),
]

# Ce que chaque tableau doit montrer, dans l'ordre : (équipe, valeur).
#
#          TD pour  TD contre  Sorties pour  Sorties contre  Agr.  Passes
#   A      1+3=4    0+2=2      2+3=5         1+0=1           1+1=2  1+0=1
#   B      0        1          1             2               1      3
#   C      0+2=2    1+3=4      3+0=3         2+3=5           2+1=3  0+0=0
#   D      1        0          2             3               0      2
EXPECTED = {
    "Top Touchdowns": [("A", 4), ("C", 2), ("D", 1), ("B", 0)],
    "Top Blessures": [("A", 5), ("C", 3), ("D", 2), ("B", 1)],
    "Flop Touchdowns": [("C", 4), ("A", 2), ("B", 1), ("D", 0)],
    "Flop Blessures": [("C", 5), ("D", 3), ("B", 2), ("A", 1)],
    "Top Agressions": [("C", 3), ("A", 2), ("B", 1)],
    "Top Passes": [("B", 3), ("D", 2), ("A", 1)],
}

# Le brouillon : assez de touchdowns pour bouleverser les deux tableaux de
# touchdowns s'il était compté.
DRAFT = (2, "B", "D", [("TOUCHDOWN", 5)], [("TOUCHDOWN", 4)])


def _team_names(suffix: str) -> dict[str, str]:
    """A porte un nom long : c'est lui que le scénario mobile voit tronqué, en
    tête du Top Touchdowns."""
    return {
        "A": f"Les Invincibles Granitiers du Grand Nord {suffix}",
        "B": f"Stats Bravo {suffix}",
        "C": f"Stats Charlie {suffix}",
        "D": f"Stats Delta {suffix}",
    }


@pytest.fixture(scope="module")
def stats_ctx(browser, space_id):
    """Une compétition dédiée : aucune donnée partagée, sans quoi les totaux
    dépendraient de l'ordre d'exécution."""
    letters = ["A", "B", "C", "D"]
    names = _team_names(str(time.time_ns())[-6:])
    full = build_full_competition(
        browser, space_id, num_teams=4, num_rounds=3,
        team_names=[names[letter] for letter in letters],
    )
    teams = dict(zip(letters, full["team_ids"]))
    for round_index, home, away, actions in MATCHES:
        round_id = full["round_ids"][round_index]
        _drop_reversed_pairing(space_id, full, round_id, teams[home], teams[away])
        play_match(space_id, full, round_id, teams[home], teams[away], **actions)
    _leave_a_draft(space_id, full, teams)
    return {**full, "space_id": space_id, "names": names}


def _drop_reversed_pairing(space_id, full, round_id, home_id, away_id):
    """Retire l'appariement du tirage s'il oppose ces deux équipes **à
    l'envers**. Le compte rendu prend l'orientation de l'appariement existant,
    pas celle demandée : tiré C (ext.) – A (dom.), M3 inversait les actions des
    deux camps, et le Top Touchdowns d'A tombait à 3 — selon le tirage, donc
    une fois sur deux. Retiré, `liberer_les_equipes` laisse le couple libre et
    le compte rendu naît dans le sens voulu."""
    reversed_ids = query_db(
        "SELECT id FROM competition_match_day_pairings "
        f"WHERE match_day_id = '{round_id}' "
        f"  AND home_team_id = '{away_id}' AND away_team_id = '{home_id}'"
    )
    for pairing_id in reversed_ids:
        resp = requests.delete(
            f"{BASE_URL}/app/{space_id}/competitions/{full['competition_id']}/{full['season_id']}"
            f"/admin/schedule/delete-match",
            json={"pairing_id": pairing_id.strip()},
            headers={"Content-Type": "application/json", "HX-Request": "true"},
            timeout=30,
        )
        assert resp.ok, f"delete-match : {resp.status_code}"


def _leave_a_draft(space_id, full, teams):
    """Un compte rendu démarré et saisi, jamais publié."""
    round_index, home, away, home_actions, away_actions = DRAFT
    mr_id = start_match(space_id, full, full["round_ids"][round_index], teams[home], teams[away])
    record_side_actions(space_id, mr_id, "home", home_actions)
    record_side_actions(space_id, mr_id, "away", away_actions)


@pytest.fixture(scope="module")
def empty_ctx(browser, space_id):
    """Une saison appariée où aucun match n'a été publié."""
    full = build_full_competition(browser, space_id, num_teams=2, num_rounds=1)
    return {**full, "space_id": space_id}


def _detail_url(ctx: dict) -> str:
    return (
        f"{BASE_URL}/app/{ctx['space_id']}/competitions/"
        f"{ctx['competition_id']}/{ctx['season_id']}"
    )


def _open_stats_tab(page: Page, ctx: dict) -> None:
    """Ouvre la fiche, puis l'onglet Statistiques par sa barre d'onglets."""
    page.goto(_detail_url(ctx), wait_until="load")
    cliquer_quand_cable(page, STATS_TAB)


def _table(page: Page, title: str):
    header = page.locator(".stats-table-header .h6-gras", has_text=re.compile(f"^{title}$"))
    return page.locator(TABLE).filter(has=header)


def _rows(page: Page, title: str) -> list[list[str]]:
    """Les lignes d'un tableau, telles qu'affichées : rang, équipe, valeur. Lu
    d'un bloc : le widget arrive entier, en un seul échange.

    Le coach n'est pas comparé : `build_and_submit_team_http` crée les équipes
    sans nom de coach (`"coach_name": ""`), là où le formulaire réel le
    renseigne. La colonne est vide en e2e, quoi que fasse le widget."""
    return _table(page, title).locator(".stats-row:not(.stats-row--head)").evaluate_all(
        """rows => rows.map(r => [
            r.querySelector('.stats-rank').textContent.trim(),
            r.querySelector('.stats-team').textContent.trim(),
            r.querySelector('.stats-val').textContent.trim(),
        ])"""
    )


def _expected_rows(ctx: dict, title: str) -> list[list[str]]:
    return [
        [str(rank), ctx["names"][letter], str(value)]
        for rank, (letter, value) in enumerate(EXPECTED[title], start=1)
    ]


def test_stats_tab_shows_six_tables(page: Page, stats_ctx):
    _open_stats_tab(page, stats_ctx)

    expect(page.locator(TABLE)).to_have_count(6)
    for title in EXPECTED:
        expect(_table(page, title)).to_be_visible()
    expect(page.locator(f"{WIDGET} .season-stats-empty")).to_have_count(0)


def test_values_match_published_reports(page: Page, stats_ctx):
    _open_stats_tab(page, stats_ctx)
    expect(page.locator(TABLE)).to_have_count(6)

    for title in EXPECTED:
        assert _rows(page, title) == _expected_rows(stats_ctx, title), title
    # Le seuil à 1 : ni D au Top Agressions, ni C au Top Passes, et aucun
    # message de tableau vide puisque chacun a des lignes.
    expect(page.locator(f"{WIDGET} .stats-empty-row")).to_have_count(0)


def test_season_without_match_shows_single_empty_state(page: Page, empty_ctx):
    _open_stats_tab(page, empty_ctx)

    empty = page.locator(f"{WIDGET} .season-stats-empty")
    expect(empty).to_have_count(1)
    expect(empty).to_have_text("Aucun match n'a encore été publié dans cette saison.")
    expect(page.locator(TABLE)).to_have_count(0)


def _open_stats_tab_on_mobile(page: Page, ctx: dict) -> None:
    """Sous 768 px, la barre d'onglets est masquée : l'onglet se choisit dans
    le `kreek-select` `.tab-select`, qui clique l'onglet masqué à sa place —
    d'où l'attente de son câblage avant de choisir."""
    # Le viewport est posé **avant** la navigation : la page doit naître
    # étroite, comme sur un téléphone.
    page.set_viewport_size(MOBILE)
    page.goto(_detail_url(ctx), wait_until="load")
    attendre_cablage(page, STATS_TAB)
    page.locator(".tab-select .ks-control").click()
    page.locator(".tab-select .ks-option", has_text=re.compile("^Statistiques$")).click()
    expect(page.locator(TABLE)).to_have_count(6)


def _overflowing(locator) -> list[int]:
    """Les rangs des éléments dont le contenu déborde de leur boîte."""
    return locator.evaluate_all(
        "els => els.flatMap((e, i) => e.scrollWidth > e.clientWidth ? [i] : [])"
    )


def test_mobile_stats_tables_stack_without_overflow(page: Page, stats_ctx):
    _open_stats_tab_on_mobile(page, stats_ctx)

    columns = page.locator(f"{WIDGET} .stats-grid").evaluate(
        "g => getComputedStyle(g).gridTemplateColumns.split(' ').length"
    )
    assert columns == 1, "les tableaux doivent s'empiler sur une colonne"
    assert _overflowing(page.locator(TABLE)) == [], "un tableau déborde"
    assert _overflowing(page.locator(f"{TABLE} .stats-row")) == [], "une ligne déborde"
    assert page.evaluate(
        "() => document.documentElement.scrollWidth <= document.documentElement.clientWidth"
    ), "la page défile à l'horizontale"

    _assert_long_name_truncated(page, stats_ctx["names"]["A"])


def _assert_long_name_truncated(page: Page, long_name: str) -> None:
    """Le nom long de A, en tête du Top Touchdowns : tronqué, son nom complet
    en `title`, et sa valeur entière à l'écran."""
    row = _table(page, "Top Touchdowns").locator(".stats-row").filter(
        has=page.locator(f".stats-team[title='{long_name}']")
    )
    team = row.locator(".stats-team")
    assert team.evaluate("e => e.scrollWidth > e.clientWidth"), "le nom long n'est pas tronqué"
    value = row.locator(".stats-val")
    expect(value).to_have_text("4")
    value_box, row_box = value.bounding_box(), row.bounding_box()
    assert value_box["x"] + value_box["width"] <= row_box["x"] + row_box["width"]
    assert row_box["x"] + row_box["width"] <= MOBILE["width"]
    assert value.evaluate("e => e.scrollWidth <= e.clientWidth"), "la valeur est rognée"
