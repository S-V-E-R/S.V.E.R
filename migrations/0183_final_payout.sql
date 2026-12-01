-- A deleted account's earnings are paid in full before it is erased: one last run, with no Early
-- Pay limit and no fee.
ALTER TABLE payout_runs DROP CONSTRAINT payout_runs_kind_check;
ALTER TABLE payout_runs ADD CONSTRAINT payout_runs_kind_check
    CHECK (kind IN ('payday', 'early_standard', 'early_instant', 'final'));
-- When the "your earnings are waiting" notice was last queued (at most once every 7 days).
ALTER TABLE users ADD COLUMN erasure_payout_notice_at timestamptz;
