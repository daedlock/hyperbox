-- One read window per connection replaces the month rows: the window says which time it covers,
-- so a fresh window can answer the page without a calendar read, and a stale one still answers
-- while the calendar cannot be reached.
DROP TABLE busy_cache;

CREATE TABLE busy_window (
  host_id TEXT NOT NULL,
  connection_id TEXT NOT NULL,
  start INTEGER NOT NULL,
  end INTEGER NOT NULL,
  blocks TEXT NOT NULL,
  at INTEGER NOT NULL,
  PRIMARY KEY (host_id, connection_id)
);
