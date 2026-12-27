-- One private deployment per workspace. Never store local DB dumps, descriptions or file data.
CREATE TABLE workspace (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  workspace_id TEXT NOT NULL,
  last_sync TEXT NOT NULL
);
CREATE TABLE deadlines (
  id TEXT PRIMARY KEY,
  metadata TEXT NOT NULL
);
CREATE TABLE operations (
  seq INTEGER PRIMARY KEY,
  operation_id TEXT NOT NULL UNIQUE,
  action TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  args TEXT,
  status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'applied', 'conflict')),
  queued_at TEXT NOT NULL,
  finished_at TEXT,
  result_id TEXT
);
CREATE INDEX next_operations ON operations(seq) WHERE status = 'pending';
