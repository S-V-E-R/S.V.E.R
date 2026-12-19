-- Staff go-live alerts: a staff push job can carry its own message. NULL keeps the urgent-removal alert.
ALTER TABLE staff_push_jobs ADD COLUMN payload jsonb;
