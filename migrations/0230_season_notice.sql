-- "Season 1 is over" notices when a war season ends (docs/FACTIONS.md, "Seasons").
ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK(kind IN ('live','guild_application','guild_decision','guild_invite','squad_invite','sub_ending','hook_disabled','dm','light','mod_review','good_works','achievement','tier','season'));
-- War seasons whose result the bot has posted on Discord, so each is posted once.
CREATE TABLE discord_season_posts (
    season_id bigint PRIMARY KEY REFERENCES faction_seasons(id) ON DELETE CASCADE,
    posted_at timestamptz NOT NULL DEFAULT now()
);
