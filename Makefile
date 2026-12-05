EXEC_PROFILE ?= dev
SOURCE_PROFILE ?= remote.prod
TARGET_PROFILE ?= dev
YES ?= 0

# Retire les guillemets encadrants d'une valeur lue dans un .env. Ils y sont
# nécessaires dès que le mot de passe contient &, ! ou ^ — sans eux, le
# `set -a; source` des scripts d'import casse la ligne et laisse la variable
# vide — mais ils n'ont rien à faire dans l'URL passée à sqlx.
unquote = sed -e "s/^['\"]//" -e "s/['\"]$$//"

# URL de la base par défaut (profil dev/legacy) : variable d'environnement
# DATABASE_URL si elle est fournie (CI, convention sqlx), sinon .env.<profile>.
# Le fallback fichier est silencieux si le .env est absent (2>/dev/null).
DATABASE_URL := $(if $(DATABASE_URL),$(DATABASE_URL),$(shell grep -E '^DATABASE__URL=' .env.$(EXEC_PROFILE) 2>/dev/null | cut -d= -f2- | $(unquote)))

# URL de la base de test : variable d'environnement DATABASE_URL_TEST si fournie
# (CI), sinon .env.test. Variable dédiée (pas DATABASE_URL) pour éviter qu'un
# `export DATABASE_URL=…dev…` local ne fasse cibler la base dev par `make test`.
TEST_DB_URL := $(if $(DATABASE_URL_TEST),$(DATABASE_URL_TEST),$(shell grep -E '^DATABASE__URL=' .env.test 2>/dev/null | cut -d= -f2- | $(unquote)))

# URL de la base de la suite e2e : `.env.e2e`, base `kreek_e2e`. Séparée de la
# base de travail : les tests y créent compétitions et équipes sans toucher à ce
# qu'on consulte à la main.
E2E_DB_URL := $(shell grep -E '^DATABASE__URL=' .env.e2e 2>/dev/null | cut -d= -f2- | $(unquote))

# Profil de la base de démo, cible de `init_remote_demo_db`.
#
# Nommé `remote.demo` et non `demo` : c'est le seul profil dont la base vit
# ailleurs que sur la machine, et rien dans « demo » ne le disait. La confusion
# a coûté plusieurs allers-retours pendant la carte 307, où `make dev-demo` —
# qui ne choisit que le référentiel — a été pris pour ce profil-ci.
DEMO_PROFILE  := remote.demo
DEMO_ENV_FILE := .env.$(DEMO_PROFILE)

# Profil de la base de production, cible de `init_remote_prod_db`. Même
# convention de nommage que la démo — le préfixe `remote.` dit que la base vit
# ailleurs que sur la machine.
PROD_PROFILE  := remote.prod
PROD_ENV_FILE := .env.$(PROD_PROFILE)

.PHONY: install dev dev-demo e2e-server test test-files test-quality e2e test-impacted all_tests audit migrate migration prepare_db reset_db reset_test_db init_db \
        load_data create_remote_db init_remote_data init_remote_db init_remote_demo_db init_remote_prod_db import_prod_db import_prod_to_demo backup_prod_db load_dump seed_accounts seed_e2e init_e2e_db reset_e2e_db lint fix_lint typecheck check-arch arch dup coverage analyze help

# ── Aide ──────────────────────────────────────────────────────────────────────
#
# L'aide est lue dans ce fichier : une cible y figure dès que sa ligne porte
# `## <description>`, et une ligne `##@ <titre>` ouvre une section. Une cible
# sans `##` reste cachée — c'est le cas des étapes internes (`load_data`,
# `create_remote_db`, `init_remote_data`, `init_remote_db`), qui ne
# s'appellent pas directement.
#
# Elle était écrite à la main, en `echo`. Cinq cibles en manquaient, et
# `check-arch` y annonçait les axes 2 à 6 quand il en vérifiait dix-sept : une
# liste recopiée dérive sans que rien ne le signale.
#
# Le motif admet les chiffres, pour `e2e`, `e2e-server` et `seed_e2e`.
help: ## Affiche cette aide
	@awk 'BEGIN { FS = ":.*## " } \
	     /^##@ / { printf "\n  %s\n  ─────────────────────────────────────────────────────\n", substr($$0, 5); next } \
	     /^[a-zA-Z0-9_-]+:.*## / { printf "  %-20s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)
	@echo ""
	@echo "  Variable : EXEC_PROFILE (défaut : dev)"
	@echo ""

# Le serveur de travail — **le vrai catalogue**, 31 rosters.
#
# `REFERENCES__DIR` est posé en clair bien que ce soit une variable : le défaut
# de `config/default.toml` est la *démonstration*, et le lire dans un fichier à
# deux dossiers de là est ce qui a fait chercher une heure pourquoi une équipe
# Nain rendait 500 sur ses widgets de recrutement (carte 550). Une cible dit ce
# qu'elle sert.
#
# Le dossier n'est pas versionné (cf. `.gitignore`). La cible refuse donc plutôt
# que de retomber en silence sur la démonstration : ce silence **est** le défaut
# qu'elle corrige, et un 500 sur un widget en est un bien mauvais messager.
##@ Développement
# Prépare une copie neuve : dépendances Rust depuis `Cargo.lock` (`--locked`
# refuse tout verrou à réécrire), `sqlx-cli` (exigé par `reset_test_db`, donc
# par `make test`) s'il manque, et dépendances Python de la suite e2e depuis
# `tests/e2e/uv.lock`. Idempotente, sans question.
#
# Hors de son ressort : PostgreSQL et le fichier `.env.test` (ou
# `DATABASE_URL_TEST`), que `make test` attend — cf. CONTRIBUTING.md.
install: ## Installe les dépendances depuis les fichiers de verrouillage (cargo, sqlx-cli, uv)
	cargo fetch --locked
	@command -v sqlx >/dev/null 2>&1 || \
	  cargo install sqlx-cli --locked --no-default-features --features rustls,postgres
	cd tests/e2e && uv sync --locked

