-- Animated custom emotes (docs/LIVE_STREAMS.md "Custom emotes"): an animated upload keeps its
-- animation, with first-frame stills beside each size for viewers who reduce motion. Emotes
-- uploaded before this were stored as their first frame and stay still.
ALTER TABLE channel_emotes ADD COLUMN animated boolean NOT NULL DEFAULT false;
