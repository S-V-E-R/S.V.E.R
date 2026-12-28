-- Stripe's event bodies can hold a buyer's or creator's name, email, billing address and last
-- digits, and nothing ever read them back. Keep only what stops an event being processed twice:
-- its ID, type, times and last error. What people paid stays in checkout_sessions, the invoice
-- tables and the ledger; Stripe keeps the originals.
-- The column stays, nullable, so the previous release can still write to it.
ALTER TABLE stripe_events ALTER COLUMN payload DROP NOT NULL;
UPDATE stripe_events SET payload = NULL;