dev: ## Serveur en watch, vrai catalogue (31 rosters, non versionné)
	@[ -d assets/references ] || { \
	    echo ""; \
	    echo "  assets/references est absent — ce catalogue n'est pas versionné."; \
	    echo "  Installez-le, ou lancez 'make dev-demo' (jeu de demonstration)."; \
	    echo ""; \
	    exit 1; \
	}
	REFERENCES__DIR=assets/references \
	  cargo watch -x run -w src -w Cargo.toml -w assets/templates -w assets/static/css


# Le serveur de travail sur le jeu de démonstration versionné, avec les e-mails
# au terminal — pour essayer à la main ce que voit la suite e2e, sur la base de
# travail. Ce n'est **plus** le serveur des tests : c'est `make e2e-server`, sur
# sa propre base et son propre port.
dev-demo: ## Serveur de travail sur le jeu de démonstration (4 rosters), e-mails au terminal
	REFERENCES__DIR=assets/references.example EMAIL__PROVIDER=console cargo watch -x run -w src -w Cargo.toml -w assets/templates -w assets/static/css

# Le serveur que la suite e2e attend — **à côté** du serveur de travail.
#
# Profil `e2e` : `.env.e2e`, base `kreek_e2e`, port **3211**, `BYPASS_AUTH`. Le
# serveur de travail reste sur `.env.dev` et le port 3210 : les deux tournent
# en même temps, et la suite n'écrit plus dans la base qu'on consulte à la main.
#
# Le catalogue est la démonstration (`assets/references.example`) : la suite
# attend ses rosters (Granitiers, Zéphyriens, Lanterniers). Les e-mails partent
# au terminal — le parcours « mot de passe oublié » est couvert.
#
# Les deux observateurs partagent `target/` : à chaque modification, l'un
# compile pendant que l'autre attend le verrou, puis trouve le binaire à jour.
# Les deux serveurs redémarrent ensemble.
#
# Première fois, ou base e2e à refaire : `make init_e2e_db`.
e2e-server: ## Serveur de la suite e2e — port 3211, base kreek_e2e, à côté de make dev
	EXEC_PROFILE=e2e REFERENCES__DIR=assets/references.example EMAIL__PROVIDER=console \
	  cargo watch -x run -w src -w Cargo.toml -w assets/templates -w assets/static/css

##@ Tests
test: reset_test_db ## Lance les tests (utilise .env.test)
	DATABASE_URL="$(TEST_DB_URL)" cargo test

# Les seuls tests Rust des fichiers donnés (src/…/*.rs), via cargo-nextest, avec
# un rapport JUnit écrit même en cas d'échec — y compris de compilation
# (cf. scripts/test_files.sh). Sans `reset_test_db` : `#[sqlx::test]` crée ses
# propres bases à partir de DATABASE_URL. Sans base de test configurée, les
# macros `query!` compilent depuis le cache `.sqlx/` (SQLX_OFFLINE, comme la CI)
# et seuls les tests sans base peuvent passer.
#   make test-files FILES="src/app/x/tests/test_y.rs" REPORT=target/junit.xml
test-files: ## Lance les tests des fichiers FILES=… et écrit un rapport JUnit dans REPORT=…
	$(if $(FILES),,$(error FILES requis))
	$(if $(REPORT),,$(error REPORT requis))
	@command -v cargo-nextest >/dev/null 2>&1 || cargo install cargo-nextest --locked
	$(if $(TEST_DB_URL),DATABASE_URL="$(TEST_DB_URL)",SQLX_OFFLINE=true) bash scripts/test_files.sh "$(REPORT)" $(FILES)

# Porte qualité des tests de l'usine : scénarios de 3 à 6 appels given_/when_/then_,
# aucun mock (mockall, mockito), ni `super::` ni chemin `crate::` vers un élément sans `pub`.
# Les `tests/` des modules (doublures `fake_*`, fixtures) sont du code de test : libres.
# `factory` est dans le PATH quand c'est l'usine qui lance la cible ; à la main :
#   make test-quality FILES="src/app/x/tests/test_y.rs" FACTORY="uv run --project <usine> factory"
FACTORY ?= factory
test-quality: ## Vérifie la forme des tests FILES=… (gherkin, aucun mock, aucun élément privé)
	$(if $(FILES),,$(error FILES requis))
	$(FACTORY) test-quality --helpers 'src/*/tests/*' $(FILES)

# Chaque suite complète part d'une base vidée et reseedée (carte 641) : sur une
# base qui accumulait les passages, la suite était passée de 8 à 22 minutes.
# Sous le serveur vivant, sans le redémarrer — cf. `scripts/reset_e2e_db.sh`.
# Tourne aussi en CI, sur une base déjà neuve : c'est ce qui éprouve ce chemin
# à chaque push. `uv run pytest fichier.py` seul ne vide rien.
e2e: reset_e2e_db ## Lance les tests E2E Playwright sur une base remise à zéro (nécessite `make e2e-server`, port 3211)
	cd tests/e2e && uv run pytest -v

