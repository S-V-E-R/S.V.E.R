-- Platformers (and Metroidvanias) now classify as Speedrunning and rhythm games as Music when no
-- more specific genre applies. Walk
-- every Steam game again so games already read get the new genres; Wikidata's daily full sweep
-- reclassifies its own entries.
UPDATE game_catalog_sync SET steam_cursor = 0, steam_since = 0, steam_next_run_at = now();
