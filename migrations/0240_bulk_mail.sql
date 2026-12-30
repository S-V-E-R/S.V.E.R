-- Go-live and digest emails wait behind account mail and go out up to 100 at a time (jobs.rs).
-- `batch` is set before a group is sent, so a retry sends the same group under the same
-- idempotency key and nobody gets the email twice.
ALTER TABLE mail_jobs ADD COLUMN bulk boolean NOT NULL DEFAULT false, ADD COLUMN batch text;
CREATE INDEX mail_jobs_bulk ON mail_jobs(batch,available_at) WHERE bulk;
