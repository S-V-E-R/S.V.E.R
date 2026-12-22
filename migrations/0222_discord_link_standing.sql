-- The Discord account that added the bot, checked again whenever its link is used. NULL on a link
-- made before this, which does nothing until the bot is added again.
ALTER TABLE discord_servers ADD COLUMN linked_by text;

-- A restricted member stays restricted after leaving and rejoining the home server, until staff lift
-- it. Members with an open escalation are restricted now.
ALTER TABLE discord_members ADD COLUMN restricted_at timestamptz;
INSERT INTO discord_members (discord_user, restricted_at)
SELECT user_id, created_at FROM discord_escalations WHERE resolved_at IS NULL
ON CONFLICT (discord_user) DO UPDATE SET restricted_at = EXCLUDED.restricted_at;
