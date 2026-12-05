#!/usr/bin/env bash
#
# Remplace la base de **démo** distante par une copie de la production, adresses
# électroniques anonymisées.
#
#   make import_prod_to_demo GARDER_EMAILS=moi@exemple.fr
#   make import_prod_to_demo GARDER_EMAILS=moi@exemple.fr,autre@exemple.fr
#   make import_prod_to_demo                  # toutes les adresses anonymisées
#
# But : répéter un déploiement sur des données représentatives, sans que la
# démo puisse écrire aux vrais coachs.
#
# ── Ce que ce script détruit, et ce qu'il ne touche jamais ───────────────────
#
# Il **détruit la base de démo** (`DROP DATABASE … WITH (FORCE)` : les
# connexions du serveur de démo sont coupées) et la remplace. Il ne fait sur la
# production qu'un `pg_dump`, c'est-à-dire des lectures.
#
# `import_prod_db.sh` refuse toute cible distante, sans dérogation ; ce script
# est l'unique exception, et elle est étroite :
#
#   1. la cible est le profil `remote.demo`, et lui seul — elle ne se
#      paramètre pas ;
#   2. la cible ne doit désigner la production ni par son URL, ni par son
#      couple hôte + nom de base ;
#   3. deux confirmations : « oui », puis le nom de la base de démo retapé.
#
# ── Les adresses électroniques ──────────────────────────────────────────────
#
# La démo porte une clé Resend : avec les vraies adresses, une notification de
# journée ou d'inscription déclenchée en démo partirait chez les vrais coachs.
# Chaque adresse devient donc `coach-<empreinte>@example.invalid`, sauf celles
# de `GARDER_EMAILS`. Toute colonne `email` du schéma est traitée (aujourd'hui
# `auth__users` et `spaces__user_cache`). L'empreinte dérive de l'adresse
# d'origine : les tables restent cohérentes entre elles, et l'unicité tient.
# Les adresses des charges utiles d'`event_log` sont masquées aussi.
#
# Les coachs gardés se connectent avec leur mot de passe de production. Les
# autres ne peuvent plus se connecter (leur adresse n'existe pas) ; `BYPASS_AUTH`
# reste le moyen d'agir en leur nom.
#
# ── Les migrations ──────────────────────────────────────────────────────────
#
# Elles ne sont **pas** rejouées ici : ce serait appliquer celles du clone de
# travail, peut-être en avance sur le binaire déployé en démo, qui refuserait
# alors de démarrer. Le binaire applique les siennes au démarrage
# (`run_migrations()` dans `main.rs`) : **redémarrez la démo** après l'import.
#
# ── Le dump ─────────────────────────────────────────────────────────────────
#
# Le dump reste dans `dumps/` (ignoré par git) avec les vraies données : il est
# effacé à la fin, sauf `GARDER_DUMP=1`.
#
# ── La sauvegarde de la démo ────────────────────────────────────────────────
#
# Avant tout, la démo est sauvegardée dans `dumps/<hôte>_demo-<date>.dump`, et
# ce fichier est **toujours gardé**. Si la sauvegarde échoue, rien n'est touché.
# La commande pour revenir en arrière est affichée à la fin.
set -euo pipefail

RACINE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$RACINE"

SOURCE_PROFILE="remote.prod"
TARGET_PROFILE="remote.demo"
GARDER_EMAILS="${GARDER_EMAILS:-}"
GARDER_DUMP="${GARDER_DUMP:-0}"

# shellcheck source=lib/prod_db.sh
source scripts/lib/prod_db.sh

variable_du_profil() {
    grep -E "^$2=" ".env.$1" 2>/dev/null | head -1 | cut -d= -f2- | tr -d '"'"'"
}

