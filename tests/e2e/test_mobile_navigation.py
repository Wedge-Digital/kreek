"""Tests E2E : la navigation mobile (carte 683, épic I6-E1-KR).

Les scénarios S1 à S7 de l'épic projet I6-E1, rejoués en navigateur contre le
serveur de la suite. Les cartes 680 à 682 éprouvent chacune leur règle par des
tests unitaires — le widget des espaces, la page « Moi », la correspondance
page → onglet ; aucune ne voit la barre, la page et le widget ensemble.

Scénarios, en fenêtre de téléphone sauf S7 :
- S1 — La barre montre Accueil · Équipes · Matchs · Ligue · Moi, dans cet
       ordre ; chaque onglet ouvre sa page et s'allume.
- S2 — L'onglet de la page courante est le seul allumé : l'accueil, « Mes
       équipes », la fiche d'une équipe (Équipes), la création d'une équipe
       (Moi), « Mes matchs », les compétitions et « Moi ».
- S3 — « Moi » montre le pseudonyme du coach ; « Créer une équipe » mène à la
       création.
- S4 — Un coach membre de deux espaces voit l'espace courant marqué ; toucher
       l'autre ouvre son accueil.
- S5 — « Se déconnecter » ramène à la connexion.
- S6 — L'en-tête n'a plus de 👤 ; le nom de l'espace ouvre le tiroir.
- S7 — Sur ordinateur, la barre latérale garde ses entrées, la fiche d'une
       équipe allume « Mes équipes », et `/me` s'ouvre en tapant l'adresse.

**Des coachs inscrits par le test, et pas DevCoach.** DevCoach, que
`bypass_auth` connecte d'office, est admin de l'espace : sa barre latérale
porte « Espace », et sa page « Mes matchs » est lente (plus d'une centaine
d'équipes, cf. `test_my_matches`). Surtout, S4 change d'espace et S5 ferme la
session : chacun a donc **son** coach, que nul autre test ne partage. Les
scénarios qui ne font que regarder (S1, S2, S3, S6, S7) partagent un coach du
module, propriétaire d'une équipe dans une compétition dédiée — la fiche
d'équipe de S2 et S7 est la sienne.

**Les pseudonymes commencent par `Zz`.** Les coachs inscrits restent membres
d'« Espace E2E » : `_space_coach_ids` (competition_lifecycle) range les membres
par pseudonyme, et `build_full_competition` distribue ses équipes aux premiers
de la liste. Rangés en dernier, ils ne décalent personne.

**Les clics** : les onglets de la barre sont injectés par htmx avec le menu,
le widget des espaces aussi ; on les clique par `cliquer_quand_cable_locator`.
Les onglets se désignent par leur libellé exact : « Matchs » n'est pas « Mes
matchs », ni « Équipes » « Mes équipes ».

Prérequis : `make e2e-server` (port 3211, base kreek_e2e), `make seed_e2e`.
"""

import re
import time

import pytest
import requests
from playwright.sync_api import Browser, Page, expect

from competition_lifecycle import (
    BASE_URL,
    _wait_teams_enrolled,
    build_and_submit_team_http,
    create_full_competition,
)
from db_helpers import query_db
from htmx_helpers import attendre_cablage_locator, cliquer_quand_cable_locator
from realtime_helpers import DESKTOP, SEED_PASSWORD, log_in

MOBILE = {"width": 390, "height": 844}
ACTIVE = re.compile(r"\bactive\b")
OPEN = re.compile(r"\bopen\b")
TABS = ["Accueil", "Équipes", "Matchs", "Ligue", "Moi"]
NAME_PREFIX = "ZzNavMobile"
LOGO = "https://res.cloudinary.com/demo/image/upload/sample.jpg"
HX_FORM = {"HX-Request": "true", "Content-Type": "application/x-www-form-urlencoded"}

# Ce que chaque page porte et que les autres n'ont pas : le témoin que le
# contenu attendu est arrivé, et pas seulement l'adresse.
HOME = ".home-main.app-news-feed"
MY_TEAMS = ".my-teams-container"
TEAM_DETAIL = ".team-header-name"
DRAFT_TEAM = "#draft-team-form"
MY_MATCHES = ".my-matches"
COMPETITIONS = ".competition-container"
ME = ".me-page"


