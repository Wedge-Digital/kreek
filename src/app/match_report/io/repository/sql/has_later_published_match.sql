-- L'équipe $1 a-t-elle, dans la saison du rapport $2, un autre rapport publié
-- après lui ? Garde-fou de la correction : le classement cumulatif ne sait
-- retirer que le dernier match de chaque équipe.
--
-- La date de publication est celle du **dernier** `MatchReportPublished` : un
-- rapport corrigé puis republié prend la place de son dernier envoi. Seuls les
-- rapports en phase `Published` comptent — un rapport en cours de correction
-- n'a plus de ligne au classement.
WITH last_publication AS (
    SELECT match_report_id, max(occurred_at) AS published_at
    FROM match_report_event_store
    WHERE event_type = 'MatchReportPublished'
    GROUP BY match_report_id
),
this_report AS (
    SELECT p.season_id, lp.published_at
    FROM match_report_proj p
    JOIN last_publication lp USING (match_report_id)
    WHERE p.match_report_id = $2
)
SELECT EXISTS (
    SELECT 1
    FROM match_report_proj other
    JOIN last_publication lp USING (match_report_id)
    JOIN this_report t ON t.season_id = other.season_id
    WHERE other.match_report_id <> $2
      AND other.phase = 'Published'
      AND (other.home_team_id = $1 OR other.away_team_id = $1)
      AND lp.published_at > t.published_at
)
