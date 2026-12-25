-- Each stream starts with a fresh chat unless the channel keeps its past chat (docs/LIVE_STREAMS.md,
-- "Fresh chat each stream").
ALTER TABLE chat_settings ADD COLUMN keep_history boolean NOT NULL DEFAULT false;
-- The chat sequence when the broadcast was first confirmed live: its chat is the messages after it.
-- Broadcasts from before this have none, so nothing is cut until the channel's next stream.
ALTER TABLE broadcasts ADD COLUMN chat_seq bigint;