# ── Les coachs ────────────────────────────────────────────────────────────────

def _register(kind: str) -> str:
    """Inscrit un coach neuf, au mot de passe des comptes semés : `log_in`
    le connecte ensuite comme eux. Rend son pseudonyme."""
    name = f"{NAME_PREFIX}{kind}{time.time_ns()}"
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


def _coach_id(name: str) -> str:
    rows = query_db(f"SELECT id FROM auth__users WHERE coach_name = '{name}'")
    assert rows, f"coach {name!r} absent de la base"
    return rows[0].strip()


def _join(page: Page, space_ids: list[str]) -> None:
    """Le coach connecté sur `page` rejoint ces espaces, par la route de
    l'adhésion — celle de « Rechercher une ligue »."""
    resp = page.request.post(
        f"{BASE_URL}/app/space/join",
        data={"space_ids": space_ids},
        headers={"HX-Request": "true"},
    )
    assert resp.ok, f"adhésion : {resp.status} {resp.text()[:300]}"


def _create_space() -> tuple[str, str]:
    """Un second espace, créé par DevCoach (`bypass_auth`). Rend son
    identifiant et son nom."""
    name = f"E2E Nav Autre {time.time_ns()}"
    resp = requests.post(
        f"{BASE_URL}/app/space/create",
        data={"space_name": name, "logo_url": LOGO},
        headers=HX_FORM,
        timeout=15,
    )
    assert resp.status_code < 400, f"création d'espace : {resp.status_code} {resp.text[:300]}"
    rows = query_db(f"SELECT id FROM spaces WHERE space_name = '{name}'")
    assert rows, f"l'espace « {name} » doit exister"
    return rows[0].strip(), name


@pytest.fixture(scope="module")
def navigator(browser: Browser, space_id) -> dict:
    """Le coach des scénarios qui regardent : membre d'« Espace E2E »,
    propriétaire d'une équipe inscrite dans une compétition dédiée.

    La compétition est montée par DevCoach, comme dans `test_my_matches` ;
    l'équipe est donnée au coach du module."""
    name = _register("Nav")
    page = browser.new_context().new_page()
    try:
        log_in(page, name)
        _join(page, [space_id])
    finally:
        page.context.close()

    builder = browser.new_page()
    try:
        ctx = create_full_competition(
            builder, f"{BASE_URL}/app/{space_id}/competitions/create", num_rounds=1
        )
        team_id = build_and_submit_team_http(
            builder, space_id, ctx["competition_id"], ctx["season_id"],
            _coach_id(name), roster_index=0,
        )
        _wait_teams_enrolled([team_id])
    finally:
        builder.close()
    return {"name": name, "team_id": team_id}


@pytest.fixture(scope="module")
def space_name(space_id) -> str:
    """Le nom de l'espace de la suite, lu en base : `E2E_SPACE_ID` peut en
    désigner un autre que « Espace E2E »."""
    rows = query_db(f"SELECT space_name FROM spaces WHERE id = '{space_id}'")
    assert rows, f"espace {space_id} absent de la base"
    return rows[0].strip()


@pytest.fixture
def mobile(page: Page, navigator) -> Page:
    """Le coach du module, connecté sur la page du test, en téléphone."""
    page.set_viewport_size(MOBILE)
    log_in(page, navigator["name"])
    return page


# ── La barre ──────────────────────────────────────────────────────────────────

def _tabs(page: Page):
    return page.locator(".mobile-tabbar .mobile-tab")


def _tab(page: Page, label: str):
    """Correspondance exacte du libellé : « Matchs » n'attrape pas « Mes
    matchs », ni « Équipes » « Mes équipes »."""
    return _tabs(page).filter(has=page.get_by_text(label, exact=True))


def _expect_only_active(page: Page, label: str) -> None:
    """Un onglet et un seul est allumé, et c'est celui-là. Le menu est chargé
    par htmx : les attentes portent sur son contenu, pas sur une durée."""
    expect(_tabs(page)).to_have_count(5, timeout=15000)
    expect(_tab(page, label)).to_have_class(ACTIVE, timeout=10000)
    expect(page.locator(".mobile-tabbar .mobile-tab.active")).to_have_count(1)


