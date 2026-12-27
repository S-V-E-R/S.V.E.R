-- Guild tournaments: signups, check-in, elimination, Swiss and round robin formats, and casters
-- (docs/TOURNAMENTS.md). Additive: the previous release runs on this schema.
CREATE TABLE tournaments (
    id text PRIMARY KEY,
    guild_id text NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
    created_by text REFERENCES users(id) ON DELETE SET NULL,
    category_id text NOT NULL REFERENCES stream_categories(id),
    title text NOT NULL CHECK (char_length(title) BETWEEN 3 AND 80),
    rules text NOT NULL DEFAULT '' CHECK (char_length(rules) <= 4000),
    prize text NOT NULL DEFAULT '' CHECK (char_length(prize) <= 300),
    format text NOT NULL CHECK (format IN ('SINGLE', 'DOUBLE', 'SWISS', 'ROUND_ROBIN')),
    -- Swiss: a set number of rounds, or play until this many wins (through) or losses (out).
    swiss_rounds smallint CHECK (swiss_rounds BETWEEN 3 AND 9),
    swiss_wins smallint CHECK (swiss_wins BETWEEN 2 AND 4),
    -- After Swiss or round robin: a bracket for the top `advance`, or for everyone with swiss_wins.
    playoff text CHECK (playoff IN ('SINGLE', 'DOUBLE')),
    advance smallint CHECK (advance IN (2, 4, 8, 16)),
    -- Single elimination: the semifinal losers play for third.
    third_place boolean NOT NULL DEFAULT false,
    -- Double elimination: a second grand final if the lower bracket's winner takes the first.
    final_reset boolean NOT NULL DEFAULT false,
    team_size smallint NOT NULL CHECK (team_size BETWEEN 1 AND 10),
    substitutes smallint NOT NULL DEFAULT 0 CHECK (substitutes BETWEEN 0 AND 5),
    capacity smallint NOT NULL CHECK (capacity IN (4, 8, 16, 32, 64)),
    best_of smallint NOT NULL CHECK (best_of IN (1, 3, 5, 7)),
    final_best_of smallint NOT NULL CHECK (final_best_of IN (1, 3, 5, 7)),
    adults_only boolean NOT NULL DEFAULT false,
    starts_at timestamptz NOT NULL,
    status text NOT NULL DEFAULT 'OPEN' CHECK (status IN ('OPEN', 'LIVE', 'COMPLETED', 'CANCELLED')),
    -- The match on the cast, chosen by a manager or caster; the overlay shows it.
    featured smallint,
    checkin_notified_at timestamptz,
    started_at timestamptz,
    ended_at timestamptz,
    -- Staff removal; restored if the strike is overturned.
    removed_at timestamptz,
    revision bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((format = 'SWISS') = (num_nonnulls(swiss_rounds, swiss_wins) = 1)),
    CHECK (num_nonnulls(swiss_rounds, swiss_wins) < 2),
    CHECK (playoff IS NULL OR format IN ('SWISS', 'ROUND_ROBIN')),
    CHECK ((advance IS NOT NULL) = (playoff IS NOT NULL AND swiss_wins IS NULL)),
    CHECK (format <> 'ROUND_ROBIN' OR capacity <= 16)
);
CREATE INDEX tournaments_guild ON tournaments (guild_id, starts_at DESC);
CREATE INDEX tournaments_active ON tournaments (starts_at) WHERE status IN ('OPEN', 'LIVE');

-- One side of the bracket: a player, or a team. user_id is its captain.
CREATE TABLE tournament_entries (
    id text PRIMARY KEY,
    tournament_id text NOT NULL REFERENCES tournaments(id) ON DELETE CASCADE,
    user_id text REFERENCES users(id) ON DELETE SET NULL,
    -- A team's name; empty for a solo entry, which shows its player.
    name text NOT NULL DEFAULT '' CHECK (char_length(name) <= 30),
    -- Lets teammates join through the captain's link.
    join_code text UNIQUE,
    seed smallint,
    checked_in_at timestamptz,
    -- Withdrew or was removed after the start.
    out_at timestamptz,
    -- Where they finished (1 to 4), once the tournament is over.
    place smallint,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX tournament_entries_of ON tournament_entries (tournament_id);
CREATE INDEX tournament_entries_captain ON tournament_entries (user_id);
CREATE UNIQUE INDEX tournament_entry_name ON tournament_entries (tournament_id, lower(name)) WHERE name <> '';

CREATE TABLE tournament_players (
    tournament_id text NOT NULL REFERENCES tournaments(id) ON DELETE CASCADE,
    user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    entry_id text NOT NULL REFERENCES tournament_entries(id) ON DELETE CASCADE,
    -- Their name in the game, shown to this tournament's players and managers.
    handle text NOT NULL CHECK (char_length(handle) BETWEEN 1 AND 40),
    joined_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tournament_id, user_id)
);
CREATE INDEX tournament_players_entry ON tournament_players (entry_id);
CREATE INDEX tournament_players_user ON tournament_players (user_id);

