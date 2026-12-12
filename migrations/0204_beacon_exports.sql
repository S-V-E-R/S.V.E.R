-- Vertical exports (docs/BEACONS.md "Export for TikTok, Shorts and Reels"): the creator's own copy
-- of a Beacon with a caption drawn at the top and the moving watermark, made on request.
ALTER TABLE beacons
    ADD COLUMN export_key text,
    ADD COLUMN export_caption text CHECK (char_length(export_caption) <= 80),
    ADD COLUMN export_failure text;
ALTER TABLE beacon_jobs DROP CONSTRAINT beacon_jobs_kind_check;
ALTER TABLE beacon_jobs ADD CONSTRAINT beacon_jobs_kind_check CHECK (kind IN ('PROCESS','DELETE','EXPORT'));
