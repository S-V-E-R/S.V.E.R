-- Take It Down (docs/TAKE_IT_DOWN.md "Identical copies"): an animated emote's frames are kept apart
-- from the fingerprints of the whole file, so an image copied into one frame is no longer treated
-- as the same image as the emote.
ALTER TABLE media_fingerprints ADD COLUMN frames text[] NOT NULL DEFAULT '{}';
CREATE INDEX media_fingerprints_frames ON media_fingerprints USING gin(frames);
-- Files this release still has to index again. Apart from `fingerprinted`, whose queue an older
-- release would work through in the old way after a rollback.
ALTER TABLE media_objects ADD COLUMN reindex boolean NOT NULL DEFAULT false;

-- Animated emotes saved before this: everything known about them becomes frame data and their
-- stored files are indexed again. A still emote has at most 8 fingerprints (its source and three
-- sizes, two each) and an animated one at least 11, which also finds emotes deleted since.
WITH animated AS (
    UPDATE media_fingerprints SET frames = hashes, hashes = '{}'
    WHERE root LIKE 'emotes/%' AND cardinality(hashes) > 8
    RETURNING root
)
UPDATE media_objects o SET reindex = true FROM animated a
WHERE split_part(o.key, '/', 1) || '/' || split_part(o.key, '/', 2) = a.root;

-- Outside emotes (7TV, BTTV, FFZ) copied before their files were recorded: a removal request can now
-- find and delete them. Their fingerprints and sizes are filled in from the stored files.
INSERT INTO media_objects(key, kind, bytes, fingerprinted, reindex)
SELECT 'outside/' || f.provider || '/' || lower(f.emote_id) || '/' || size || '.' || name.ext, 'outside_emote', 0, true, true
FROM outside_emote_files f,
    unnest(ARRAY[28, 56, 112]) size,
    unnest(CASE WHEN f.still THEN ARRAY[f.ext, 'still.webp'] ELSE ARRAY[f.ext] END) name(ext)
ON CONFLICT DO NOTHING;

-- A live recording's segment that couldn't be read in time is skipped, and the whole recording is
-- compared again once it ends.
ALTER TABLE frame_sources ADD COLUMN slow boolean NOT NULL DEFAULT false;
