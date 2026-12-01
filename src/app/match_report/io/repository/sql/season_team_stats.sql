-- Les totaux par équipe d'une saison, sur les comptes rendus publiés (carte 474).
--
-- Une seule requête pour les six tableaux : ils viennent du même instantané et
-- restent cohérents entre eux, même si une publication tombe pendant le calcul.
--
-- - La phase est lue en direct : un compte rendu dépublié ou annulé sort des
--   statistiques aussitôt.
-- - Les équipes partent des comptes rendus, pas des actions : une équipe qui a
--   joué sans rien marquer existe, à zéro.
-- - `UNION ALL` : deux camps identiques par le hasard des chiffres sont deux
--   matchs, pas un doublon.
-- - `LEFT JOIN` + `COALESCE` : un camp sans action n'a pas de ligne dans
--   `counts` ; sans `COALESCE`, la somme vaudrait NULL.
-- - « Pour » : les actions du camp de l'équipe. « Contre » : celles du camp
--   adverse du même compte rendu.
-- - Blessures : les seules `Sortie`, pas les `Blesse` ; passes : les seules
--   `Passe`, pas les `Lancer`.
WITH reports AS (
    SELECT match_report_id, home_team_id, away_team_id
    FROM match_report_proj
    WHERE season_id = $1 AND phase = 'Published'
),
sides AS (
    SELECT match_report_id, home_team_id AS team_id, 'home' AS own, 'away' AS opp FROM reports
    UNION ALL
    SELECT match_report_id, away_team_id, 'away', 'home' FROM reports
),
counts AS (
    SELECT match_report_id, team_side,
           count(*) FILTER (WHERE action_json = '"Touchdown"'::jsonb) AS td,
           count(*) FILTER (WHERE action_json = '"Sortie"'::jsonb)    AS cas,
           count(*) FILTER (WHERE action_json = '"Agression"'::jsonb) AS fouls,
           count(*) FILTER (WHERE action_json = '"Passe"'::jsonb)     AS passes
    FROM match_report_actions
    WHERE NOT is_deleted AND match_report_id IN (SELECT match_report_id FROM reports)
    GROUP BY match_report_id, team_side
)
SELECT s.team_id,
       COALESCE(sum(o.td), 0)::int     AS td_for,
       COALESCE(sum(x.td), 0)::int     AS td_against,
       COALESCE(sum(o.cas), 0)::int    AS cas_for,
       COALESCE(sum(x.cas), 0)::int    AS cas_against,
       COALESCE(sum(o.fouls), 0)::int  AS fouls,
       COALESCE(sum(o.passes), 0)::int AS passes
FROM sides s
LEFT JOIN counts o ON o.match_report_id = s.match_report_id AND o.team_side = s.own
LEFT JOIN counts x ON x.match_report_id = s.match_report_id AND x.team_side = s.opp
GROUP BY s.team_id
