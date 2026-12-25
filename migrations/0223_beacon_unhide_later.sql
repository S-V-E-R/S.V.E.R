-- A Beacon can be hidden for more than one reason at once (a Take It Down request, a copyright
-- removal, a match with removed media). Set when one ends that would have brought it back while
-- another still keeps it hidden, so the last one to end does.
ALTER TABLE beacons ADD COLUMN unhide_later boolean NOT NULL DEFAULT false;