# La marche à suivre pour remettre la démo dans l'état sauvegardé. Les URL ne
# sont pas affichées : elles se lisent dans `.env.remote.demo` (règle 16).
retour_arriere() {
    echo "    Pour remettre la démo dans son état d'avant, avec les URL de"
    echo "    .env.$TARGET_PROFILE (DATABASE__ADMIN_URL, puis DATABASE__URL) :"
    echo ""
    echo "        psql \"<DATABASE__ADMIN_URL>\" \\"
    echo "          -c 'DROP DATABASE \"$TARGET_NAME\" WITH (FORCE);' \\"
    echo "          -c 'CREATE DATABASE \"$TARGET_NAME\" OWNER \"$TARGET_USER\";'"
    echo "        pg_restore --no-owner --no-privileges \\"
    echo "          --dbname=\"<DATABASE__URL>\" $SAUVEGARDE_DEMO"
}

SOURCE_URL=$(url_du_profil "$SOURCE_PROFILE")
TARGET_URL=$(url_du_profil "$TARGET_PROFILE")
SOURCE_HOTE=$(hote_de "$SOURCE_URL")
TARGET_HOTE=$(hote_de "$TARGET_URL")
TARGET_ADMIN_URL=$(variable_du_profil "$TARGET_PROFILE" DATABASE__ADMIN_URL)
TARGET_NAME=$(variable_du_profil "$TARGET_PROFILE" DATABASE__NAME)
TARGET_USER=$(variable_du_profil "$TARGET_PROFILE" DATABASE__USER)
PROD_NAME=$(variable_du_profil "$SOURCE_PROFILE" DATABASE__NAME)

[ -n "$TARGET_ADMIN_URL" ] && [ -n "$TARGET_NAME" ] && [ -n "$TARGET_USER" ] \
    || echec "DATABASE__ADMIN_URL, DATABASE__NAME ou DATABASE__USER manquant dans .env.$TARGET_PROFILE."

# ── Garde 2 : la cible n'est pas la production ───────────────────────────────
[ "$SOURCE_URL" != "$TARGET_URL" ] \
    || echec "Refus : la démo et la production sont la même URL."
# La démo et la production vivent sur le même serveur Postgres, joint sous
# deux noms (IP publique, nom Tailscale) : l'hôte ne les distingue pas, seul le
# nom de la base le fait. Même nom, refus, quel que soit l'hôte.
if [ "$TARGET_NAME" = "$PROD_NAME" ]; then
    echec "Refus : la base de démo porte le nom de la base de production ($PROD_NAME)."
fi

# Les adresses gardées : minuscules, sans espaces, en littéraux SQL.
garder_sql="''"
if [ -n "$GARDER_EMAILS" ]; then
    garder_sql=$(printf '%s' "$GARDER_EMAILS" | tr '[:upper:]' '[:lower:]' | tr -d ' ' | tr ',' '\n' \
        | grep -v '^$' | sed "s/'/''/g; s/.*/'&'/" | paste -sd, -)
fi

# ── Garde 3 : les confirmations ──────────────────────────────────────────────
echo ""
echo "  ${rouge}${gras}/!\\  Remplacer la base de DÉMO par la production${nul}"
echo ""
echo "     Source  : $(sans_secret "$SOURCE_URL")   (lecture seule)"
echo "     Cible   : $(sans_secret "$TARGET_URL")   ${rouge}(sera détruite)${nul}"
echo "     Base    : $TARGET_NAME  (owner : $TARGET_USER)"
if [ -n "$GARDER_EMAILS" ]; then
    echo "     Gardées : $GARDER_EMAILS"
else
    echo "     Gardées : aucune — toutes les adresses seront anonymisées"
fi
echo ""
echo "  Les connexions du serveur de démo seront coupées ; redémarrez-le ensuite."
echo ""
printf "  Confirmation 1/2 — tapez ${gras}oui${nul} pour continuer : "
read -r reponse < /dev/tty || reponse=""
[ "$reponse" = "oui" ] || { echo ""; echo "  Abandon."; echo ""; exit 1; }
printf "  Confirmation 2/2 — retapez le nom de la base (${gras}%s${nul}) : " "$TARGET_NAME"
read -r nom < /dev/tty || nom=""
[ "$nom" = "$TARGET_NAME" ] || { echo ""; echo "  Abandon — le nom ne correspond pas."; echo ""; exit 1; }