# Filtre LOCAL de productivité : n'exécute que les tests e2e susceptibles
# d'être cassés par le diff courant (cf. .claude/skills/test-impact/SKILL.md).
# La CI exécute toujours la suite complète — ne jamais la restreindre à ça.
# Code 10 = une règle « run all » s'est déclenchée, on bascule sur make e2e.
# Code 11 = des BCs touchés n'ont aucune couverture e2e : on le dit, on ne
#           fait pas passer une sélection vide pour un succès.
# Tout autre code non nul = le sélecteur n'a pas tourné. Il tombait auparavant
# dans le `elif` final, où une sélection vide ne déclenchait rien et la cible
# rendait zéro : `select_tests.py` a planté des jours sur un `import tomllib`
# sans qu'aucun test ne s'exécute, et sans que rien ne rougisse (carte 480).
test-impacted: ## Idem, mais uniquement les e2e impactés par le diff courant
	@tests=$$(./scripts/impact/changed_bcs.sh $(REF) | ./scripts/impact/select_tests.py); \
	rc=$$?; \
	if [ $$rc -eq 10 ]; then \
	    echo ""; echo "  → suite complète"; echo ""; \
	    $(MAKE) --no-print-directory e2e; \
	elif [ $$rc -eq 11 ]; then \
	    exit 1; \
	elif [ $$rc -ne 0 ]; then \
	    echo ""; \
	    echo "  ✗ le sélecteur de tests n'a pas tourné (code $$rc) — voir ci-dessus"; \
	    echo ""; \
	    exit $$rc; \
	elif [ -n "$$tests" ]; then \
	    echo ""; \
	    cd tests/e2e && uv run pytest -v $$tests; \
	fi

# Garde-fou avant commit (cf. CLAUDE.md, règle de collaboration obligatoire) :
# make ne continue à e2e que si test a réussi (prérequis Make standard).
all_tests: test e2e ## test + e2e — garde-fou obligatoire avant tout commit (cf. CLAUDE.md)
	@echo ""
	@echo "  ✓ test + e2e : tout est vert"
	@echo ""

# Échappatoire manuelle : le binaire embarque les migrations et les applique
# automatiquement au démarrage (cf. run_migrations() dans main.rs). Cette
# target reste utile pour du troubleshooting ponctuel (appliquer une
# migration sans redémarrer le service).

# ── Garde-fou : une cible destructrice ne vise pas une base distante ──────────
#
# `reset_db` fait `sqlx database reset -y -f` : DROP + CREATE + migrate, sans
# la moindre confirmation. Il travaille sur `DATABASE_URL`, résolu depuis
# `.env.$(EXEC_PROFILE)` — donc `make reset_db EXEC_PROFILE=remote.demo`
# détruisait la base distante en silence, et un `export DATABASE_URL=…distant…`
# oublié dans le shell suffisait aussi.
#
# La garde refuse tout hôte qui n'est pas local. Elle se contourne
# explicitement, ce que fait `init_remote_demo_db` — lui vise une base distante
# par construction, et porte déjà ses propres vérifications et sa double
# confirmation.
#
# Elle protège quel que soit le nom du profil : c'est ce qui la rend plus utile
# que le renommage de `.env.remote.demo`, lequel n'informe qu'au moment où on
# écrit la commande, pas quand on la relance depuis l'historique.
define refuser_si_distant
	@url="$(1)"; \
	if [ "$$I_KNOW_THIS_IS_REMOTE" != "1" ]; then \
	    hote=$$(printf '%s' "$$url" | sed -E 's#^[^:]+://([^/]*@)?([^:/?]+).*#\2#'); \
	    case "$$hote" in \
	        localhost|127.0.0.1|::1|"") ;; \
	        *) echo ""; \
	           echo "  \033[1m\033[31m/!\\  Refus : cible destructrice sur un hôte distant\033[0m"; \
	           echo ""; \
	           echo "     Hôte   : $$hote"; \
	           echo "     Profil : $(EXEC_PROFILE)"; \
	           echo ""; \
	           echo "  Cette cible détruit la base sans confirmation. Si c'est"; \
	           echo "  délibéré : I_KNOW_THIS_IS_REMOTE=1 make <cible>"; \
	           echo ""; \
	           exit 1 ;; \
	    esac; \
	fi
endef

##@ Base de données
migrate: ## Échappatoire manuelle (le binaire applique déjà les migrations au boot)
	DATABASE_URL="$(DATABASE_URL)" sqlx migrate run

migration: ## Crée une migration (ex: make migration desc=create_teams)
	@test -n "$(desc)" || (echo "Usage : make migration desc=<description>"; exit 1)
	DATABASE_URL="$(DATABASE_URL)" sqlx migrate add $(desc)

# `--all-targets` : `make lint` lance `cargo clippy --tests`, donc les requêtes
# écrites dans un module de test doivent être au cache elles aussi. Sans lui, la
# cible ne peut pas satisfaire le lint qu'elle sert — constaté carte 427.
prepare_db: ## Régénère le cache sqlx (cargo sqlx prepare)
	DATABASE_URL="$(DATABASE_URL)" cargo sqlx prepare -- --all-targets

reset_db: ## Remet la base à zéro (sqlx database reset)
	$(call refuser_si_distant,$(DATABASE_URL))
	DATABASE_URL="$(DATABASE_URL)" sqlx database reset -y -f

