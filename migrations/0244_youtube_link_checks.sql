-- YouTube's API rules let a site keep a channel's name for at most 30 days without checking it
-- again, and want it gone after the person takes the access back. `checked_at` is when a YouTube
-- link's access and handle were last confirmed (docs/LINKED_CHAT.md, "YouTube").
ALTER TABLE linked_chat_accounts ADD COLUMN checked_at timestamptz NOT NULL DEFAULT now();
