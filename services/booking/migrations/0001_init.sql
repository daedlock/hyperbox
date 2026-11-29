-- Booking service schema. Times are UTC milliseconds; JSON columns hold model.ts shapes.

CREATE TABLE hosts (
  id TEXT PRIMARY KEY,
  slug TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  email TEXT NOT NULL,
  timezone TEXT NOT NULL,
  welcome TEXT NOT NULL DEFAULT '',
  avatar_url TEXT,
  brand_color TEXT,
  notify_email INTEGER NOT NULL DEFAULT 1,
  locale TEXT NOT NULL DEFAULT 'en',
  api_key_hash TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL
);
CREATE INDEX hosts_email ON hosts (lower(email));

-- secret: the AES-GCM envelope of the credential (crypto.ts), sealed with the host's key.
CREATE TABLE connections (
  host_id TEXT NOT NULL,
  id TEXT NOT NULL,
  kind TEXT NOT NULL,
  account TEXT NOT NULL,
  secret TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'ok',
  error TEXT,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (host_id, id)
);

CREATE TABLE calendars (
  host_id TEXT NOT NULL,
  connection_id TEXT NOT NULL,
  remote_id TEXT NOT NULL,
  name TEXT NOT NULL,
  check_busy INTEGER NOT NULL,
  target INTEGER NOT NULL,
  PRIMARY KEY (host_id, connection_id, remote_id)
);

CREATE TABLE schedules (
  host_id TEXT NOT NULL,
  id TEXT NOT NULL,
  name TEXT NOT NULL,
  timezone TEXT NOT NULL,
  weekly TEXT NOT NULL,
  overrides TEXT NOT NULL,
  PRIMARY KEY (host_id, id)
);

-- Deleted event types stay (deleted = 1) so their bookings keep a title and rules.
CREATE TABLE event_types (
  host_id TEXT NOT NULL,
  id TEXT NOT NULL,
  slug TEXT NOT NULL,
  title TEXT NOT NULL,
  description TEXT NOT NULL,
  secret INTEGER NOT NULL,
  active INTEGER NOT NULL,
  kind TEXT NOT NULL,
  config TEXT NOT NULL,
  position INTEGER NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (host_id, id)
);
CREATE UNIQUE INDEX event_types_slug ON event_types (host_id, slug) WHERE deleted = 0;

CREATE TABLE single_use (
  token TEXT PRIMARY KEY,
  host_id TEXT NOT NULL,
  event_type_id TEXT NOT NULL,
  used_at INTEGER,
  booking_id TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX single_use_host ON single_use (host_id);

-- event_ref: where the calendar event lives ({ connectionId, calendarId, eventId }); null while
-- pending. Seats of one group time share one event, so they share one event_ref.
CREATE TABLE bookings (
  id TEXT PRIMARY KEY,
  token TEXT NOT NULL UNIQUE,
  host_id TEXT NOT NULL,
  event_type_id TEXT NOT NULL,
  start INTEGER NOT NULL,
  end INTEGER NOT NULL,
  status TEXT NOT NULL,
  name TEXT NOT NULL,
  email TEXT NOT NULL,
  guests TEXT NOT NULL,
  answers TEXT NOT NULL,
  timezone TEXT NOT NULL,
  location TEXT,
  place TEXT NOT NULL DEFAULT '',
  no_show INTEGER NOT NULL DEFAULT 0,
  host_note TEXT NOT NULL DEFAULT '',
  cancel_reason TEXT NOT NULL DEFAULT '',
  canceled_by TEXT,
  rescheduled_from TEXT,
  created_at INTEGER NOT NULL,
  event_ref TEXT
);
CREATE INDEX bookings_host_start ON bookings (host_id, start);
CREATE INDEX bookings_slot ON bookings (host_id, event_type_id, start);

-- Work for the cron: notices, reminders, follow-ups, webhook deliveries, calendar retries.
-- done_at is set when a job is claimed, so a retried cron never sends twice.
CREATE TABLE jobs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  host_id TEXT NOT NULL,
  booking_id TEXT,
  kind TEXT NOT NULL,
  tag TEXT NOT NULL,
  run_at INTEGER NOT NULL,
  payload TEXT NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  done_at INTEGER,
  last_error TEXT
);
CREATE INDEX jobs_due ON jobs (run_at) WHERE done_at IS NULL;
CREATE INDEX jobs_booking ON jobs (booking_id);
CREATE INDEX jobs_host ON jobs (host_id);

CREATE TABLE changes (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  host_id TEXT NOT NULL,
  type TEXT NOT NULL,
  booking_id TEXT,
  at INTEGER NOT NULL
);
CREATE INDEX changes_host ON changes (host_id, seq);

CREATE TABLE webhooks (
  host_id TEXT NOT NULL,
  id TEXT NOT NULL,
  url TEXT NOT NULL,
  events TEXT NOT NULL,
  secret TEXT NOT NULL,
  PRIMARY KEY (host_id, id)
);

CREATE TABLE recovery (
  email TEXT PRIMARY KEY,
  host_id TEXT NOT NULL,
  code_hash TEXT NOT NULL,
  expires_at INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE rate_limits (
  key TEXT PRIMARY KEY,
  count INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);

-- The last good busy blocks per connection and UTC month ("2026-11"): the page keeps showing
-- times from them while a calendar cannot be reached.
CREATE TABLE busy_cache (
  host_id TEXT NOT NULL,
  connection_id TEXT NOT NULL,
  month TEXT NOT NULL,
  blocks TEXT NOT NULL,
  at INTEGER NOT NULL,
  PRIMARY KEY (host_id, connection_id, month)
);

-- Dev only (ENV=dev): emails land here instead of being sent.
CREATE TABLE outbox (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  to_addr TEXT NOT NULL,
  from_name TEXT NOT NULL,
  reply_to TEXT,
  subject TEXT NOT NULL,
  text TEXT NOT NULL,
  html TEXT NOT NULL,
  attachments TEXT NOT NULL
);
