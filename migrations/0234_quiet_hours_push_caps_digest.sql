-- Quiet hours, push caps and the go-live email digest (docs/NOTIFICATIONS.md). Additive: the previous
-- release runs on this schema.
ALTER TABLE notification_settings
    -- NULL means the default: on for accounts under 18, off for everyone else.
    ADD COLUMN quiet boolean,
    ADD COLUMN quiet_start time NOT NULL DEFAULT '22:00',
    ADD COLUMN quiet_end time NOT NULL DEFAULT '08:00',
    ADD COLUMN digest boolean NOT NULL DEFAULT false,
    ADD COLUMN digest_hour smallint NOT NULL DEFAULT 18 CHECK (digest_hour BETWEEN 0 AND 23),
    -- The zone the person's browser or phone last reported.
    ADD COLUMN timezone text;

-- Pushes and optional emails waiting for quiet hours, a push cap or the digest. Each goes out in
-- one summary and is deleted in the same transaction, so none is sent twice.
CREATE TABLE held_alerts (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    medium text NOT NULL CHECK (medium IN ('push', 'email')),
    notification_id text REFERENCES notifications(id) ON DELETE CASCADE,
    broadcast_id text REFERENCES broadcasts(id) ON DELETE CASCADE,
    available_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((broadcast_id IS NULL) <> (notification_id IS NULL)),
    UNIQUE (user_id, medium, notification_id),
    UNIQUE (user_id, medium, broadcast_id)
);
CREATE INDEX held_alerts_due ON held_alerts (medium, available_at);
CREATE INDEX held_alerts_notification ON held_alerts (notification_id) WHERE notification_id IS NOT NULL;
CREATE INDEX held_alerts_broadcast ON held_alerts (broadcast_id) WHERE broadcast_id IS NOT NULL;

-- What was pushed to each person in the last day, once per alert however many devices they have.
CREATE TABLE alert_sends (
    user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    event text NOT NULL,
    sent_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, event)
);
CREATE INDEX alert_sends_old ON alert_sends (sent_at);

ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK(kind IN ('live','guild_application','guild_decision','guild_invite','squad_invite','sub_ending','hook_disabled','dm','light','mod_review','good_works','achievement','tier','season','guild_live','summary'));
