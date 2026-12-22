-- The Discord account that added the bot, checked again whenever its link is used. NULL on a link
-- made before this, which does nothing until the bot is added again.
ALTER TABLE discord_servers ADD COLUMN linked_by text;
