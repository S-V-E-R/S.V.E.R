-- Paid promotion (docs/CHANNEL_ADDITIONS.md "Paid promotion"): the channel's switch, and each
-- broadcast labeled at any point (copied from stream_settings at start, raised when switched on
-- live or by staff). Its VOD, highlights, clips and Beacons inherit it, as 0178 does for Mature.
ALTER TABLE stream_settings ADD COLUMN paid_promotion boolean NOT NULL DEFAULT false;
ALTER TABLE broadcasts ADD COLUMN paid_promotion boolean NOT NULL DEFAULT false;
ALTER TABLE videos ADD COLUMN paid_promotion boolean NOT NULL DEFAULT false;
ALTER TABLE beacons ADD COLUMN paid_promotion boolean NOT NULL DEFAULT false;

-- videos and beacons both carry broadcast_id, so one function serves both.
CREATE FUNCTION inherits_paid_promotion() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.paid_promotion := EXISTS(SELECT 1 FROM broadcasts WHERE id=NEW.broadcast_id AND paid_promotion);
    RETURN NEW;
END $$;
CREATE TRIGGER videos_inherit_paid_promotion BEFORE INSERT ON videos
    FOR EACH ROW WHEN (NEW.broadcast_id IS NOT NULL AND NOT NEW.paid_promotion)
    EXECUTE FUNCTION inherits_paid_promotion();
CREATE TRIGGER beacons_inherit_paid_promotion BEFORE INSERT ON beacons
    FOR EACH ROW WHEN (NEW.broadcast_id IS NOT NULL AND NOT NEW.paid_promotion)
    EXECUTE FUNCTION inherits_paid_promotion();

CREATE FUNCTION broadcast_labels_paid_promotion() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE videos SET paid_promotion=true,revision=revision+1 WHERE broadcast_id=NEW.id AND NOT paid_promotion;
    UPDATE beacons SET paid_promotion=true WHERE broadcast_id=NEW.id AND NOT paid_promotion;
    RETURN NULL;
END $$;
CREATE TRIGGER broadcasts_label_paid_promotion AFTER UPDATE OF paid_promotion ON broadcasts
    FOR EACH ROW WHEN (NEW.paid_promotion AND NOT OLD.paid_promotion)
    EXECUTE FUNCTION broadcast_labels_paid_promotion();
-- No backfill: every existing row is false.
