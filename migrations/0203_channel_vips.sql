-- Channel VIPs (docs/LIVE_STREAMS.md "VIPs"): regulars the owner or a moderator picks out. A VIP gets
-- a badge and skips slow mode, the link block, subscribers-only and followers-only chat, and the
-- account-age and loyalty gates. Banned words and AutoMod still apply; VIPs moderate nothing.
CREATE TABLE channel_vips (
    channel_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    appointed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (channel_id, user_id),
    CHECK (channel_id <> user_id)
);
CREATE INDEX channel_vips_user ON channel_vips (user_id);
