-- Stream tags (docs/CHANNEL_ADDITIONS.md "Stream tags"): up to 5 short words or phrases saved on
-- the channel (speedrun, first playthrough, cozy), shown on the stream and used by search and the
-- Browse tag filter. The API stores them lowercase after the blocked-word filter.
ALTER TABLE stream_settings
    ADD COLUMN tags text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tags) <= 5);
