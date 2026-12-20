-- Incremental v2 schema and a saved formula cache. Apply after workspace-v1.sql.
CREATE TABLE sheets (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    deadline_id TEXT REFERENCES deadlines(id) ON DELETE SET NULL,
    revision INTEGER NOT NULL CHECK(revision > 0),
    updated_at TEXT NOT NULL,
    cells TEXT NOT NULL,
    widths TEXT NOT NULL
);
CREATE INDEX sheets_recent ON sheets(updated_at DESC, id);
CREATE INDEX sheets_by_deadline ON sheets(deadline_id, updated_at DESC, id);
CREATE TABLE sheet_values (
    sheet_id TEXT PRIMARY KEY REFERENCES sheets(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    results TEXT NOT NULL
);
CREATE TABLE sheet_suggestions (
    id TEXT PRIMARY KEY,
    sheet_id TEXT NOT NULL REFERENCES sheets(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    changes TEXT NOT NULL,
    originals TEXT NOT NULL,
    reason TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    UNIQUE(sheet_id, fingerprint)
);

INSERT INTO sheets VALUES('budget','Budget','report',3,'2024-01-01T10:30:00Z','{"B2":{"raw":"=7*9"}}','{}');
INSERT INTO sheet_values VALUES('budget',3,'{"B2":63}');
PRAGMA user_version=2;
