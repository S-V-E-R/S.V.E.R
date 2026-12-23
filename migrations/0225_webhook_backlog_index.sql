-- Each webhook pass reads the next due deliveries of every hook and board, never a whole backlog.
-- These replace the indexes on available_at alone, which nothing else used.
CREATE INDEX hook_deliveries_next ON hook_deliveries (hook_id, available_at, id) WHERE delivered_at IS NULL;
DROP INDEX hook_deliveries_due;
CREATE INDEX outbox_next ON outbox (channel_id, available_at, id) WHERE delivered_at IS NULL;
DROP INDEX outbox_due;
