-- Go-live alerts email followers by default, as docs/NOTIFICATIONS.md specifies (in-site, push
-- and email). Only verified addresses get mail, and every go-live email has a one-click
-- unsubscribe. Saved choices, including every unsubscribe, are left as they are.
ALTER TABLE notification_settings ALTER COLUMN email SET DEFAULT true;
