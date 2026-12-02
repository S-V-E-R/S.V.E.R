-- Go-live alerts for guild followers (docs/GUILDS.md, docs/NOTIFICATIONS.md). A guild_live row reuses
-- broadcast_id, so the existing UNIQUE (user_id, broadcast_id) keeps one go-live notice per person per
-- broadcast across channel and guild follows. Later migrations append their own kinds to these lists.
ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK (kind IN ('live','guild_application','guild_decision','guild_invite','squad_invite','sub_ending','hook_disabled','dm','light','mod_review','good_works','achievement','tier','guild_live'));
ALTER TABLE notification_type_settings DROP CONSTRAINT notification_type_settings_kind_check;
ALTER TABLE notification_type_settings ADD CONSTRAINT notification_type_settings_kind_check
    CHECK (kind IN ('guild_application','guild_decision','guild_invite','squad_invite','dm','light','guild_live'));
