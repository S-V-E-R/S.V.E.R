-- War Council seats can hold a guild (an org) as well as a channel (docs/PROFILES.md "War Council").
ALTER TABLE war_council ALTER COLUMN member_id DROP NOT NULL;
ALTER TABLE war_council ADD COLUMN guild_id text REFERENCES guilds(id) ON DELETE CASCADE;
ALTER TABLE war_council ADD CONSTRAINT war_council_one_kind CHECK (num_nonnulls(member_id, guild_id) = 1);
ALTER TABLE war_council ADD CONSTRAINT war_council_guild_once UNIQUE (user_id, guild_id);
CREATE INDEX war_council_guild ON war_council (guild_id) WHERE guild_id IS NOT NULL;

-- Home sections the owner hides (docs/PROFILES.md "Home: ordered by the owner").
ALTER TABLE profiles ADD COLUMN home_hidden text[] NOT NULL DEFAULT '{}';
