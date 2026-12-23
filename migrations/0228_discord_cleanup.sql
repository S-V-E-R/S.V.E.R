-- What the bot still has to delete on Discord itself, retried until Discord does it
-- (docs/DISCORD_BOT.md "Deleting a member's data"): roles, ticket threads, transcripts and go-live
-- posts of a member whose data was erased, and short notes that shouldn't stay in a channel.
CREATE TABLE discord_cleanup (
    id bigserial PRIMARY KEY,
    -- The Discord API path to DELETE. With a ticket_id it is the transcripts channel instead, to be
    -- searched for that ticket's transcripts, posted from ticket_opened to ticket_closed.
    path text NOT NULL,
    ticket_id bigint,
    ticket_opened timestamptz,
    ticket_closed timestamptz,
    tries integer NOT NULL DEFAULT 0,
    available_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX discord_cleanup_due ON discord_cleanup(available_at);
