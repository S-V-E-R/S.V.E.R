-- Catalog games were linked by title to same-named staff categories that aren't games (Steam's
-- game "Art" to the Art category), which then looked for that game's cover. Title links now never
-- reach these genres, which never get automatic art (docs/LIVE_STREAMS.md "Automatically
-- refreshed game catalog"; streams/catalog.rs NON_GAME_GENRES lists the same genres). This undoes
-- the old links and any automatic art they fetched. A game's own category, staff-reviewed links
-- and staff-uploaded art stay.
UPDATE game_catalog g SET category_id = NULL
FROM stream_categories c
WHERE g.category_id = c.id AND NOT g.reviewed
  AND c.genre IN ('art', 'education_coding', 'music', 'crafting_making', 'community_events')
  AND c.id <> CASE WHEN g.source_id LIKE 'steam%' THEN g.source_id ELSE 'wikidata-' || lower(g.source_id) END;

WITH stale AS (
    UPDATE stream_categories n SET image_key = NULL, image_checked_at = NULL
    FROM stream_categories o
    WHERE n.id = o.id AND NOT n.image_manual AND n.image_key IS NOT NULL
      AND n.genre IN ('art', 'education_coding', 'music', 'crafting_making', 'community_events')
    RETURNING o.image_key
)
UPDATE media_objects m SET delete_after = now()
FROM stale WHERE m.key LIKE split_part(stale.image_key, '@', 1) || '/%';

-- Steam's tag genre for a game Wikidata also knows. Wikidata's own genres often settle none
-- (broad tags, two groups, or a genre with no group), which left most such games unpickable.
ALTER TABLE game_catalog ADD COLUMN steam_genre text REFERENCES faction_genres(id);

-- Wikidata pages followed the endpoint's internal order, so the sweep skipped about 3,600 games
-- (Minecraft among them). Start a full sweep now instead of after the next daily wait, and walk
-- every Steam game once more so the games Wikidata already holds get their Steam genre.
UPDATE game_catalog_sync SET cursor = '', recent = false, next_run_at = now(),
    lease_token = NULL, lease_until = NULL,
    steam_cursor = 0, steam_since = 0, steam_next_run_at = now();