# ── Le tunnel vers la démo ───────────────────────────────────────────────────
#
# Postgres n'écoute plus que sur la machine elle-même : la démo, comme la
# production, se joint par un tunnel SSH quand son profil porte `SSH_TUNNEL`.
# Celui de `lib/prod_db.sh` ne réécrit que `SOURCE_URL` et n'en tient qu'un à
# la fois ; celui-ci réécrit les deux URL de la démo, et reste ouvert de la
# sauvegarde à l'anonymisation, pendant que la production ouvre et ferme le
# sien.
TUNNEL_CIBLE_SOCKET=""
fermer_tunnel_cible() {
    [ -n "$TUNNEL_CIBLE_SOCKET" ] && [ -S "$TUNNEL_CIBLE_SOCKET" ] || return 0
    ssh -S "$TUNNEL_CIBLE_SOCKET" -O exit "$TUNNEL_CIBLE_DESTINATION" 2>/dev/null || true
}
nettoyer() {
    fermer_tunnel
    fermer_tunnel_cible
    if [ "$GARDER_DUMP" != "1" ] && [ -n "${DUMP:-}" ]; then rm -f "$DUMP"; fi
}
trap nettoyer EXIT

TUNNEL_CIBLE_DESTINATION=$(tunnel_du_profil "$TARGET_PROFILE")
if [ -n "$TUNNEL_CIBLE_DESTINATION" ]; then
    port_distant=$(port_de "$TARGET_URL"); port_distant="${port_distant:-5432}"
    port_local=$(port_local_libre)
    TUNNEL_CIBLE_SOCKET="$(mktemp -u "${TMPDIR:-/tmp}/kreek-tunnel-demo.XXXXXX")"
    echo ""
    echo "      Tunnel SSH (démo) : 127.0.0.1:$port_local → $TUNNEL_CIBLE_DESTINATION:$port_distant"
    ssh -f -N -M -S "$TUNNEL_CIBLE_SOCKET" -o ExitOnForwardFailure=yes \
        -L "127.0.0.1:$port_local:localhost:$port_distant" "$TUNNEL_CIBLE_DESTINATION" \
        || echec "Le tunnel SSH vers « $TUNNEL_CIBLE_DESTINATION » n'a pas pu s'ouvrir."
    TARGET_URL=$(printf '%s' "$TARGET_URL" | sed -E "s#@[^/@]+/#@127.0.0.1:$port_local/#")
    TARGET_ADMIN_URL=$(printf '%s' "$TARGET_ADMIN_URL" | sed -E "s#@[^/@]+/#@127.0.0.1:$port_local/#")
fi

# ── La sauvegarde de la démo ─────────────────────────────────────────────────
# Toutes les données, sessions comprises : c'est un retour arrière, pas une
# copie de travail. Un `pg_dump` en échec laisse un fichier vide : il est retiré,
# et le script s'arrête avant d'avoir rien détruit.
echo ""
echo "  ${gras}1/5${nul}  Sauvegarde de la démo…"
mkdir -p dumps
SAUVEGARDE_DEMO="dumps/${TARGET_HOTE}_demo-$(date +%Y_%m_%d_%H_%M_%S).dump"
pg_dump --format=custom --no-owner --no-privileges \
    --file="$SAUVEGARDE_DEMO" "$TARGET_URL" \
    || { rm -f "$SAUVEGARDE_DEMO"; echec "La sauvegarde de la démo a échoué — rien n'a été touché."; }
echo "      $SAUVEGARDE_DEMO ($(du -h "$SAUVEGARDE_DEMO" | cut -f1))"

# ── Le dump ──────────────────────────────────────────────────────────────────
echo "  ${gras}2/5${nul}  Lecture de la production…"
ouvrir_tunnel_si_besoin "$SOURCE_PROFILE"
trap nettoyer EXIT   # `ouvrir_tunnel_si_besoin` a posé le sien : on reprend la main
dumper_production "$SOURCE_URL" "$SOURCE_HOTE"
fermer_tunnel

