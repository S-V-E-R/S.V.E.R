-- Reactions (docs/VODS_CLIPS.md): how far the streamer's voice and the rest of their sound were above
-- their own usual, in standard deviations, so a reaction's clip or lack of one can be explained.
ALTER TABLE auto_moments ADD COLUMN voice_sd real, ADD COLUMN game_sd real;