CREATE TABLE tournament_casters (
    tournament_id text NOT NULL REFERENCES tournaments(id) ON DELETE CASCADE,
    user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role text NOT NULL CHECK (role IN ('play_by_play', 'analyst', 'host')),
    invited_by text REFERENCES users(id) ON DELETE SET NULL,
    accepted_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tournament_id, user_id)
);
CREATE INDEX tournament_casters_user ON tournament_casters (user_id);

-- Each bracket match knows where its winner and loser go (`*_to`, side B when `*_b`); Swiss and round
-- robin matches (TABLE) count toward the standings instead. A side that is `set`
-- with no entry is a bye. guilds/bracket.rs is the only writer.
CREATE TABLE tournament_matches (
    tournament_id text NOT NULL REFERENCES tournaments(id) ON DELETE CASCADE,
    n smallint NOT NULL,
    stage text NOT NULL CHECK (stage IN ('TABLE', 'UPPER', 'LOWER', 'THIRD', 'FINAL', 'RESET')),
    round smallint NOT NULL,
    slot smallint NOT NULL,
    a_entry text REFERENCES tournament_entries(id),
    b_entry text REFERENCES tournament_entries(id),
    a_set boolean NOT NULL,
    b_set boolean NOT NULL,
    -- What each side's captain reported, always as (A's wins, B's wins).
    a_says_a smallint,
    a_says_b smallint,
    b_says_a smallint,
    b_says_b smallint,
    a_score smallint,
    b_score smallint,
    winner_entry text REFERENCES tournament_entries(id),
    decided boolean NOT NULL,
    forfeit boolean NOT NULL,
    -- A manager set the result, rather than two matching reports.
    settled boolean NOT NULL,
    win_to smallint,
    win_b boolean NOT NULL,
    lose_to smallint,
    lose_b boolean NOT NULL,
    starts_at timestamptz,
    PRIMARY KEY (tournament_id, n)
);
CREATE INDEX tournament_matches_a ON tournament_matches (a_entry);
CREATE INDEX tournament_matches_b ON tournament_matches (b_entry);

-- Which casters are on which match.
CREATE TABLE tournament_cast (
    tournament_id text NOT NULL,
    n smallint NOT NULL,
    user_id text NOT NULL,
    PRIMARY KEY (tournament_id, n, user_id),
    FOREIGN KEY (tournament_id, n) REFERENCES tournament_matches(tournament_id, n) ON DELETE CASCADE,
    FOREIGN KEY (tournament_id, user_id) REFERENCES tournament_casters(tournament_id, user_id) ON DELETE CASCADE
);
CREATE INDEX tournament_cast_caster ON tournament_cast (tournament_id, user_id);

-- What managers did, for the tournament's own log: started, removed (detail: the entry), result
-- (detail: the score or forfeit).
CREATE TABLE tournament_events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tournament_id text NOT NULL REFERENCES tournaments(id) ON DELETE CASCADE,
    actor_id text REFERENCES users(id) ON DELETE SET NULL,
    action text NOT NULL CHECK (action IN ('started', 'removed', 'result')),
    n smallint,
    detail text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX tournament_events_recent ON tournament_events(tournament_id, id DESC);

ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK(kind IN ('live','guild_application','guild_decision','guild_invite','squad_invite','sub_ending','hook_disabled','dm','light','mod_review','good_works','achievement','tier','season','guild_live','summary','tournament'));
ALTER TABLE notification_type_settings DROP CONSTRAINT notification_type_settings_kind_check;
ALTER TABLE notification_type_settings ADD CONSTRAINT notification_type_settings_kind_check
    CHECK (kind IN ('guild_application','guild_decision','guild_invite','squad_invite','dm','light','guild_live','tournament'));

ALTER TABLE reports DROP CONSTRAINT IF EXISTS reports_target_type_check;
ALTER TABLE reports ADD CONSTRAINT reports_target_type_check CHECK (target_type IN ('profile','wall_post','wall_reply','fan_art','setup_photo','chat_message','live_stream','emote','faction_post','guild','guild_emblem','vod','highlight','clip','beacon','dm_message','beacon_comment','wall_tile','light','outside_message','store_product','tournament'));
