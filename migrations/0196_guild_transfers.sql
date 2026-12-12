-- A guild leadership transfer is two-sided: the leader proposes, the member accepts, and the
-- change completes after a cooling-off. One open transfer per guild.
CREATE TABLE guild_transfers(
    guild_id text PRIMARY KEY REFERENCES guilds(id) ON DELETE CASCADE,
    proposed_by text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    to_user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    proposed_at timestamptz NOT NULL DEFAULT now(),
    accepted_at timestamptz,
    completes_at timestamptz,
    CHECK (proposed_by <> to_user_id),
    CHECK ((accepted_at IS NULL) = (completes_at IS NULL))
);
CREATE INDEX guild_transfers_to_user ON guild_transfers(to_user_id);
