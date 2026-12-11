-- Catalog games were linked by title to same-named staff categories that aren't games (Steam's
-- game "Art" to the Art category), which then looked for that game's cover. Title links now only
-- reach game genres (docs/LIVE_STREAMS.md "Automatically refreshed game catalog"); this undoes
-- the old ones. A game's own category and staff-reviewed links stay.
UPDATE game_catalog g SET category_id = NULL
FROM stream_categories c
WHERE g.category_id = c.id AND NOT g.reviewed
  AND c.genre NOT IN ('fps_battle_royale', 'mmos_rpgs', 'rts_moba', 'strategy_4x', 'fighting',
    'sports_racing', 'card_board', 'puzzle_simulation', 'cozy_sandbox', 'coop_party')
  AND c.id <> CASE WHEN g.source_id LIKE 'steam%' THEN g.source_id ELSE 'wikidata-' || lower(g.source_id) END;
