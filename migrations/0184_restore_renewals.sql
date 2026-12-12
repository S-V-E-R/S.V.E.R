-- Renewals stopped because the subscriber's account was deleted, so cancelling the deletion can
-- turn them back on.
ALTER TABLE channel_subs ADD COLUMN stopped_by_deletion boolean NOT NULL DEFAULT false;
ALTER TABLE platform_subscriptions ADD COLUMN stopped_by_deletion boolean NOT NULL DEFAULT false;
