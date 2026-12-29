-- Monthly and yearly recaps (docs/RECAPS.md). Raw visits are deleted after 90 days, so each month's
-- totals are worked out once, when it closes, and kept until the account is deleted or its owner
-- turns recaps off. Only that person ever sees them.
ALTER TABLE users ADD COLUMN recaps boolean NOT NULL DEFAULT true;

-- Months already worked out for everyone.
CREATE TABLE recap_runs (
  month date PRIMARY KEY CHECK (extract(day FROM month) = 1),
  ran_at timestamptz NOT NULL DEFAULT now()
);
-- What one person did in a month: as a viewer, and as a streamer if they went live.
CREATE TABLE recaps (
  user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  month date NOT NULL,
  viewer jsonb NOT NULL,
  creator jsonb,
  PRIMARY KEY (user_id, month)
);
-- How long they watched each channel that month.
CREATE TABLE recap_channels (
  user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  month date NOT NULL,
  channel_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  seconds double precision NOT NULL,
  streams integer NOT NULL,
  PRIMARY KEY (user_id, month, channel_id)
);
CREATE INDEX recap_channels_channel ON recap_channels(channel_id);
