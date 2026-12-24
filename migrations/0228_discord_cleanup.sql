-- What the bot still has to delete on Discord itself, retried for about a month
-- (docs/DISCORD_BOT.md "Deleting a member's data"): roles, nickname, ticket threads, transcripts and
-- go-live posts of a member whose data was erased, and short notes that shouldn't stay in a channel.
CREATE TABLE discord_cleanup (
    id bigserial PRIMARY KEY,
    -- The Discord API path to DELETE. With a ticket_id it is the transcripts channel instead, to be
    -- searched for that ticket's transcripts, posted from ticket_opened to ticket_closed.
    path text NOT NULL,
    -- With this, path is the member and nothing is deleted: the nickname is cleared if it's still this.
    nick text,
    ticket_id bigint,
    ticket_opened timestamptz,
    ticket_closed timestamptz,
    tries integer NOT NULL DEFAULT 0,
    available_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- A transcripts row without its date would read as "delete this channel".
    CHECK ((ticket_id IS NULL) = (ticket_opened IS NULL)),
    CHECK (nick IS NULL OR ticket_id IS NULL)
);
CREATE INDEX discord_cleanup_due ON discord_cleanup(available_at);

-- A newcomer's file that was only removed: posting it again never counts as a duplicate.
ALTER TABLE discord_messages ADD COLUMN newcomer_file boolean NOT NULL DEFAULT false;