# ── La cible ─────────────────────────────────────────────────────────────────
echo "  ${gras}3/5${nul}  Remise à zéro de la démo…"
trap 'echo ""; echo "  ${rouge}${gras}/!\\  Échec après la remise à zéro : la démo est incomplète.${nul}"; echo ""; retour_arriere; echo ""' ERR
psql "$TARGET_ADMIN_URL" -q -v ON_ERROR_STOP=1 \
    -c "DROP DATABASE IF EXISTS \"$TARGET_NAME\" WITH (FORCE);" \
    -c "CREATE DATABASE \"$TARGET_NAME\" OWNER \"$TARGET_USER\" ENCODING 'UTF8';"

echo "  ${gras}4/5${nul}  Restauration…"
# Avec l'accès applicatif : il possède la base neuve, donc tous les objets
# restaurés. Mêmes options et même tolérance qu'`import_prod_db.sh`.
pg_restore --no-owner --no-privileges --dbname="$TARGET_URL" "$DUMP" 2>&1 \
    | grep -vE "^$" | sed 's/^/      /' || true

# ── L'anonymisation ──────────────────────────────────────────────────────────
echo "  ${gras}5/5${nul}  Anonymisation des adresses…"
psql "$TARGET_URL" -q -v ON_ERROR_STOP=1 <<SQL
BEGIN;
CREATE TEMP TABLE garder(email text) ON COMMIT DROP;
INSERT INTO garder SELECT unnest(ARRAY[$garder_sql]::text[]);

CREATE FUNCTION pg_temp.anonyme(e text) RETURNS text LANGUAGE sql IMMUTABLE AS
  \$\$ SELECT 'coach-' || left(md5(lower(e)), 16) || '@example.invalid' \$\$;

-- Toute colonne « email » du schéma, plutôt qu'une liste figée : une table
-- ajoutée ou retirée par une migration est suivie sans retoucher ce script.
DO \$\$
DECLARE c record;
BEGIN
  FOR c IN SELECT table_name FROM information_schema.columns
            WHERE table_schema = 'public' AND column_name = 'email'
              AND data_type IN ('character varying', 'text')
  LOOP
    EXECUTE format(
      'UPDATE %I SET email = pg_temp.anonyme(email)
        WHERE lower(email) NOT IN (SELECT email FROM garder)', c.table_name);
    RAISE NOTICE 'anonymisée : %.email', c.table_name;
  END LOOP;
END
\$\$;

-- Le journal n'envoie rien, mais il porte les adresses dans ses charges utiles.
UPDATE event_log
   SET payload = regexp_replace(payload::text,
                                '"email"\s*:\s*"[^"]*"',
                                '"email": "masque@example.invalid"', 'g')::jsonb
 WHERE payload::text ~ '"email"';
COMMIT;
SQL

restantes=$(psql "$TARGET_URL" -t -A -c \
    "SELECT count(*) FROM auth__users WHERE email NOT LIKE '%@example.invalid'")
gardees_attendues=$(printf '%s' "$GARDER_EMAILS" | tr ',' '\n' | grep -c . || true)
echo "      $restantes adresse(s) réelle(s) restante(s) (attendu : au plus $gardees_attendues)"
[ "$restantes" -le "$gardees_attendues" ] \
    || echec "Plus d'adresses réelles que d'adresses gardées : vérifiez la démo avant de la redémarrer."

echo ""
echo "  ${vert}${gras}✓${nul} Démo remplacée par la production, adresses anonymisées."
echo ""
echo "    Redémarrez le serveur de démo : il appliquera ses migrations au"
echo "    démarrage. Les sessions ne sont pas copiées, chacun se reconnecte."
echo ""
echo "    Sauvegarde de la démo d'avant : $SAUVEGARDE_DEMO"
echo ""
retour_arriere
if [ "$GARDER_DUMP" = "1" ]; then
    echo ""
    echo "    Le dump garde les vraies données, en clair sur ce disque :"
    echo ""
    echo "        rm $DUMP"
fi
echo ""
