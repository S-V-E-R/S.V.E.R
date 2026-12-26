-- A supporter membership stopped because its member is restricted with no end date, so the member is
-- told once per membership (docs/SUPPORT.md "Subscriptions"). Channel subscriptions need no mark:
-- theirs end at Stripe, and the row forgets them.
ALTER TABLE platform_subscriptions ADD COLUMN stopped_by_restriction boolean NOT NULL DEFAULT false;
