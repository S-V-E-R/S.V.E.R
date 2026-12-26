-- The daily staff summary runs once a day (staff_push::daily), recorded beside the other
-- once-per-period runs. The previous release never writes this kind.
ALTER TABLE support_runs DROP CONSTRAINT support_runs_kind_check;
ALTER TABLE support_runs ADD CONSTRAINT support_runs_kind_check CHECK (kind IN ('tiers', 'payday', 'staff_summary'));