def _url(space_id: str, path: str) -> str:
    return f"{BASE_URL}/app/{space_id}/{path}"


# ── S1 — les cinq onglets, dans l'ordre, chacun vers sa page ──────────────────

def test_s1_les_cinq_onglets_dans_l_ordre(mobile: Page, space_id):
    mobile.goto(_url(space_id, "home"), wait_until="load")
    expect(mobile.locator(".mobile-tabbar .mobile-tab-label")).to_have_text(TABS, timeout=15000)
    _expect_only_active(mobile, "Accueil")


@pytest.mark.parametrize(
    "label, path, marker",
    [
        ("Équipes", "team/list", MY_TEAMS),
        ("Matchs", "my-matches", MY_MATCHES),
        ("Ligue", "competitions", COMPETITIONS),
        ("Moi", "me", ME),
        ("Accueil", "home", HOME),
    ],
    ids=["equipes", "matchs", "ligue", "moi", "accueil"],
)
def test_s1_chaque_onglet_ouvre_sa_page(mobile: Page, space_id, label, path, marker):
    """Chaque onglet touché depuis une autre page que la sienne : l'accueil,
    sauf pour l'onglet « Accueil », touché depuis « Moi »."""
    start = "me" if path == "home" else "home"
    mobile.goto(_url(space_id, start), wait_until="load")
    expect(_tabs(mobile)).to_have_count(5, timeout=15000)
    expect(_tab(mobile, label)).not_to_have_class(ACTIVE)

    cliquer_quand_cable_locator(mobile, _tab(mobile, label))
    mobile.wait_for_url(_url(space_id, path), timeout=10000)
    expect(mobile.locator(marker).first).to_be_visible(timeout=15000)
    _expect_only_active(mobile, label)


# ── S2 — l'onglet de la page courante ─────────────────────────────────────────

@pytest.mark.parametrize(
    "path, label, marker",
    [
        ("home", "Accueil", HOME),
        ("team/list", "Équipes", MY_TEAMS),
        ("teams/{team_id}", "Équipes", TEAM_DETAIL),
        ("team/create", "Moi", DRAFT_TEAM),
        ("my-matches", "Matchs", MY_MATCHES),
        ("competitions", "Ligue", COMPETITIONS),
        ("me", "Moi", ME),
    ],
    ids=["accueil", "mes-equipes", "fiche-equipe", "creation-equipe", "mes-matchs",
         "competitions", "moi"],
)
def test_s2_l_onglet_de_la_page_courante_est_allume(
    mobile: Page, space_id, navigator, path, label, marker
):
    mobile.goto(_url(space_id, path.format(team_id=navigator["team_id"])), wait_until="load")
    expect(mobile.locator(marker).first).to_be_visible(timeout=15000)
    _expect_only_active(mobile, label)


# ── S3 — « Moi » : le pseudonyme, et la création d'une équipe ─────────────────

def _open_me_by_tab(page: Page, space_id) -> None:
    page.goto(_url(space_id, "home"), wait_until="load")
    expect(_tabs(page)).to_have_count(5, timeout=15000)
    cliquer_quand_cable_locator(page, _tab(page, "Moi"))
    page.wait_for_url(_url(space_id, "me"), timeout=10000)
    expect(page.locator(ME)).to_be_visible(timeout=15000)


def test_s3_moi_montre_le_pseudonyme(mobile: Page, space_id, space_name, navigator):
    name = navigator["name"]
    _open_me_by_tab(mobile, space_id)

    identity = mobile.locator(".me-page .mb-me-identity")
    expect(identity.locator(".h3-gras")).to_have_text(name)
    expect(identity.locator(".mb-me-avatar")).to_have_text(name[0].upper())
    expect(identity.locator(".mb-row-sub")).to_have_text(f"Coach · {space_name}")
    expect(mobile.locator(".me-page .mb-me-logout")).to_have_text("Se déconnecter")
    # Le widget des espaces, chargé au `load` : l'espace courant y est marqué.
    current = mobile.locator(".me-page .spaces-list .mb-row--current")
    expect(current).to_have_count(1, timeout=15000)
    expect(current).to_contain_text(space_name)


