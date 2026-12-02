-- Two-sided ownership transfer (docs/GUILDS.md "Ownership transfer"). entity_kind is generic so org
-- channels and agencies can reuse it later.
CREATE TABLE ownership_transfers (
    id text PRIMARY KEY,
    entity_kind text NOT NULL CHECK (entity_kind IN ('guild','org_channel','agency')),
    entity_id text NOT NULL,
    from_owner_id text REFERENCES users(id) ON DELETE SET NULL,
    to_user_id text REFERENCES users(id) ON DELETE SET NULL,
    status text NOT NULL DEFAULT 'PROPOSED'
        CHECK (status IN ('PROPOSED','ACCEPTED','COMPLETED','DECLINED','CANCELLED','EXPIRED','FROZEN','FAILED_CHECKS')),
    old_owner_stays boolean NOT NULL DEFAULT true,
    keep_verified boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL DEFAULT now() + interval '7 days',
    accepted_at timestamptz,
    completes_at timestamptz,
    reminded_at timestamptz,
    frozen_at timestamptz,
    ended_at timestamptz
);
-- One open transfer per entity.
CREATE UNIQUE INDEX ownership_transfer_open ON ownership_transfers (entity_kind, entity_id)
    WHERE status IN ('PROPOSED','ACCEPTED','FROZEN');
CREATE INDEX ownership_transfers_entity ON ownership_transfers (entity_kind, entity_id, created_at DESC);

-- Every state change, with who did it and which checks passed. No FK on actor_id: an append-only
-- row can't be SET NULL when an account is erased (same as moderation_actions.actor_id).
CREATE TABLE ownership_transfer_events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    transfer_id text NOT NULL REFERENCES ownership_transfers(id),
    actor_id text,
    status text NOT NULL,
    checks jsonb NOT NULL DEFAULT '{}',
    note text NOT NULL DEFAULT '' CHECK (char_length(note) <= 500),
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ownership_transfer_events_transfer ON ownership_transfer_events (transfer_id, id);
CREATE TRIGGER ownership_transfer_events_append_only BEFORE UPDATE OR DELETE ON ownership_transfer_events
    FOR EACH ROW EXECUTE FUNCTION audit_append_only();
CREATE TRIGGER ownership_transfer_events_no_truncate BEFORE TRUNCATE ON ownership_transfer_events
    FOR EACH STATEMENT EXECUTE FUNCTION audit_append_only();

CREATE TABLE entity_owner_history (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    entity_kind text NOT NULL CHECK (entity_kind IN ('guild','org_channel','agency')),
    entity_id text NOT NULL,
    owner_id text REFERENCES users(id) ON DELETE SET NULL,
    reason text NOT NULL CHECK (reason IN ('created','transfer','succession','staff')),
    from_at timestamptz NOT NULL DEFAULT now(),
    to_at timestamptz
);
CREATE UNIQUE INDEX entity_owner_current ON entity_owner_history (entity_kind, entity_id) WHERE to_at IS NULL;
CREATE INDEX entity_owner_history_entity ON entity_owner_history (entity_kind, entity_id, from_at DESC);
-- Current leaders, dated from their latest recorded leadership event (guild_events.subject_id).
INSERT INTO entity_owner_history (entity_kind, entity_id, owner_id, reason, from_at)
SELECT 'guild', g.id, g.leader_id, 'created',
       coalesce((SELECT max(e.created_at) FROM guild_events e WHERE e.guild_id = g.id AND e.subject_id = g.leader_id
                 AND e.action IN ('created','transfer','leadership_passed')), g.created_at)
FROM guilds g WHERE g.leader_id IS NOT NULL AND g.status <> 'REMOVED';

-- Designated successor: an officer the leader names, who must accept.
ALTER TABLE guilds ADD COLUMN designated_successor_id text REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE guilds ADD COLUMN designated_successor_accepted_at timestamptz;

-- Transfer notices are required (site + email): guild_transfer has no notification_type_settings row.
-- FULL list for the orgs round (same text as 0186, 0191, 0195).
ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK (kind IN ('live','guild_application','guild_decision','guild_invite','squad_invite','sub_ending','hook_disabled','dm','light','mod_review','good_works','achievement','tier','guild_live','guild_transfer','org_offer','agency_offer','agency_client'));
