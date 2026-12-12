-- Creator analytics depth (docs/ANALYTICS.md "Audience", "Follows lost", "Daily totals").

-- watch_visits: coarse audience attributes set once at visit start (docs/ANALYTICS.md "Audience").
ALTER TABLE watch_visits
  ADD COLUMN device text CHECK (device IN ('computer','phone','tablet','ios_app','android_app','desktop_app')),
  ADD COLUMN country text CHECK (country ~ '^[A-Z]{2}$');
-- NULL device/country = recorded before this change, or unknown.

-- Follows lost: one row per follow that ended, no follower id (totals only). Kept 90 days.
-- Follows removed by account deletion (cascade) are not counted.
CREATE TABLE follow_losses (
  channel_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  at timestamptz NOT NULL DEFAULT now(),
  followed_at timestamptz NOT NULL,            -- when the follow began, so it still counts as gained
  reason text NOT NULL CHECK (reason IN ('unfollow','block','removed'))
);
CREATE INDEX follow_losses_channel ON follow_losses(channel_id, at);
CREATE INDEX follow_losses_at ON follow_losses(at);
-- Every follow gained, whether it still stands or has ended since (follows gained per day must not
-- drop a follow whose loss is counted). Ended follows are kept 90 days, like the raw visits.
CREATE VIEW follow_gains AS
  SELECT following_id AS channel_id, created_at AS at FROM follows
  UNION ALL SELECT channel_id, followed_at FROM follow_losses;

-- When a recorded view first counted (daily VOD / Highlight / clip views). NULL on older rows: use started_at.
ALTER TABLE video_playback ADD COLUMN counted_at timestamptz;
CREATE INDEX video_playback_counted_day ON video_playback ((coalesce(counted_at, started_at))) WHERE counted;

-- Per channel per UTC day, kept indefinitely (deleted with the channel's account).
CREATE TABLE analytics_days (
  channel_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  day date NOT NULL,
  watch_seconds double precision NOT NULL DEFAULT 0,
  discovery_seconds double precision NOT NULL DEFAULT 0,
  visits integer NOT NULL DEFAULT 0,
  viewers integer NOT NULL DEFAULT 0,          -- distinct counted viewers that day
  live_seconds double precision NOT NULL DEFAULT 0,
  peak_viewers integer NOT NULL DEFAULT 0,
  avg_viewers double precision,                -- mean of per-minute counted+trusted snapshots that day; NULL if not live
  new_follows integer NOT NULL DEFAULT 0,
  lost_follows integer NOT NULL DEFAULT 0,
  chat_messages integer NOT NULL DEFAULT 0,    -- chat is kept 7 days, so older backfilled days hold 0
  chatters integer NOT NULL DEFAULT 0,
  vod_views integer NOT NULL DEFAULT 0,
  highlight_views integer NOT NULL DEFAULT 0,
  clip_views integer NOT NULL DEFAULT 0,
  beacon_views integer NOT NULL DEFAULT 0,
  beacon_seconds double precision NOT NULL DEFAULT 0,
  beacon_completions integer NOT NULL DEFAULT 0,
  PRIMARY KEY (channel_id, day)
);
-- Per Beacon per UTC day (beacon_playback itself is pruned after 2 days).
CREATE TABLE beacon_days (
  beacon_id text NOT NULL REFERENCES beacons(id) ON DELETE CASCADE,
  day date NOT NULL,
  views integer NOT NULL DEFAULT 0,
  watched_seconds double precision NOT NULL DEFAULT 0,
  completions integer NOT NULL DEFAULT 0,
  PRIMARY KEY (beacon_id, day)
);

-- Lookups for the daily rollup across all channels and the per-stream markers.
CREATE INDEX integrity_snapshots_taken ON integrity_snapshots(taken_at);
CREATE INDEX follows_created ON follows(created_at);
CREATE INDEX beacon_playback_day ON beacon_playback(day) WHERE counted;
CREATE INDEX ad_breaks_broadcast ON ad_breaks(broadcast_id);