# Recopie la production dans une base locale. Le script porte ses trois gardes
# et la question ; voir son en-tête pour ce qu'il détruit et ce qu'il ne touche
# jamais.
#
#   make import_prod_db                       # prod → dev
#   make import_prod_db TARGET_PROFILE=test   # prod → test
#   YES=1 make import_prod_db                 # sans la question
import_prod_db: ## Recopie la production dans une base locale — détruit la cible, refuse toute cible distante (TARGET_PROFILE=test, YES=1)
	@SOURCE_PROFILE="$(SOURCE_PROFILE)" TARGET_PROFILE="$(TARGET_PROFILE)" YES="$(YES)" \
	 bash scripts/import_prod_db.sh

# Sauvegarde la démo dans dumps/, puis la remplace par la production, adresses anonymisées
# sauf celles de GARDER_EMAILS. Seule cible qui écrive la production ailleurs
# qu'en local : voir l'en-tête du script pour ses gardes. Redémarrer la démo
# ensuite — son binaire applique ses migrations au démarrage.
#
#   make import_prod_to_demo GARDER_EMAILS=moi@exemple.fr
#   make import_prod_to_demo GARDER_EMAILS=a@x.fr,b@y.fr GARDER_DUMP=1
import_prod_to_demo: ## Sauvegarde puis remplace la démo distante par la production, e-mails anonymisés (GARDER_EMAILS=…, GARDER_DUMP=1)
	@GARDER_EMAILS="$(GARDER_EMAILS)" GARDER_DUMP="$(GARDER_DUMP)" \
	 bash scripts/import_prod_to_demo.sh

# Sauvegarde la production dans `dumps/` — le même dump qu'`import_prod_db`,
# sans restauration. Lecture seule sur la source, donc ni garde ni question.
#
#   make backup_prod_db
backup_prod_db: ## Sauvegarde la production dans dumps/ — lecture seule, rien n'est restauré
	@SOURCE_PROFILE="$(SOURCE_PROFILE)" bash scripts/backup_prod_db.sh

# Charge un des dumps de `dumps/` dans une base locale, choisi dans un menu.
# Même garde de localité et même question qu'`import_prod_db`.
#
#   make load_dump                          # menu → dev
#   make load_dump TARGET_PROFILE=test      # menu → test
#   make load_dump DUMP=dumps/<fichier>     # sans le menu
load_dump: ## Charge un dump de dumps/ (menu) dans une base locale — détruit la cible (TARGET_PROFILE=test, DUMP=…, YES=1)
	@TARGET_PROFILE="$(TARGET_PROFILE)" YES="$(YES)" DUMP="$(DUMP)" \
	 bash scripts/load_dump.sh

reset_test_db: ## Remet la base de test à zéro (.env.test)
	$(call refuser_si_distant,$(TEST_DB_URL))
	DATABASE_URL="$(TEST_DB_URL)" sqlx database reset -y -f

seed_accounts: ## Seed les comptes dev (scripts/seed_accounts.json)
	DATABASE_URL="$(DATABASE_URL)" cargo run -- seed-accounts

# Seed synthétique de la suite e2e : un space, DevCoach (celui que BYPASS_AUTH
# connecte, repéré par son nom) et onze autres coachs. Idempotent — rejouable
# sans risque. Dans la base **e2e** : c'est le profil, et non une URL, qui dit au
# binaire où écrire — `AppConfig` lit `.env.<EXEC_PROFILE>`.
seed_e2e: ## Seed synthétique de la base e2e (space + 12 coachs, idempotent)
	EXEC_PROFILE=e2e cargo run -- seed-e2e

# Vide la base e2e (toutes les tables sauf les registres de migrations) et la
# reseede, sous le serveur e2e vivant. Refuse si une session pytest tient la
# base. Préalable de `make e2e`.
reset_e2e_db: ## Vide et reseede la base e2e, serveur e2e vivant (cf. carte 641)
	@./scripts/reset_e2e_db.sh

# Détruit et recrée la base e2e, puis la peuple. Le binaire applique les
# migrations au démarrage, `seed_e2e` compris. Recours pour un schéma cassé ;
# le nettoyage courant, c'est `reset_e2e_db`.
init_e2e_db: ## Remet la base e2e (kreek_e2e) à zéro et la peuple
	$(call refuser_si_distant,$(E2E_DB_URL))
	DATABASE_URL="$(E2E_DB_URL)" sqlx database reset -y -f
	@$(MAKE) --no-print-directory seed_e2e

init_db: reset_db ## reset_db + import des données legacy + seed comptes dev (WITH_SEED=1 pour aussi affecter les coachs aux spaces)
	@$(MAKE) --no-print-directory load_data

# Import legacy + seed comptes dev (+ affectation coachs aux spaces si
# WITH_SEED=1). Partagé par init_db (après reset_db) et init_remote_demo_db (après
# create_demo_db + migrate) — seule la création de la base diffère entre les
# deux, le chargement des données est identique.
load_data:
	@echo ""
	@echo "  Import des données legacy…"
	@./scripts/import_all.sh
ifneq ($(WITH_ACCOUNTS),0)
	@echo ""
	@echo "  Seed des comptes dev…"
	@DATABASE_URL="$(DATABASE_URL)" cargo run -- seed-accounts
