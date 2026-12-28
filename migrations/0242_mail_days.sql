-- How many emails the provider accepted each UTC day, so go-live email can stop before the plan's
-- daily limit and leave the rest for account email (jobs.rs).
CREATE TABLE mail_days (
  day date PRIMARY KEY DEFAULT current_date,
  sent integer NOT NULL CHECK (sent >= 0)
);
