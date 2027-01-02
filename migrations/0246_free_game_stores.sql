-- Free games from every PC store the bot reads, not only Epic, Steam and GOG. The previous release
-- still runs on this.
ALTER TABLE discord_free_games DROP CONSTRAINT discord_free_games_store_check;
ALTER TABLE discord_free_games ADD CONSTRAINT discord_free_games_store_check
    CHECK (store IN ('epic', 'steam', 'gog', 'ubisoft', 'ea', 'battlenet', 'pc'));
