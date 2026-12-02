-- Guild roster analytics (docs/GUILDS.md "Roster analytics", docs/ANALYTICS.md): a member lets the
-- guild's leader and officers see their channel's totals. Off by default. The row is deleted when the
-- member leaves, so sharing is off again after a rejoin.
ALTER TABLE guild_members ADD COLUMN analytics_share boolean NOT NULL DEFAULT false;
