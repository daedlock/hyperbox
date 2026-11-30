-- The mail guard (src/email/guard.ts): a log of each mail for the daily caps, stopped hosts, and
-- addresses that never get mail again. Addresses are stored only as SHA-256 of the lowercase address.

-- One row for each mail the guard sent or held back; no body, no plain address. The cron deletes
-- rows after 30 days. dedupe: one mail for each action, so a second job for it sends nothing.
CREATE TABLE mail_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  host_id TEXT NOT NULL,
  booking_id TEXT,
  template TEXT NOT NULL,
  side TEXT NOT NULL,
  to_hash TEXT NOT NULL,
  result TEXT NOT NULL,
  provider_id TEXT,
  dedupe TEXT
);
CREATE INDEX mail_log_host ON mail_log (host_id, at);
CREATE INDEX mail_log_to ON mail_log (to_hash, at);
CREATE UNIQUE INDEX mail_log_dedupe ON mail_log (dedupe) WHERE dedupe IS NOT NULL;
CREATE INDEX mail_log_provider ON mail_log (provider_id) WHERE provider_id IS NOT NULL;

-- Set when the host's mail stops (a complaint, too many bounces). The owner lifts it by hand.
ALTER TABLE hosts ADD COLUMN mail_suspended_at INTEGER;
ALTER TABLE hosts ADD COLUMN mail_suspended_reason TEXT;

-- Addresses that bounced or reported spam: no host sends to them again.
CREATE TABLE suppressed (
  to_hash TEXT PRIMARY KEY,
  at INTEGER NOT NULL,
  reason TEXT NOT NULL
);
