-- When an app last said it can hear the streamer's microphone apart from the game
-- (docs/VODS_CLIPS.md "Reactions"). While it does, the stream's mixed sound suggests no clips.
ALTER TABLE videos ADD COLUMN voice_at timestamptz;
