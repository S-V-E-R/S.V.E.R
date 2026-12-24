-- docs/MAGNET.md "What counts as a moment" (Endgame): how long each channel's battle royale streams
-- have been checked since MAGNet last read that game's players- or squads-left counter on anyone's
-- stream, so staff hear when a game update hides it. The previous release never touches this table.
CREATE TABLE game_counters (
    game text NOT NULL,
    owner_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    seconds double precision NOT NULL DEFAULT 0,
    -- When the counter was last read on this channel.
    read_at timestamptz,
    -- Set on the whole game when staff are told, which happens at most once a week.
    alerted_at timestamptz,
    PRIMARY KEY (game, owner_id)
);
CREATE INDEX game_counters_owner ON game_counters(owner_id);
