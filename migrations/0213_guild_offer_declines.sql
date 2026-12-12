-- A member who declines a leadership offer can't be offered it again for 7 days.
ALTER TABLE guild_members ADD COLUMN offer_declined_at timestamptz;