endif
ifeq ($(WITH_SEED),1)
	@echo ""
	@echo "  Affectation des coachs aux spaces…"
	@./scripts/seed_space_members.sh
endif
	@echo ""
	@echo "  ✓ Base initialisée"
	@echo ""

# DROP + CREATE explicite avec OWNER — n'est appelé que par init_remote_demo_db.
# `sqlx database reset` (utilisé par reset_db/init_db) DROP+CREATE+migrate en
# une seule connexion : la base est alors possédée par qui l'exécute. Pour la
# démo, distante et partagée, DATABASE__USER doit rester un compte restreint,
# pas un compte avec droit CREATEDB. ADMIN_URL (droits admin, connecté sur une
# base de maintenance) fait donc le DROP + CREATE ... OWNER, et DB_OWNER
# devient propriétaire dès la création — aucun droit d'administration ne lui
# est nécessaire ensuite pour migrer ou importer.
#
# WITH (FORCE) (PG13+) coupe les connexions actives sans prévenir : accepté
# ici car la base de démo est jetable par construction (double confirmation
# déjà exigée par init_remote_demo_db) — ne pas généraliser ce comportement ailleurs.
# `WITH (FORCE)` coupe les connexions actives sans prévenir, pour les deux
# profils.
#
# Un temps réservé à la démo, jetable par construction. Étendu à la production
# parce qu'une **première** mise en service se fait serveur arrêté ou presque, et
# qu'un DROP qui échoue faute d'avoir fermé une session oubliée n'apprend rien —
# il oblige seulement à recommencer. La protection qui compte n'est pas là :
# c'est `REFUS_SI_PEUPLEE`, qui arrête la commande sur une base qui a déjà des
# comptes.
#
# Le comportement n'est pas paramétré : les deux appelants veulent le même, et
# une branche que personne n'emprunte rassure sans jamais être exercée.
create_remote_db:
	@psql "$(ADMIN_URL)" -v ON_ERROR_STOP=1 \
	    -c "DROP DATABASE IF EXISTS \"$(DB_NAME)\" WITH (FORCE);" \
	    -c "CREATE DATABASE \"$(DB_NAME)\" OWNER \"$(DB_OWNER)\" ENCODING 'UTF8';"

# Migrations + chargement des données sur la base de démo, une fois
# create_demo_db passé. Migre avec l'accès applicatif (DATABASE_URL) : il est
# déjà propriétaire de la base fraîchement créée, donc habilité à créer les
# objets des migrations sans droit admin.
init_remote_data: migrate
	@$(MAKE) --no-print-directory load_data WITH_ACCOUNTS=$(WITH_ACCOUNTS)

