-- When an account was last seen. Sessions are deleted at sign-out and 30 days after their last use, so
-- they can't show a year away. The true dates are gone, so every account starts as seen now.
ALTER TABLE users ADD COLUMN last_seen_at timestamptz NOT NULL DEFAULT now();
-- Open username claims were opened without that record, so they can't be decided fairly.
UPDATE username_claims SET status='REJECTED',decided_at=now(),reason='Closed by S.V.E.R: we had no reliable record of when this account was last used. We keep one now, and you can ask again once the account has been unused for 12 months.' WHERE status IN ('WAITING','READY');
-- Which sign-in turned alerts on for a device, so ending that sign-in ends them. NULL: registered before
-- this, or by the previous release; the app and the website fill it in on their next visit.
ALTER TABLE push_subscriptions ADD COLUMN session_id text;
ALTER TABLE expo_devices ADD COLUMN session_id text;
ALTER TABLE staff_push_subscriptions ADD COLUMN session_id text;
