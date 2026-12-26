-- Automatic clip suggestions (docs/VODS_CLIPS.md): every moment the detectors notice, first waiting
-- for the seconds after it to be recorded, then kept 30 days with the clip it made or why it made
-- none, so a missed or empty clip can be explained.
CREATE TABLE auto_moments (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    broadcast_id text NOT NULL REFERENCES broadcasts(id) ON DELETE CASCADE,
    -- No foreign key: the row outlives the recording.
    video_id text NOT NULL,
    kind text NOT NULL,
    title text NOT NULL,
    -- On the recording's own clock: the moment, and where its clip ends.
    at_ms bigint NOT NULL,
    end_ms bigint NOT NULL,
    -- Loud moments: the segment's level and the stream's usual one, in dBFS.
    level_db real,
    usual_db real,
    outcome text NOT NULL DEFAULT 'PENDING',
    clip_id text REFERENCES videos(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    decided_at timestamptz
);
CREATE INDEX auto_moments_broadcast ON auto_moments (broadcast_id);
CREATE INDEX auto_moments_video ON auto_moments (video_id, at_ms);
CREATE INDEX auto_moments_pending ON auto_moments (at_ms, id) WHERE outcome = 'PENDING';
CREATE INDEX auto_moments_clip ON auto_moments (clip_id);
CREATE INDEX auto_moments_created ON auto_moments (created_at);
