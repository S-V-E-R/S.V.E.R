-- Go-live posts for S.V.E.R streamers who aren't in the Discord server (docs/DISCORD_BOT.md "Go-live
-- alerts and streamers"). Members' posts stay in discord_stream_accounts. A row is one broadcast,
-- removed with its post 4 hours after the end, or at once when the account is erased.
CREATE TABLE discord_sver_posts (
    broadcast_id text PRIMARY KEY,
    user_id text REFERENCES users(id) ON DELETE SET NULL,
    title text NOT NULL,
    game text,
    post_channel text,
    message_id text,
    started_at timestamptz NOT NULL DEFAULT now(),
    offline_at timestamptz
);
CREATE INDEX discord_sver_posts_user ON discord_sver_posts(user_id);
