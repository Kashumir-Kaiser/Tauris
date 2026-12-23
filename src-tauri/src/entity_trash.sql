-- Keep layout, tags, aliases and link metadata intact during the undo window.
-- Each table has a primary key so recovery can replay individual changes.
CREATE TABLE entity_trash(
    entity_id TEXT PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
    trashed_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX entity_trash_expiry ON entity_trash(trashed_at DESC,entity_id);
CREATE VIEW active_entities AS SELECT e.* FROM entities e
    WHERE NOT EXISTS(SELECT 1 FROM entity_trash t WHERE t.entity_id=e.id);

-- After purge keep only normalized marker keys, never a link to a purged ID.
CREATE TABLE entity_suppressions(
    alias TEXT PRIMARY KEY, head TEXT NOT NULL, ticker INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX suppressed_heads ON entity_suppressions(head);
