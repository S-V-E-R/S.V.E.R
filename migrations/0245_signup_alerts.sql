-- Sign-up alerts (docs/NOTIFICATIONS.md "Staff alerts"): each staff admin turns them on for
-- themselves. NULL is off; otherwise sign-ups up to this time have been handled.
ALTER TABLE staff_roles ADD COLUMN signup_alerts_at timestamptz;
