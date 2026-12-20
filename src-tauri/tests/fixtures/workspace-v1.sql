-- Frozen before the document/project migration. Use real v1 constraints and FTS triggers.
PRAGMA foreign_keys=ON;
CREATE TABLE IF NOT EXISTS activity_log(id INTEGER PRIMARY KEY,deadline_id TEXT,action TEXT NOT NULL,actor TEXT NOT NULL,created_at TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS activity_by_deadline ON activity_log(deadline_id,id);
CREATE TABLE IF NOT EXISTS operation_receipts(id TEXT PRIMARY KEY,fingerprint TEXT NOT NULL,response TEXT NOT NULL,created_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS attachments(id TEXT PRIMARY KEY,size INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS projects(
    id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, color TEXT NOT NULL
);
INSERT OR IGNORE INTO projects VALUES('personal','Personal','#167768');
CREATE TABLE IF NOT EXISTS deadlines(
    id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    due_local TEXT NOT NULL, timezone TEXT NOT NULL, due_utc TEXT,
    status TEXT NOT NULL CHECK(status IN ('open','completed','archived','trashed')),
    priority TEXT NOT NULL CHECK(priority IN ('normal','high','low')),
    word_target INTEGER NOT NULL CHECK(word_target>=0), revision INTEGER NOT NULL,
    reminders TEXT NOT NULL, updated_at TEXT NOT NULL, trashed_at INTEGER
);
CREATE INDEX IF NOT EXISTS deadlines_by_due ON deadlines(status,due_local,id);
CREATE INDEX IF NOT EXISTS deadlines_calendar ON deadlines(due_local,id);
CREATE INDEX IF NOT EXISTS deadlines_by_project ON deadlines(project_id,status,due_local,id);
CREATE INDEX IF NOT EXISTS deadlines_purge ON deadlines(trashed_at) WHERE status='trashed';
CREATE TABLE IF NOT EXISTS deadline_history(
    deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL, project_id TEXT NOT NULL REFERENCES projects(id),
    snapshot TEXT NOT NULL, PRIMARY KEY(deadline_id,revision)
);
CREATE TABLE IF NOT EXISTS work_sessions(
    id TEXT PRIMARY KEY, deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
    start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL CHECK(end_ms>start_ms)
);
CREATE INDEX IF NOT EXISTS sessions_by_end ON work_sessions(end_ms,start_ms);
CREATE INDEX IF NOT EXISTS sessions_by_deadline ON work_sessions(deadline_id);
CREATE TABLE IF NOT EXISTS reminder_occurrences(
    id TEXT PRIMARY KEY, deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
    at_ms INTEGER NOT NULL, next_ms INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending', attempts INTEGER NOT NULL DEFAULT 0,
    UNIQUE(deadline_id,at_ms)
);
CREATE INDEX IF NOT EXISTS reminders_wakeup ON reminder_occurrences(next_ms) WHERE status='pending';
CREATE INDEX IF NOT EXISTS reminders_calendar ON reminder_occurrences(at_ms,id)
WHERE status IN ('pending','failed');
CREATE VIRTUAL TABLE IF NOT EXISTS deadline_search USING fts5(
    title,description,content='deadlines',content_rowid='rowid',tokenize='trigram'
);
CREATE TRIGGER IF NOT EXISTS deadline_insert AFTER INSERT ON deadlines BEGIN
    INSERT INTO deadline_search(rowid,title,description) VALUES(new.rowid,new.title,new.description);
END;
CREATE TRIGGER IF NOT EXISTS deadline_delete AFTER DELETE ON deadlines BEGIN
    INSERT INTO deadline_search(deadline_search,rowid,title,description)
    VALUES('delete',old.rowid,old.title,old.description);
END;
CREATE TRIGGER IF NOT EXISTS deadline_update AFTER UPDATE OF title,description ON deadlines
WHEN old.title<>new.title OR old.description<>new.description BEGIN
    INSERT INTO deadline_search(deadline_search,rowid,title,description)
    VALUES('delete',old.rowid,old.title,old.description);
    INSERT INTO deadline_search(rowid,title,description) VALUES(new.rowid,new.title,new.description);
END;
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY,
    deadline_id TEXT NOT NULL UNIQUE REFERENCES deadlines(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL, word_count INTEGER NOT NULL DEFAULT 0
);
-- Revisions contain an ordered list of immutable block version keys.
-- Unchanged blocks are shared between revisions, including their citations.
CREATE TABLE IF NOT EXISTS document_revisions (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL, updated_at TEXT NOT NULL, actor TEXT NOT NULL,
    word_count INTEGER NOT NULL, block_keys TEXT NOT NULL,
    PRIMARY KEY(document_id,revision)
);
CREATE TABLE IF NOT EXISTS document_blocks (
    version INTEGER PRIMARY KEY, document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    block_id TEXT NOT NULL, body TEXT NOT NULL, plain TEXT NOT NULL, word_count INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS blocks_document ON document_blocks(document_id,block_id);
CREATE VIRTUAL TABLE IF NOT EXISTS draft_fts USING fts5(plain);

CREATE TABLE IF NOT EXISTS research_notes (
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL,
    deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL, evidence_id TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS notes_deadline ON research_notes(deadline_id, updated_at DESC, seq DESC);
CREATE INDEX IF NOT EXISTS notes_recent ON research_notes(updated_at DESC, seq DESC);
CREATE VIRTUAL TABLE IF NOT EXISTS research_fts USING fts5(title, details);
-- Detached from note lifetime so citations survive deletion of a different
-- notebook. Purge only when both the source note and all citations are gone.
CREATE TABLE IF NOT EXISTS evidence_revisions (
    id TEXT PRIMARY KEY, note_id TEXT NOT NULL, snapshot TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS evidence_note ON evidence_revisions(note_id);
CREATE TABLE IF NOT EXISTS citations (
    block_version INTEGER NOT NULL REFERENCES document_blocks(version) ON DELETE CASCADE,
    evidence_id TEXT NOT NULL REFERENCES evidence_revisions(id),
    PRIMARY KEY(block_version, evidence_id)
);
CREATE INDEX IF NOT EXISTS referenced_evidence ON citations(evidence_id);
CREATE TRIGGER IF NOT EXISTS purge_note AFTER DELETE ON research_notes BEGIN
    DELETE FROM research_fts WHERE rowid = old.seq;
    DELETE FROM evidence_revisions WHERE note_id = old.id AND NOT EXISTS
        (SELECT 1 FROM citations WHERE evidence_id = evidence_revisions.id);
END;
CREATE TRIGGER IF NOT EXISTS purge_citation AFTER DELETE ON citations BEGIN
    DELETE FROM evidence_revisions WHERE id = old.evidence_id
        AND NOT EXISTS (SELECT 1 FROM citations WHERE evidence_id = old.evidence_id)
        AND NOT EXISTS (SELECT 1 FROM research_notes WHERE id = evidence_revisions.note_id);
END;
CREATE TRIGGER IF NOT EXISTS purge_block AFTER DELETE ON document_blocks BEGIN
    DELETE FROM draft_fts WHERE rowid = old.version;
END;
CREATE TABLE IF NOT EXISTS edit_suggestions (
    id TEXT PRIMARY KEY, deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL, block_id TEXT, mode TEXT NOT NULL,
    text TEXT NOT NULL, original TEXT NOT NULL, reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending', created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS suggestions_pending ON edit_suggestions(deadline_id,status,created_at);

-- Nonconsecutive keys detect accidental renumbering of history and FTS indexes.
INSERT INTO deadlines VALUES('report','Report','','personal','2099-11-20','UTC',NULL,
  'open','normal',2500,1,'[]','2024-01-01T10:00:00Z',NULL);
INSERT INTO documents VALUES('report','report',2,'2024-01-01T10:00:00Z',1);
INSERT INTO document_revisions VALUES
  ('report',1,'2024-01-01T09:00:00Z','system',0,'[9]'),
  ('report',2,'2024-01-01T10:00:00Z','user',1,'[17]');
INSERT INTO document_blocks VALUES
  (9,'report','block','{"type":"paragraph","attrs":{"id":"block"}}','',0),
  (17,'report','block','{"type":"paragraph","attrs":{"id":"block"},"content":[{"type":"text","text":"Orchid"},{"type":"citation","attrs":{"evidence_id":"original","label":"Botany"}}]}','Orchid',1);
INSERT INTO draft_fts(rowid,plain) VALUES(17,'Orchid');
INSERT INTO research_notes VALUES(23,'ref','report',2,'latest','2024-01-01T11:00:00Z');
INSERT INTO evidence_revisions VALUES
  ('original','ref','{"id":"ref","deadline_id":"report","revision":1,"actor":"user","updated_at":"2024-01-01T10:00:00Z","title":"Botany","quote":"First","evidence_id":"original"}'),
  ('latest','ref','{"id":"ref","deadline_id":"report","revision":2,"actor":"user","updated_at":"2024-01-01T11:00:00Z","title":"Botany","quote":"Updated","evidence_id":"latest"}');
INSERT INTO research_fts(rowid,title,details) VALUES(23,'Botany','Updated');
INSERT INTO citations VALUES(17,'original');
INSERT INTO edit_suggestions VALUES('edit','report',2,NULL,'append','Conclusion','','','pending','2024-01-01T11:30:00Z');
PRAGMA user_version=1;