def test_s3_creer_une_equipe_mene_a_la_creation(mobile: Page, space_id):
    _open_me_by_tab(mobile, space_id)

    create = mobile.locator(".me-page a.mb-row--link", has_text="Créer une équipe")
    expect(create).to_have_count(1)
    cliquer_quand_cable_locator(mobile, create)
    mobile.wait_for_url(_url(space_id, "team/create"), timeout=10000)
    expect(mobile.locator(DRAFT_TEAM)).to_be_visible(timeout=15000)
    _expect_only_active(mobile, "Moi")


# ── S4 — un coach de deux espaces ─────────────────────────────────────────────

@pytest.fixture
def two_spaces_coach(page: Page, space_id) -> dict:
    """Un coach à lui seul, membre d'« Espace E2E » et d'un second espace
    créé pour lui : le scénario change d'espace."""
    other_id, other_name = _create_space()
    name = _register("Deux")
    page.set_viewport_size(MOBILE)
    log_in(page, name)
    _join(page, [space_id, other_id])
    return {"name": name, "other_id": other_id, "other_name": other_name}


def _spaces_list(page: Page):
    return page.locator(".me-page .spaces-list")


def test_s4_l_espace_courant_est_marque_et_l_autre_ouvre_son_accueil(
    page: Page, space_id, space_name, two_spaces_coach
):
    other_id = two_spaces_coach["other_id"]
    other_name = two_spaces_coach["other_name"]
    page.goto(_url(space_id, "me"), wait_until="load")
    spaces = _spaces_list(page)

    current = spaces.locator(".mb-row--current")
    expect(current).to_have_count(1, timeout=15000)
    expect(current).to_contain_text(space_name)
    expect(current).to_contain_text("Espace courant")
    expect(current.locator(".mb-me-check")).to_have_text("✓")
    expect(spaces.locator("a.mb-row--link", has_text=space_name)).to_have_count(0)
    expect(spaces.locator("a.mb-row--link", has_text="Rechercher une ligue")).to_have_count(1)
    expect(spaces.locator("a.mb-row--link", has_text="Créer une ligue")).to_have_count(1)

    other = spaces.locator("a.mb-row--link", has_text=other_name)
    expect(other).to_have_count(1)
    expect(other).not_to_contain_text("Espace courant")
    cliquer_quand_cable_locator(page, other)

    page.wait_for_url(_url(other_id, "home"), timeout=10000)
    expect(page.locator(HOME)).to_be_visible(timeout=15000)
    expect(page.locator(".mobile-header-space-name")).to_have_text(other_name, timeout=10000)
    _expect_only_active(page, "Accueil")

    # Et depuis l'autre espace, c'est lui qui est marqué.
    page.goto(_url(other_id, "me"), wait_until="load")
    current = _spaces_list(page).locator(".mb-row--current")
    expect(current).to_have_count(1, timeout=15000)
    expect(current).to_contain_text(other_name)


# ── S5 — « Se déconnecter » ───────────────────────────────────────────────────

@pytest.fixture
def leaving_coach(page: Page, space_id) -> str:
    """Un coach à lui seul : le scénario ferme sa session."""
    name = _register("Sortie")
    page.set_viewport_size(MOBILE)
    log_in(page, name)
    _join(page, [space_id])
    return name


def test_s5_se_deconnecter_ramene_a_la_connexion(page: Page, space_id, leaving_coach):
    page.goto(_url(space_id, "me"), wait_until="load")
    logout = page.locator(".me-page .mb-me-logout")
    expect(logout).to_be_visible(timeout=15000)

    # Un lien ordinaire : `/auth/logout` renvoie vers `/auth`, qui renvoie
    # vers la connexion.
    logout.click()
    page.wait_for_url(f"{BASE_URL}/auth/login", timeout=10000)
    expect(page.locator("input[name='coach_name']")).to_be_visible()
    expect(page.locator("input[name='password']")).to_be_visible()

    # La session du coach est bien close. Sur le serveur de la suite, une
    # session vide est reprise par `bypass_auth` (DevCoach) ; ailleurs, elle
    # renvoie à la connexion. Dans les deux cas, ce n'est plus lui.
    page.goto(_url(space_id, "me"), wait_until="load")
    expect(page.locator(f"{ME}, input[name='coach_name']").first).to_be_visible(timeout=15000)
    expect(page.get_by_text(leaving_coach, exact=True)).to_have_count(0)


