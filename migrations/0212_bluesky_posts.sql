-- Bluesky go-live posts (docs/COMMUNITY.md "Bluesky go-live posts"): a streamer links their own
-- Bluesky account with an app password (sealed) and turns posting on; off until they do.
CREATE TABLE bluesky_accounts (
    channel_id text PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    did text NOT NULL,
    handle text NOT NULL,
    app_password text NOT NULL,
    post_live boolean NOT NULL DEFAULT false,
    problem text,
    created_at timestamptz NOT NULL DEFAULT now()
);
-- One go-live post per broadcast, retried like Discord posts.
CREATE TABLE bluesky_posts (
    id bigserial PRIMARY KEY,
    broadcast_id text NOT NULL UNIQUE REFERENCES broadcasts(id) ON DELETE CASCADE,
    channel_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    attempts integer NOT NULL DEFAULT 0,
    available_at timestamptz NOT NULL DEFAULT now(),
    delivered_at timestamptz,
    uri text,
    error text,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX bluesky_posts_due ON bluesky_posts(available_at) WHERE delivered_at IS NULL;
