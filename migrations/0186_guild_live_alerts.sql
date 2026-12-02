-- Go-live alerts for guild followers (docs/GUILDS.md, docs/NOTIFICATIONS.md). A guild_live row reuses
-- broadcast_id, so the existing UNIQUE (user_id, broadcast_id) keeps one go-live notice per person per
-- broadcast across channel and guild follows.
-- Both lists are the FULL list for the orgs round (0186, 0189, 0191, 0195 restate the same text), so
-- the result is the same whichever of those migrations runs last.
ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK (kind IN ('live','guild_application','guild_decision','guild_invite','squad_invite','sub_ending','hook_disabled','dm','light','mod_review','good_works','achievement','tier','guild_live','guild_transfer','org_offer','agency_offer','agency_client'));
ALTER TABLE notification_type_settings DROP CONSTRAINT notification_type_settings_kind_check;
ALTER TABLE notification_type_settings ADD CONSTRAINT notification_type_settings_kind_check
    CHECK (kind IN ('guild_application','guild_decision','guild_invite','squad_invite','dm','light','guild_live','org_offer','agency_offer','agency_client'));
