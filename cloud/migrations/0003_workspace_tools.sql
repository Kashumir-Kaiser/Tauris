-- No file or note bodies in the snapshot. Temporary write arguments are
-- removed on acknowledgement, including on a desktop conflict.
CREATE TABLE entities (
  id TEXT PRIMARY KEY,
  metadata TEXT NOT NULL
);
ALTER TABLE operations ADD COLUMN extended INTEGER NOT NULL DEFAULT 0;
ALTER TABLE operations ADD COLUMN group_id TEXT;
CREATE INDEX operation_group ON operations(group_id,seq) WHERE group_id IS NOT NULL;
CREATE TABLE entity_snapshot (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  synced_at TEXT NOT NULL
);