# Même chose que init_db, mais sur la base de démo — distante et partagée par
# construction, d'où le préfixe `remote.` de son profil. Contrairement à init_db, la base
# n'est pas recréée par le compte applicatif : create_demo_db sépare l'accès
# admin (DROP/CREATE ... OWNER) de l'accès applicatif restreint (migrations,
# import). La double confirmation reste là parce qu'une faute de profil est
# irrattrapable.
#
# DATABASE_URL est relu depuis $(DEMO_ENV_FILE) et passé explicitement aux
# sous-make :
# sans ça, un `export DATABASE_URL=…dev…` dans le shell appelant l'emporterait
# (cf. le `$(if $(DATABASE_URL),…)` en tête de fichier) et on réinitialiserait
# la base dev tout en important dans la démo.
# Cible générique des mises en service distantes. Ne s'appelle pas directement :
# `init_remote_demo_db` et `init_remote_prod_db` la paramètrent.
#
# `make -n init_remote_db` **n'est pas un essai à blanc**. Make exécute les
# lignes `$(MAKE)` même sous `-n`, donc les contrôles de cohérence et les
# interrogations de la base ont réellement lieu. Seule la partie destructrice
# reste protégée — par les confirmations, qui échouent faute d'entrée.
init_remote_db:
	@[ -f $(ENV_FILE) ] || { \
	    echo ""; \
	    echo "  Erreur : $(ENV_FILE) introuvable."; \
	    echo "  Créez-le avec DATABASE__URL, DATABASE__ADMIN_URL et"; \
	    echo "  DATABASE__HOST/PORT/USER/PWD/NAME"; \
	    echo "  (DATABASE__ADMIN_URL : accès admin distinct, connecté sur la"; \
	    echo "   base de maintenance 'postgres', droits CREATEDB — utilisé"; \
	    echo "   uniquement pour DROP/CREATE DATABASE. DATABASE__URL reste"; \
	    echo "   l'accès applicatif restreint, propriétaire de la base dès sa"; \
	    echo "   création. Les cinq variables DATABASE__* restent nécessaires"; \
	    echo "   pour les scripts d'import)."; \
	    echo ""; \
	    exit 1; \
	}
	@url=$$(grep -E '^DATABASE__URL='       $(ENV_FILE) | cut -d= -f2- | $(unquote)); \
	 admin_url=$$(grep -E '^DATABASE__ADMIN_URL=' $(ENV_FILE) | cut -d= -f2- | $(unquote)); \
	 host=$$(grep -E '^DATABASE__HOST=' $(ENV_FILE) | cut -d= -f2- | $(unquote)); \
	 user=$$(grep -E '^DATABASE__USER=' $(ENV_FILE) | cut -d= -f2- | $(unquote)); \
	 name=$$(grep -E '^DATABASE__NAME=' $(ENV_FILE) | cut -d= -f2- | $(unquote)); \
	 [ -n "$$url" ] && [ -n "$$admin_url" ] && [ -n "$$host" ] && [ -n "$$user" ] && [ -n "$$name" ] || { \
	     echo "  Erreur : DATABASE__URL, DATABASE__ADMIN_URL, DATABASE__HOST, DATABASE__USER ou DATABASE__NAME manquant dans $(ENV_FILE)."; exit 1; }; \
	 case "$$url" in \
	     *"$$host"*) ;; \
	     *) echo "  Erreur : DATABASE__URL ne pointe pas sur DATABASE__HOST ($$host) dans $(ENV_FILE)."; \
	        echo "  Refus : sqlx et les scripts d'import viseraient deux bases différentes."; exit 1 ;; \
	 esac; \
	 case "$$url" in \
	     *"$$name"*) ;; \
	     *) echo "  Erreur : DATABASE__URL ne pointe pas sur DATABASE__NAME ($$name) dans $(ENV_FILE)."; \
	        echo "  Refus : sqlx et les scripts d'import viseraient deux bases différentes."; exit 1 ;; \
	 esac; \
	 case "$$url" in \
	     *"$$user"*) ;; \
	     *) echo "  Erreur : DATABASE__URL n'utilise pas DATABASE__USER ($$user) dans $(ENV_FILE)."; \
	        echo "  Refus : la base serait créée avec ce compte comme OWNER, mais migrée/importée avec un autre."; exit 1 ;; \
	 esac; \
	 case "$$admin_url" in \
	     *"$$host"*) ;; \
	     *) echo "  Erreur : DATABASE__ADMIN_URL ne pointe pas sur DATABASE__HOST ($$host) dans $(ENV_FILE)."; exit 1 ;; \
	 esac; \
	 admin_db=$${admin_url##*/}; admin_db=$${admin_db%%\?*}; \
	 [ "$$admin_db" != "$$name" ] || { \
	     echo "  Erreur : DATABASE__ADMIN_URL pointe sur DATABASE__NAME ($$name)."; \
	     echo "  Refus : impossible de DROP une base à laquelle on est connecté — DATABASE__ADMIN_URL doit viser une base de maintenance (ex. 'postgres')."; exit 1; }; \
	 if [ "$(REFUS_SI_PEUPLEE)" = "1" ]; then \
	     existe=$$(psql "$$admin_url" -tAc "SELECT 1 FROM pg_database WHERE datname = '$$name'" 2>/dev/null) || { \
	         echo "  Erreur : impossible d'interroger $$host avec DATABASE__ADMIN_URL."; \
	         echo "  Refus : on ne détruit pas une base dont on n'a pas pu lire l'état."; exit 1; }; \
	     if [ "$$existe" = "1" ]; then \
	         a_table=$$(psql "$$url" -tAc "SELECT to_regclass('auth__users') IS NOT NULL") || { \
	             echo "  Erreur : la base $$name existe mais n'a pas pu être lue."; \
	             echo "  Refus : une base illisible n'est pas une base vide."; exit 1; }; \
	         if [ "$$a_table" = "t" ]; then \
	             comptes=$$(psql "$$url" -tAc "SELECT count(*) FROM auth__users"); \
	         else comptes=0; fi; \
	     else comptes=0; fi; \
	     [ "$$comptes" = "0" ] || { \
	         echo ""; \
	         echo "  \033[1m\033[31mRefus : la base contient déjà $$comptes compte(s).\033[0m"; \
	         echo ""; \
	         echo "  Cette cible est une **première mise en service**. Elle refuse de"; \
	         echo "  s'exécuter sur une base peuplée : ce n'est pas une précaution"; \
	         echo "  d'usage mais sa définition même."; \
	         echo ""; \
	         echo "  Pour repartir de zéro malgré tout, videz la base à la main —"; \
	         echo "  délibérément, et pas par une commande qui le fait au passage."; \
	         echo ""; \
	         exit 1; }; \
	 fi; \
	 echo ""; \
	 echo "  \033[1m\033[31m/!\\  DESTRUCTION COMPLÈTE DE LA BASE $(LIBELLE)\033[0m"; \
	 echo ""; \
	 echo "     Profil : $(PROFILE)   ($(ENV_FILE))"; \
	 echo "     Hôte   : $$host"; \
	 echo "     Base   : $$name  (owner : $$user)"; \
	 echo ""; \
	 echo "  DROP DATABASE (WITH FORCE — les connexions actives seront coupées)"; \
	 echo "  puis CREATE DATABASE ... OWNER $$user,"; \
	 echo "  migrations et réimport complet."; \
	 echo "  Les comptes, espaces et articles existants seront perdus."; \
	 echo ""; \
	 printf "  Confirmation 1/$(NB_CONFIRMATIONS) — tapez \033[1moui\033[0m pour continuer : "; \
	 read -r answer; \
	 [ "$$answer" = "oui" ] || { echo "  Annulé."; exit 1; }; \
	 printf "  Confirmation 2/$(NB_CONFIRMATIONS) — retapez le nom de la base (\033[1m%s\033[0m) : " "$$name"; \
	 read -r confirm; \
	 [ "$$confirm" = "$$name" ] || { echo "  Annulé — le nom saisi ne correspond pas."; exit 1; }; \
	 if [ "$(CONFIRMER_LIBELLE)" = "1" ]; then \
	     printf "  Confirmation 3/$(NB_CONFIRMATIONS) — tapez \033[1m%s\033[0m : " "$(LIBELLE)"; \
	     read -r prod; \
	     [ "$$prod" = "$(LIBELLE)" ] || { echo "  Annulé."; exit 1; }; \
	 fi; \
	 echo ""; \
	 $(MAKE) --no-print-directory create_remote_db ADMIN_URL="$$admin_url" DB_NAME="$$name" DB_OWNER="$$user" && \
	 $(MAKE) --no-print-directory init_remote_data EXEC_PROFILE=$(PROFILE) DATABASE_URL="$$url" WITH_ACCOUNTS=$(WITH_ACCOUNTS)

# ── Les deux mises en service distantes ──────────────────────────────────────
#
# Même corps, deux garde-fous différents. Ce qui les sépare tient dans les
# variables ci-dessous, et rien d'autre : le fichier d'environnement, le libellé
# des avertissements, et trois drapeaux.
#
#                        démo          production
#   WITH_ACCOUNTS        1             0    pas de seed de comptes en production
#   REFUS_SI_PEUPLEE     0             1    refuse une base qui a déjà des comptes
#   CONFIRMER_LIBELLE    0             1    troisième confirmation
#
# `WITH_ACCOUNTS=0` en production n'est pas un oubli : `scripts/seed_accounts.json`
# porte un mot de passe en clair, versionné dans le dépôt. Les coachs importés du
# legacy conservent leur hachage Django, que la connexion ne sait pas vérifier —
# ils passent tous par « mot de passe oublié », ce qui réécrit leur hachage en
# argon2. C'est connu et assumé.
init_remote_demo_db: ## Idem sur la base de démo distante (.env.remote.demo) — DROP+CREATE...OWNER via un accès admin séparé, double confirmation exigée
	@$(MAKE) --no-print-directory init_remote_db \
	    PROFILE=$(DEMO_PROFILE) ENV_FILE=$(DEMO_ENV_FILE) LIBELLE="DE DÉMO" \
	    WITH_ACCOUNTS=1 REFUS_SI_PEUPLEE=0 CONFIRMER_LIBELLE=0 NB_CONFIRMATIONS=2

# Première mise en service : elle crée la base de production et y verse les
# données legacy. Elle **refuse** de s'exécuter sur une base qui contient déjà
# des comptes — ce n'est pas une précaution d'usage, c'est sa définition. Rejouée
# par erreur sur une production en service, elle s'arrête au lieu de détruire.
init_remote_prod_db: ## Première mise en service de la production (.env.remote.prod) — DROP+CREATE...OWNER, refuse une base déjà peuplée, sans seed de comptes, triple confirmation
	@$(MAKE) --no-print-directory init_remote_db \
	    PROFILE=$(PROD_PROFILE) ENV_FILE=$(PROD_ENV_FILE) LIBELLE="DE PRODUCTION" \
	    WITH_ACCOUNTS=0 REFUS_SI_PEUPLEE=1 CONFIRMER_LIBELLE=1 NB_CONFIRMATIONS=3

# ── Qualité Rust standard (axe 1) ────────────────────────────────────────────
##@ Qualité & architecture
lint: ## Formatage (fmt) + linting (clippy)
	@echo ""
	@echo "\033[1m\033[34m┌─ Axe 1 · Qualité Rust standard\033[0m"
	@echo ""
	@echo "  \033[1mFormatage...\033[0m"
	@cargo fmt --check
	@echo "  \033[32m✓ PASS\033[0m  cargo fmt"
	@echo ""
	@echo "  \033[1mLinting (correctness + unused imports)...\033[0m"
	@if cargo clippy --tests -- \
		-D clippy::correctness \
		-D unused-imports \
		-D unreachable-patterns \
		-D irrefutable-let-patterns \
		2>&1 | tee /tmp/kreek-clippy.log | grep -qE "^error"; then \
		echo "  \033[31m✗ FAIL\033[0m  cargo clippy"; \
		grep "^error" /tmp/kreek-clippy.log; \
		exit 1; \
	fi
	@echo "  \033[32m✓ PASS\033[0m  cargo clippy"
	@echo ""
	@WARN_COUNT=$$(cargo clippy 2>&1 | grep -c "^warning:" || true); \
		echo "  \033[33m⚠\033[0m  $$WARN_COUNT warning(s) de style non-bloquants — \`cargo clippy\` pour le détail"
	@echo ""

# Corrige la forme de ce que `lint` signale, jamais le sens : retire les imports
# inutilisés (clippy et le groupe `unused` éteints, seul `unused-imports`
# rallumé — pas `-A warnings`, qui l'éteindrait aussi), puis reformate avec
# rustfmt. Les autres erreurs de `lint` (clippy::correctness, motifs
# inatteignables…) touchent au sens : elles restent à corriger à la main.
fix_lint: ## Corrige la forme signalée par lint : imports inutilisés + cargo fmt
	cargo clippy --fix --allow-dirty --allow-staged --tests -- -A clippy::all -A unused -W unused-imports
	cargo fmt

# Typage statique : le compilateur Rust, sans produire de binaire. `--all-targets`
# couvre aussi les tests, exemples et benchs. SQLX_OFFLINE : les macros `query!`
# se vérifient contre le cache `.sqlx/` (comme la CI), sans base joignable.
typecheck: ## Typage statique (cargo check --all-targets, cache sqlx hors ligne)
	SQLX_OFFLINE=true cargo check --all-targets --locked

# ── Vérifications architecturales (axes 2–6) ──────────────────────────────────
# Audit des dépendances — cible dédiée, branchée sur le job `audit` de la CI.
#
# Sortie de `make lint` volontairement : un avis publié cette nuit par RustSec
# ferait échouer `fmt` et `clippy`, dont il ne dit rien, sous un titre
# « Qualité » qui induirait en erreur. Un échec d'audit doit se lire comme tel.
#
# `--deny warnings` n'est pas du zèle : les avis `unmaintained` et `unsound` ne
# sont pas des vulnérabilités et ne bloqueraient pas sans lui. Or au moment
# d'écrire cette cible, le seul avis portant sur une crate **réellement
# compilée** était de ce type (`atty`), quand la seule « vulnérabilité »
# signalée portait sur une crate absente du binaire. Sans `--deny warnings`,
# l'audit criait sur ce qui ne nous concernait pas et se taisait sur le reste.
#
# En local, l'absence du binaire est tolérée : on n'impose pas une installation
# à qui lance `make lint` pour vérifier un formatage. En CI elle échoue — sans
# quoi il suffirait que le binaire disparaisse du runner pour retrouver le vert
# silencieux que cette cible existe pour supprimer (cf. carte 272).
#
# Pour débloquer un échec : `cargo tree -i <crate> -e all --target all`. Rien
# n'est imprimé → entrée de verrou jamais compilée, à ignorer dans
# `.cargo/audit.toml` avec son motif. Un chemin est imprimé → exposition réelle,
# à corriger par une montée de version ou un remplacement.
audit: ## Avis de sécurité des dépendances (cargo audit --deny warnings)
	@echo ""
	@echo "\033[1m\033[34m┌─ Audit des dépendances\033[0m"
	@echo ""
	@if command -v cargo-audit >/dev/null 2>&1; then \
		cargo audit --deny warnings && echo "  \033[32m✓ PASS\033[0m  cargo audit"; \
	elif [ -n "$$CI" ]; then \
		echo "  \033[31m✗ FAIL\033[0m  cargo-audit absent du runner — l'étape ne peut pas être sautée en CI"; \
		exit 1; \
	else \
		echo "  \033[33m⚠ SKIP\033[0m  cargo-audit non installé (cargo install cargo-audit --locked)"; \
	fi
	@echo ""

check-arch: ## Vérifications architecturales (axes 2 à 18)
	@./scripts/check-arch.sh all

# Nom standard attendu par l'usine (frontières entre couches et BCs). Alias de
# `check-arch` plutôt que copie : un seul script, celui que la CI lance déjà.
arch: check-arch ## Alias de check-arch (nom standard de l'usine)

# Détection de duplication (jscpd), rapport JSON dans REPORT=…
#
# jscpd est un outil Node ; le projet n'en a pas. Il vit donc dans un paquet
# npm de développement isolé, `tools/jscpd/`, épinglé par son
# `package-lock.json` et installé à la première demande (`npm ci`), sans
# toucher au reste du dépôt. Sont analysés le Rust et les gabarits HTML de
# `src/` et `tests/` (hors `.venv` de la suite e2e). Le code de retour ne dit
# rien des clones : c'est le rapport qui les compte.
JSCPD_DIR := tools/jscpd
JSCPD := $(JSCPD_DIR)/node_modules/.bin/jscpd

$(JSCPD): $(JSCPD_DIR)/package-lock.json
	npm ci --prefix $(JSCPD_DIR) --no-audit --no-fund
	@touch $@

dup: $(JSCPD) ## Détection de duplication (jscpd), rapport JSON dans REPORT=…
	$(if $(REPORT),,$(error REPORT requis (ex. make dup REPORT=dup.json)))
	@mkdir -p "$(dir $(abspath $(REPORT)))"
	$(JSCPD) src tests \
		--format rust,markup \
		--ignore "**/.venv/**,**/node_modules/**,**/target/**,**/__pycache__/**" \
		--reporters json \
		--output "$(dir $(abspath $(REPORT)))" \
		--report-name "$(basename $(notdir $(REPORT)))"
	@[ "$(suffix $(REPORT))" = ".json" ] || mv "$(basename $(abspath $(REPORT))).json" "$(abspath $(REPORT))"

# ── Couverture de tests (axe 7) ───────────────────────────────────────────────
coverage: ## Couverture de tests (nécessite cargo-llvm-cov)
	@if ! command -v cargo-llvm-cov >/dev/null 2>&1; then \
		echo ""; \
		echo "  \033[33m⚠\033[0m  cargo-llvm-cov non installé."; \
		echo "     Installer avec : cargo install cargo-llvm-cov"; \
		echo "     Puis relancer  : make coverage"; \
		echo ""; \
		exit 1; \
	fi
	@echo ""
	@echo "\033[1m\033[34m┌─ Axe 7 · Couverture de tests\033[0m"
	@echo ""
	DATABASE_URL="$(TEST_DB_URL)" \
		cargo llvm-cov \
		--ignore-filename-regex="(tests|io/web|io/repository|main\.rs)" \
		--summary-only
	@echo ""
	@echo "  Rapport HTML : cargo llvm-cov --html --open"
	@echo ""

# ── Pipeline complet ──────────────────────────────────────────────────────────
analyze: lint check-arch ## lint + check-arch (pipeline CI complet)
	@echo ""
	@echo "\033[1m\033[32m  ✓ Pipeline d'analyse terminé\033[0m"
	@echo ""