# ── S6 — l'en-tête mobile ─────────────────────────────────────────────────────

def test_s6_pas_de_compte_dans_l_en_tete_et_le_nom_ouvre_le_tiroir(
    mobile: Page, space_id, space_name
):
    mobile.goto(_url(space_id, "home"), wait_until="load")
    header = mobile.locator(".mobile-header")
    expect(header.locator(".mobile-header-space-name")).to_have_text(
        space_name, timeout=15000
    )
    expect(header.locator(".mobile-header-btn")).to_have_count(0)
    expect(header).not_to_contain_text("👤")

    drawer = mobile.locator(".space-drawer")
    expect(drawer).not_to_have_class(OPEN)
    # L'en-tête arrive avec le menu, injecté par htmx ; Alpine lie son
    # `@click` dès l'insertion, avant qu'htmx ait fini de câbler les onglets.
    # Attendre le câblage d'un onglet garantit donc que le clic ne se perd pas.
    attendre_cablage_locator(mobile, _tab(mobile, "Accueil"))
    header.locator(".mobile-header-space").click()
    expect(drawer).to_have_class(OPEN)
    expect(drawer.locator(".space-drawer-list [title]").first).to_be_attached(timeout=10000)


# ── S7 — sur ordinateur, rien ne change ───────────────────────────────────────

def _sub_menu(page: Page, label: str):
    exact = re.compile(rf"^\s*{re.escape(label)}\s*$")
    return page.locator(".sub-menu-btn").filter(has_text=exact)


def _expect_sub_menu_active(page: Page, label: str) -> None:
    expect(_sub_menu(page, label)).to_have_class(ACTIVE, timeout=15000)
    expect(page.locator(".sub-menu-btn.active")).to_have_count(1)


def test_s7_sur_ordinateur_la_barre_laterale_est_inchangee(page: Page, space_id, navigator):
    page.set_viewport_size(DESKTOP)
    log_in(page, navigator["name"])

    page.goto(_url(space_id, "team/list"), wait_until="load")
    expect(page.locator(MY_TEAMS)).to_be_visible(timeout=15000)
    for label in ("Les Compétitions", "Créer une équipe", "Mes équipes"):
        expect(_sub_menu(page, label)).to_have_count(1, timeout=15000)
        expect(_sub_menu(page, label)).to_be_visible()
    expect(page.locator(".mobile-tabbar")).to_be_hidden()
    _expect_sub_menu_active(page, "Mes équipes")

    # La fiche d'une équipe allume « Mes équipes » (carte 682), plus « Créer
    # une équipe ».
    page.goto(_url(space_id, f"teams/{navigator['team_id']}"), wait_until="load")
    expect(page.locator(TEAM_DETAIL)).to_be_visible(timeout=15000)
    _expect_sub_menu_active(page, "Mes équipes")

    page.goto(_url(space_id, "team/create"), wait_until="load")
    expect(page.locator(DRAFT_TEAM)).to_be_visible(timeout=15000)
    _expect_sub_menu_active(page, "Créer une équipe")


def test_s7_moi_s_ouvre_en_tapant_l_adresse(page: Page, space_id, space_name, navigator):
    page.set_viewport_size(DESKTOP)
    log_in(page, navigator["name"])

    page.goto(_url(space_id, "me"), wait_until="load")
    expect(page.locator(ME)).to_be_visible(timeout=15000)
    expect(page.locator(".me-page .mb-me-identity .h3-gras")).to_have_text(navigator["name"])
    expect(page.locator(".me-page .spaces-list .mb-row--current")).to_contain_text(
        space_name, timeout=15000
    )
    # Aucune entrée de la barre latérale ne correspond à « Moi ».
    expect(_sub_menu(page, "Mes équipes")).to_be_visible(timeout=15000)
    expect(page.locator(".sub-menu-btn.active")).to_have_count(0)
