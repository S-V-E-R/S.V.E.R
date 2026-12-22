-- Take It Down (docs/TAKE_IT_DOWN.md "Identical copies"): an animated emote's frames are kept apart
-- from the fingerprints of the whole file, so an image copied into one frame is no longer treated
-- as the same image as the emote.
ALTER TABLE media_fingerprints ADD COLUMN frames text[] NOT NULL DEFAULT '{}';
CREATE INDEX media_fingerprints_frames ON media_fingerprints USING gin(frames);

-- Animated emotes saved before this: everything known about them becomes frame data and their
-- stored files are indexed again. A still emote has at most 8 fingerprints (its source and three
-- sizes, two each) and an animated one at least 11, which also finds emotes deleted since.
WITH animated AS (
    UPDATE media_fingerprints SET frames = hashes, hashes = '{}'
    WHERE root LIKE 'emotes/%' AND cardinality(hashes) > 8
    RETURNING root
)
UPDATE media_objects o SET fingerprinted = false FROM animated a
WHERE split_part(o.key, '/', 1) || '/' || split_part(o.key, '/', 2) = a.root;
