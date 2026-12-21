-- Created by Tauris 0.2.0 (79d151f). Preserve the old schema independently of future migrations.
BEGIN;
CREATE TABLE activity_log(id INTEGER PRIMARY KEY,deadline_id TEXT,action TEXT NOT NULL,actor TEXT NOT NULL,created_at TEXT NOT NULL);
INSERT INTO activity_log VALUES(1,'65b0db9f-ed60-489f-9fcb-7567ef8c8f08','create_deadline','user','2026-12-20T23:57:23.716011619+00:00');
INSERT INTO activity_log VALUES(2,'65b0db9f-ed60-489f-9fcb-7567ef8c8f08','save_research_note','user','2026-12-20T23:57:23.729140489+00:00');
INSERT INTO activity_log VALUES(3,'65b0db9f-ed60-489f-9fcb-7567ef8c8f08','save_document','user','2026-12-20T23:57:23.733631393+00:00');
CREATE TABLE operation_receipts(id TEXT PRIMARY KEY,fingerprint TEXT NOT NULL,response TEXT NOT NULL,created_at TEXT NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE attachments(id TEXT PRIMARY KEY,size INTEGER NOT NULL);
CREATE TABLE projects(
            id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, color TEXT NOT NULL
        );
INSERT INTO projects VALUES('personal','Personal','#167768');
CREATE TABLE deadlines(
            id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL,
            project_id TEXT NOT NULL REFERENCES projects(id),
            due_local TEXT NOT NULL, timezone TEXT NOT NULL, due_utc TEXT,
            status TEXT NOT NULL CHECK(status IN ('open','completed','archived','trashed')),
            priority TEXT NOT NULL CHECK(priority IN ('normal','high','low')),
            word_target INTEGER NOT NULL CHECK(word_target>=0), revision INTEGER NOT NULL,
            reminders TEXT NOT NULL, updated_at TEXT NOT NULL, trashed_at INTEGER
        );
INSERT INTO deadlines VALUES('65b0db9f-ed60-489f-9fcb-7567ef8c8f08','Results $ACME','','personal','2099-03-03','UTC',NULL,'open','normal',0,1,'[{"before_minutes":1440},{"before_minutes":0}]','2026-12-20T23:57:23.716Z',NULL);
CREATE TABLE deadline_history(
            deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, project_id TEXT NOT NULL REFERENCES projects(id),
            snapshot TEXT NOT NULL, PRIMARY KEY(deadline_id,revision)
        );
CREATE TABLE work_sessions(
            id TEXT PRIMARY KEY, deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
            start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL CHECK(end_ms>start_ms)
        );
CREATE TABLE reminder_occurrences(
            id TEXT PRIMARY KEY, deadline_id TEXT NOT NULL REFERENCES deadlines(id) ON DELETE CASCADE,
            at_ms INTEGER NOT NULL, next_ms INTEGER NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending', attempts INTEGER NOT NULL DEFAULT 0,
            UNIQUE(deadline_id,at_ms)
        );
INSERT INTO reminder_occurrences VALUES('ae84e8f6-7cf4-44f9-aad9-a23a445e5d2a','65b0db9f-ed60-489f-9fcb-7567ef8c8f08',4076125200000,4076125200000,'pending',0);
INSERT INTO reminder_occurrences VALUES('d6514f47-b360-40ac-8f1e-1d3c78f3a063','65b0db9f-ed60-489f-9fcb-7567ef8c8f08',4076211600000,4076211600000,'pending',0);
CREATE VIRTUAL TABLE deadline_search USING fts5(
            title,description,content='deadlines',content_rowid='rowid',tokenize='trigram'
        );
INSERT INTO deadline_search(rowid,title,description) VALUES(1,'Results $ACME','');
CREATE TABLE documents (
            id TEXT PRIMARY KEY,
            deadline_id TEXT UNIQUE REFERENCES deadlines(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL, word_count INTEGER NOT NULL DEFAULT 0,
            title TEXT NOT NULL, project_id TEXT REFERENCES projects(id),
            word_target INTEGER NOT NULL DEFAULT 0 CHECK(word_target >= 0)
        );
INSERT INTO documents VALUES('65b0db9f-ed60-489f-9fcb-7567ef8c8f08','65b0db9f-ed60-489f-9fcb-7567ef8c8f08',2,'2026-12-20T23:57:23.734296Z',2,'Results $ACME','personal',0);
CREATE TABLE document_revisions (
            document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, updated_at TEXT NOT NULL, actor TEXT NOT NULL,
            word_count INTEGER NOT NULL, block_keys TEXT NOT NULL,
            PRIMARY KEY(document_id,revision)
        );
INSERT INTO document_revisions VALUES('65b0db9f-ed60-489f-9fcb-7567ef8c8f08',1,'2026-12-20T23:57:23.721094Z','system',0,'[1]');
INSERT INTO document_revisions VALUES('65b0db9f-ed60-489f-9fcb-7567ef8c8f08',2,'2026-12-20T23:57:23.734296Z','user',2,'[2]');
CREATE TABLE document_blocks (
            version INTEGER PRIMARY KEY, document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            block_id TEXT NOT NULL, body TEXT NOT NULL, plain TEXT NOT NULL, word_count INTEGER NOT NULL
        );
INSERT INTO document_blocks VALUES(1,'65b0db9f-ed60-489f-9fcb-7567ef8c8f08','65cfc31c-8f91-4c32-a76d-7ad1b3fae754','{"attrs":{"id":"65cfc31c-8f91-4c32-a76d-7ad1b3fae754"},"type":"paragraph"}','',0);
INSERT INTO document_blocks VALUES(2,'65b0db9f-ed60-489f-9fcb-7567ef8c8f08','intro','{"attrs":{"id":"intro"},"content":[{"text":"$ACME revenue","type":"text"}],"type":"paragraph"}','$ACME revenue',2);
CREATE VIRTUAL TABLE draft_fts USING fts5(plain);
INSERT INTO draft_fts(rowid,plain) VALUES(2,'$ACME revenue');
CREATE TABLE research_notes (
            seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL,
            deadline_id TEXT REFERENCES deadlines(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, evidence_id TEXT NOT NULL, updated_at TEXT NOT NULL,
            document_id TEXT REFERENCES documents(id) ON DELETE CASCADE,
            project_id TEXT REFERENCES projects(id)
        );
INSERT INTO research_notes VALUES(1,'de6e396d-87d2-481f-a5d3-a3b4820d2da4','65b0db9f-ed60-489f-9fcb-7567ef8c8f08',1,'5a74ca2f-0945-440a-8ff5-fdfe3f8084ab','2026-12-20T23:57:23.729172Z','65b0db9f-ed60-489f-9fcb-7567ef8c8f08','personal');
CREATE TABLE document_links (
            block_version INTEGER NOT NULL REFERENCES document_blocks(version) ON DELETE CASCADE,
            kind TEXT NOT NULL, target_id TEXT NOT NULL, locator TEXT NOT NULL DEFAULT '',
            PRIMARY KEY(block_version,kind,target_id,locator)
        );
CREATE VIRTUAL TABLE research_fts USING fts5(title, details);
INSERT INTO research_fts(rowid,title,details) VALUES(1,'Annual report','




@Rates and margins

 macro');
CREATE TABLE evidence_revisions (
            id TEXT PRIMARY KEY, note_id TEXT NOT NULL, snapshot TEXT NOT NULL
        );
INSERT INTO evidence_revisions VALUES('5a74ca2f-0945-440a-8ff5-fdfe3f8084ab','de6e396d-87d2-481f-a5d3-a3b4820d2da4','{"actor":"user","attachment":null,"author":"","body":"@Rates and margins","created_at":"2026-12-20T23:57:23.729172Z","created_by":"user","deadline_id":"65b0db9f-ed60-489f-9fcb-7567ef8c8f08","document_id":"65b0db9f-ed60-489f-9fcb-7567ef8c8f08","evidence_id":"5a74ca2f-0945-440a-8ff5-fdfe3f8084ab","id":"de6e396d-87d2-481f-a5d3-a3b4820d2da4","locator":"","project_id":"personal","published":"","quote":"","revision":1,"summary":"","tags":["macro"],"title":"Annual report","updated_at":"2026-12-20T23:57:23.729172Z","url":""}');
CREATE TABLE citations (
            block_version INTEGER NOT NULL REFERENCES document_blocks(version) ON DELETE CASCADE,
            evidence_id TEXT NOT NULL REFERENCES evidence_revisions(id),
            PRIMARY KEY(block_version, evidence_id)
        );
CREATE TABLE edit_suggestions (
            id TEXT PRIMARY KEY, document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, block_id TEXT, mode TEXT NOT NULL,
            text TEXT NOT NULL, original TEXT NOT NULL, reason TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending', created_at TEXT NOT NULL,
            issue_id TEXT, start INTEGER, end INTEGER
        );
CREATE TABLE sheets (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            deadline_id TEXT REFERENCES deadlines(id) ON DELETE SET NULL,
            revision INTEGER NOT NULL CHECK(revision > 0),
            updated_at TEXT NOT NULL,
            cells TEXT NOT NULL,
            widths TEXT NOT NULL
        );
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
            fingerprint TEXT NOT NULL, issue_id TEXT REFERENCES issues(id) ON DELETE SET NULL,
            UNIQUE(sheet_id, fingerprint)
        );
CREATE TABLE sources(
            id TEXT PRIMARY KEY, title TEXT NOT NULL, name TEXT NOT NULL,
            format TEXT NOT NULL, size INTEGER NOT NULL,
            attachment_id TEXT UNIQUE REFERENCES attachments(id),
            url TEXT UNIQUE, status TEXT NOT NULL, error TEXT NOT NULL DEFAULT '',
            page_count INTEGER NOT NULL DEFAULT 0, updated_at TEXT NOT NULL,
            text_bytes INTEGER NOT NULL DEFAULT 0 CHECK(text_bytes BETWEEN 0 AND 134217728),
            CHECK((attachment_id IS NULL) != (url IS NULL))
        );
CREATE TABLE source_pages(
            seq INTEGER PRIMARY KEY,id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
            page INTEGER NOT NULL,locator TEXT NOT NULL,text TEXT NOT NULL,UNIQUE(id,page)
        );
CREATE VIRTUAL TABLE source_fts USING fts5(text,content='source_pages',content_rowid='seq');
CREATE TABLE issues(
            id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('document','sheet')),
            file_id TEXT NOT NULL, file_revision INTEGER NOT NULL,
            body TEXT NOT NULL, actor TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 1,
            status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','in_review','resolved')),
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            segments TEXT NOT NULL, range TEXT, original TEXT NOT NULL
        );
CREATE TABLE issue_replies(
            id TEXT PRIMARY KEY, issue_id TEXT NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
            body TEXT NOT NULL, actor TEXT NOT NULL, created_at TEXT NOT NULL
        );
CREATE TABLE project_items(
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL, item_id TEXT NOT NULL, x REAL, y REAL,
    pinned INTEGER NOT NULL DEFAULT 0, label TEXT, group_name TEXT,
    inherited INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(project_id,kind,item_id)
) WITHOUT ROWID;
INSERT INTO project_items VALUES('personal','deadline','65b0db9f-ed60-489f-9fcb-7567ef8c8f08',NULL,NULL,0,NULL,NULL,1);
INSERT INTO project_items VALUES('personal','document','65b0db9f-ed60-489f-9fcb-7567ef8c8f08',NULL,NULL,0,NULL,NULL,1);
INSERT INTO project_items VALUES('personal','note','de6e396d-87d2-481f-a5d3-a3b4820d2da4',NULL,NULL,0,NULL,NULL,1);
CREATE TABLE item_links(
    from_kind TEXT NOT NULL,from_id TEXT NOT NULL,to_kind TEXT NOT NULL,to_id TEXT NOT NULL,
    label TEXT NOT NULL,locator TEXT NOT NULL DEFAULT '',
    PRIMARY KEY(from_kind,from_id,to_kind,to_id,locator)
) WITHOUT ROWID;
CREATE TABLE figure_links(
    version INTEGER PRIMARY KEY REFERENCES document_blocks(version) ON DELETE CASCADE,
    sheet_id TEXT NOT NULL, range TEXT NOT NULL
);
CREATE INDEX activity_by_deadline ON activity_log(deadline_id,id);
CREATE INDEX deadlines_by_due ON deadlines(status,due_local,id);
CREATE INDEX deadlines_calendar ON deadlines(due_local,id);
CREATE INDEX deadlines_by_project ON deadlines(project_id,status,due_local,id);
CREATE INDEX deadlines_purge ON deadlines(trashed_at) WHERE status='trashed';
CREATE INDEX sessions_by_end ON work_sessions(end_ms,start_ms);
CREATE INDEX sessions_by_deadline ON work_sessions(deadline_id);
CREATE INDEX reminders_wakeup ON reminder_occurrences(next_ms) WHERE status='pending';
CREATE INDEX reminders_calendar ON reminder_occurrences(at_ms,id)
        WHERE status IN ('pending','failed');
CREATE TRIGGER deadline_insert AFTER INSERT ON deadlines BEGIN
            INSERT INTO deadline_search(rowid,title,description) VALUES(new.rowid,new.title,new.description);
        END;
CREATE TRIGGER deadline_delete AFTER DELETE ON deadlines BEGIN
            INSERT INTO deadline_search(deadline_search,rowid,title,description)
            VALUES('delete',old.rowid,old.title,old.description);
        END;
CREATE TRIGGER deadline_update AFTER UPDATE OF title,description ON deadlines
        WHEN old.title<>new.title OR old.description<>new.description BEGIN
            INSERT INTO deadline_search(deadline_search,rowid,title,description)
            VALUES('delete',old.rowid,old.title,old.description);
            INSERT INTO deadline_search(rowid,title,description) VALUES(new.rowid,new.title,new.description);
        END;
CREATE INDEX standalone_documents ON documents(updated_at DESC,title)
            WHERE deadline_id IS NULL;
CREATE INDEX blocks_document ON document_blocks(document_id,block_id);
CREATE INDEX notes_document ON research_notes(document_id,updated_at DESC, seq DESC);
CREATE INDEX notes_project ON research_notes(project_id,updated_at DESC, seq DESC);
CREATE TRIGGER sync_deadline_document
        AFTER UPDATE OF title,project_id,word_target ON deadlines BEGIN
            UPDATE documents SET title=new.title,project_id=new.project_id,word_target=new.word_target
            WHERE deadline_id=new.id;
            UPDATE research_notes SET project_id=new.project_id
            WHERE deadline_id=new.id AND project_id=old.project_id AND old.project_id!=new.project_id;
        END;
CREATE INDEX linked_items ON document_links(kind,target_id);
CREATE INDEX notes_deadline ON research_notes(deadline_id, updated_at DESC, seq DESC);
CREATE INDEX notes_recent ON research_notes(updated_at DESC, seq DESC);
CREATE INDEX evidence_note ON evidence_revisions(note_id);
CREATE INDEX referenced_evidence ON citations(evidence_id);
CREATE TRIGGER purge_note AFTER DELETE ON research_notes BEGIN
            DELETE FROM research_fts WHERE rowid = old.seq;
            DELETE FROM evidence_revisions WHERE note_id = old.id AND NOT EXISTS
                (SELECT 1 FROM citations WHERE evidence_id = evidence_revisions.id);
        END;
CREATE TRIGGER purge_citation AFTER DELETE ON citations BEGIN
            DELETE FROM evidence_revisions WHERE id = old.evidence_id
                AND NOT EXISTS (SELECT 1 FROM citations WHERE evidence_id = old.evidence_id)
                AND NOT EXISTS (SELECT 1 FROM research_notes WHERE id = evidence_revisions.note_id);
        END;
CREATE TRIGGER purge_block AFTER DELETE ON document_blocks BEGIN
            DELETE FROM draft_fts WHERE rowid = old.version;
        END;
CREATE INDEX suggestions_pending ON edit_suggestions(document_id,status,created_at);
CREATE INDEX suggestions_issue ON edit_suggestions(issue_id) WHERE issue_id IS NOT NULL;
CREATE INDEX sheets_recent ON sheets(updated_at DESC, id);
CREATE INDEX sheets_by_deadline ON sheets(deadline_id, updated_at DESC, id);
CREATE INDEX sources_recent ON sources(updated_at DESC,id);
CREATE INDEX sources_status ON sources(status,updated_at DESC,id);
CREATE TRIGGER source_page_added AFTER INSERT ON source_pages BEGIN
            INSERT INTO source_fts(rowid,text) VALUES(new.seq,new.text);
            UPDATE sources SET page_count=page_count+1,text_bytes=text_bytes+length(cast(new.text AS BLOB)) WHERE id=new.id;
        END;
CREATE TRIGGER source_page_removed AFTER DELETE ON source_pages BEGIN
            INSERT INTO source_fts(source_fts,rowid,text) VALUES('delete',old.seq,old.text);
            UPDATE sources SET page_count=page_count-1,text_bytes=text_bytes-length(cast(old.text AS BLOB)) WHERE id=old.id;
        END;
CREATE TRIGGER source_page_changed AFTER UPDATE ON source_pages BEGIN
            INSERT INTO source_fts(source_fts,rowid,text) VALUES('delete',old.seq,old.text);
            INSERT INTO source_fts(rowid,text) VALUES(new.seq,new.text);
            UPDATE sources SET text_bytes=text_bytes+length(cast(new.text AS BLOB))-length(cast(old.text AS BLOB)) WHERE id=new.id;
        END;
CREATE INDEX issue_file ON issues(kind,file_id,updated_at DESC,id);
CREATE INDEX issue_recency ON issues(updated_at DESC,id);
CREATE INDEX issue_status ON issues(status,updated_at DESC,id);
CREATE INDEX issue_thread ON issue_replies(issue_id,created_at,id);
CREATE TRIGGER document_issue_cleanup AFTER DELETE ON documents BEGIN
            DELETE FROM issues WHERE kind='document' AND file_id=old.id;
        END;
CREATE TRIGGER sheet_issue_cleanup AFTER DELETE ON sheets BEGIN
            DELETE FROM issues WHERE kind='sheet' AND file_id=old.id;
        END;
CREATE TRIGGER unlink_suggestion_issue AFTER DELETE ON issues BEGIN
            UPDATE edit_suggestions SET issue_id=NULL WHERE issue_id=old.id;
        END;
CREATE INDEX sheet_suggestion_issue ON sheet_suggestions(issue_id) WHERE issue_id IS NOT NULL;
CREATE INDEX item_projects ON project_items(kind,item_id);
CREATE INDEX backlinks ON item_links(to_kind,to_id);
CREATE INDEX figures_by_sheet ON figure_links(sheet_id);
CREATE TRIGGER figure_relationship AFTER INSERT ON document_blocks
WHEN instr(new.body,'"figure"') AND json_extract(new.body,'$.type')='figure'
 AND json_extract(new.body,'$.attrs.sheet_id') IS NOT NULL BEGIN
    INSERT INTO figure_links VALUES(new.version,json_extract(new.body,'$.attrs.sheet_id'),json_extract(new.body,'$.attrs.range'));
END;
CREATE VIEW catalog(kind,id,title,updated_at,revision,status,deadline_id,due_local,format) AS
 SELECT 'deadline',id,title,updated_at,revision,status,id,due_local,NULL FROM deadlines WHERE status!='trashed'
 UNION ALL
 SELECT 'document',d.id,d.title,d.updated_at,d.revision,NULL,d.deadline_id,NULL,NULL
    FROM documents d LEFT JOIN deadlines t ON d.deadline_id=t.id WHERE t.status IS NOT 'trashed'
 UNION ALL
 SELECT 'sheet',s.id,s.title,s.updated_at,s.revision,NULL,s.deadline_id,NULL,NULL FROM sheets s
 UNION ALL
 SELECT 'source',s.id,s.title,s.updated_at,NULL,s.status,NULL,NULL,s.format FROM sources s
 UNION ALL
 SELECT 'note',n.id,f.title,n.updated_at,n.revision,NULL,n.deadline_id,NULL,NULL FROM research_notes n
    JOIN research_fts f ON f.rowid=n.seq LEFT JOIN deadlines t ON n.deadline_id=t.id WHERE t.status IS NOT 'trashed'
 UNION ALL
 SELECT 'issue',i.id,substr(i.body,1,140),i.updated_at,i.revision,i.status,d.deadline_id,NULL,NULL FROM issues i
    LEFT JOIN documents d ON i.kind='document' AND i.file_id=d.id LEFT JOIN deadlines t ON d.deadline_id=t.id WHERE t.status IS NOT 'trashed';
CREATE VIEW derived_links(from_kind,from_id,to_kind,to_id,label,locator,manual) AS
 SELECT 'deadline',deadline_id,'document',id,'Draft','',0 FROM documents WHERE deadline_id IS NOT NULL
 UNION ALL SELECT 'deadline',deadline_id,'sheet',id,'Spreadsheet','',0 FROM sheets WHERE deadline_id IS NOT NULL
 UNION ALL SELECT 'document',document_id,'note',id,'Research','',0 FROM research_notes WHERE document_id IS NOT NULL
 UNION ALL SELECT 'issue',id,kind,file_id,'Highlights',coalesce(range,''),0 FROM issues
 UNION ALL SELECT 'document',b.document_id,'note',e.note_id,'Cites','',0 FROM citations c
    JOIN document_blocks b ON c.block_version=b.version JOIN draft_fts f ON f.rowid=b.version
    JOIN evidence_revisions e ON e.id=c.evidence_id
 UNION ALL SELECT 'document',b.document_id,l.kind,l.target_id,'References',l.locator,0 FROM document_links l
    JOIN document_blocks b ON l.block_version=b.version JOIN draft_fts f ON f.rowid=b.version
 UNION ALL SELECT 'document',b.document_id,'sheet',l.sheet_id,'Embeds',l.range,0 FROM figure_links l
    JOIN document_blocks b ON l.version=b.version JOIN draft_fts f ON f.rowid=b.version;
CREATE VIEW graph AS SELECT from_kind,from_id,to_kind,to_id,label,locator,1 AS manual FROM item_links UNION ALL SELECT * FROM derived_links;
CREATE VIEW project_catalog(project_id,kind,id,title,updated_at,revision,status,deadline_id,due_local,format,x,y,pinned,label,group_name,inherited) AS
 SELECT p.project_id,p.kind,p.item_id,d.title,d.updated_at,d.revision,d.status,d.id,d.due_local,NULL,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN deadlines d ON p.kind='deadline' AND d.id=p.item_id WHERE d.status!='trashed'
 UNION ALL
 SELECT p.project_id,p.kind,p.item_id,d.title,d.updated_at,d.revision,NULL,d.deadline_id,NULL,NULL,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN documents d ON p.kind='document' AND d.id=p.item_id LEFT JOIN deadlines t ON t.id=d.deadline_id WHERE t.status IS NOT 'trashed'
 UNION ALL
 SELECT p.project_id,p.kind,p.item_id,s.title,s.updated_at,s.revision,NULL,s.deadline_id,NULL,NULL,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN sheets s ON p.kind='sheet' AND s.id=p.item_id
 UNION ALL
 SELECT p.project_id,p.kind,p.item_id,s.title,s.updated_at,NULL,s.status,NULL,NULL,s.format,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN sources s ON p.kind='source' AND s.id=p.item_id
 UNION ALL
 SELECT p.project_id,p.kind,p.item_id,f.title,n.updated_at,n.revision,NULL,n.deadline_id,NULL,NULL,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN research_notes n ON p.kind='note' AND n.id=p.item_id CROSS JOIN research_fts f ON f.rowid=n.seq LEFT JOIN deadlines t ON n.deadline_id=t.id WHERE t.status IS NOT 'trashed'
 UNION ALL
 SELECT p.project_id,p.kind,p.item_id,substr(i.body,1,140),i.updated_at,i.revision,i.status,d.deadline_id,NULL,NULL,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN issues i ON p.kind='issue' AND i.id=p.item_id LEFT JOIN documents d ON i.kind='document' AND i.file_id=d.id LEFT JOIN deadlines t ON t.id=d.deadline_id WHERE t.status IS NOT 'trashed';
CREATE TRIGGER register_sheet AFTER INSERT ON sheets WHEN new.deadline_id IS NOT NULL BEGIN
    INSERT INTO project_items(project_id,kind,item_id,inherited) SELECT project_id,'sheet',new.id,1 FROM deadlines WHERE id=new.deadline_id
    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
END;
CREATE TRIGGER move_sheet AFTER UPDATE OF deadline_id ON sheets WHEN new.deadline_id IS NOT old.deadline_id BEGIN
    DELETE FROM project_items WHERE kind='sheet' AND item_id=new.id AND inherited;
    INSERT INTO project_items(project_id,kind,item_id,inherited) SELECT project_id,'sheet',new.id,1 FROM deadlines WHERE id=new.deadline_id
    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
END;
CREATE TRIGGER move_deadline_sheets AFTER UPDATE OF project_id ON deadlines WHEN new.project_id!=old.project_id BEGIN
    DELETE FROM project_items WHERE project_id=old.project_id AND inherited AND kind='sheet' AND item_id IN (SELECT id FROM sheets WHERE deadline_id=new.id);
    INSERT INTO project_items(project_id,kind,item_id,inherited) SELECT new.project_id,'sheet',id,1 FROM sheets WHERE deadline_id=new.id
    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
END;
CREATE TRIGGER register_issue AFTER INSERT ON issues BEGIN
    INSERT OR IGNORE INTO project_items(project_id,kind,item_id,inherited) SELECT project_id,'issue',new.id,1 FROM project_items WHERE kind=new.kind AND item_id=new.file_id;
END;
CREATE TRIGGER share_issues AFTER INSERT ON project_items WHEN new.kind IN ('document','sheet') BEGIN
    INSERT OR IGNORE INTO project_items(project_id,kind,item_id,inherited) SELECT new.project_id,'issue',id,1 FROM issues WHERE kind=new.kind AND file_id=new.item_id;
END;
CREATE TRIGGER unshare_issues AFTER DELETE ON project_items WHEN old.kind IN ('document','sheet') BEGIN
    DELETE FROM project_items WHERE project_id=old.project_id AND kind='issue' AND inherited AND item_id IN (SELECT id FROM issues WHERE kind=old.kind AND file_id=old.item_id);
END;
CREATE TRIGGER retain_shared_draft BEFORE DELETE ON deadlines BEGIN
    UPDATE documents SET deadline_id=NULL,project_id=(
        SELECT p.project_id FROM project_items p
        WHERE p.kind='document' AND p.item_id=documents.id AND p.project_id!=old.project_id
        ORDER BY EXISTS(
            SELECT 1 FROM research_notes n JOIN project_items m ON m.kind='note' AND m.item_id=n.id
            WHERE n.deadline_id=old.id AND m.project_id=p.project_id
        ) DESC,p.project_id LIMIT 1
    ) WHERE deadline_id=old.id AND EXISTS(
        SELECT 1 FROM project_items WHERE kind='document' AND item_id=documents.id AND project_id!=old.project_id
    );

    -- Every note stays attached to the surviving draft, including notes that
    -- were never shared separately. Keep any other explicit home project.
    UPDATE research_notes SET deadline_id=NULL,project_id=CASE
        WHEN project_id IS NULL OR project_id=old.project_id THEN
            (SELECT project_id FROM documents WHERE id=research_notes.document_id)
        ELSE project_id END
    WHERE deadline_id=old.id AND EXISTS(
        SELECT 1 FROM documents WHERE id=research_notes.document_id AND deadline_id IS NULL
    );

    -- A note shared independently can outlive a draft that expires.
    UPDATE research_notes SET deadline_id=NULL,document_id=NULL,project_id=(
        SELECT project_id FROM project_items
        WHERE kind='note' AND item_id=research_notes.id AND project_id!=old.project_id
        ORDER BY inherited DESC,project_id LIMIT 1
    ) WHERE deadline_id=old.id AND EXISTS(
        SELECT 1 FROM project_items WHERE kind='note' AND item_id=research_notes.id AND project_id!=old.project_id
    );
END;
CREATE TRIGGER clean_document_links AFTER DELETE ON documents BEGIN
          DELETE FROM project_items WHERE kind='document' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='document' AND from_id=old.id) OR (to_kind='document' AND to_id=old.id);
          END;
CREATE TRIGGER register_document AFTER INSERT ON documents WHEN new.project_id IS NOT NULL BEGIN
                INSERT OR IGNORE INTO project_items(project_id,kind,item_id,inherited) VALUES(new.project_id,'document',new.id,1);
            END;
CREATE TRIGGER move_document AFTER UPDATE OF project_id ON documents WHEN new.project_id IS NOT old.project_id BEGIN
                DELETE FROM project_items WHERE project_id=old.project_id AND kind='document' AND item_id=old.id AND inherited;
                INSERT INTO project_items(project_id,kind,item_id,inherited)
                    SELECT new.project_id,'document',new.id,1 WHERE new.project_id IS NOT NULL
                    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
            END;
CREATE TRIGGER clean_deadline_links AFTER DELETE ON deadlines BEGIN
          DELETE FROM project_items WHERE kind='deadline' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='deadline' AND from_id=old.id) OR (to_kind='deadline' AND to_id=old.id);
          END;
CREATE TRIGGER register_deadline AFTER INSERT ON deadlines WHEN new.project_id IS NOT NULL BEGIN
                INSERT OR IGNORE INTO project_items(project_id,kind,item_id,inherited) VALUES(new.project_id,'deadline',new.id,1);
            END;
CREATE TRIGGER move_deadline AFTER UPDATE OF project_id ON deadlines WHEN new.project_id IS NOT old.project_id BEGIN
                DELETE FROM project_items WHERE project_id=old.project_id AND kind='deadline' AND item_id=old.id AND inherited;
                INSERT INTO project_items(project_id,kind,item_id,inherited)
                    SELECT new.project_id,'deadline',new.id,1 WHERE new.project_id IS NOT NULL
                    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
            END;
CREATE TRIGGER clean_sheet_links AFTER DELETE ON sheets BEGIN
          DELETE FROM project_items WHERE kind='sheet' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='sheet' AND from_id=old.id) OR (to_kind='sheet' AND to_id=old.id);
          END;
CREATE TRIGGER clean_note_links AFTER DELETE ON research_notes BEGIN
          DELETE FROM project_items WHERE kind='note' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='note' AND from_id=old.id) OR (to_kind='note' AND to_id=old.id);
          END;
CREATE TRIGGER register_note AFTER INSERT ON research_notes WHEN new.project_id IS NOT NULL BEGIN
                INSERT OR IGNORE INTO project_items(project_id,kind,item_id,inherited) VALUES(new.project_id,'note',new.id,1);
            END;
CREATE TRIGGER move_note AFTER UPDATE OF project_id ON research_notes WHEN new.project_id IS NOT old.project_id BEGIN
                DELETE FROM project_items WHERE project_id=old.project_id AND kind='note' AND item_id=old.id AND inherited;
                INSERT INTO project_items(project_id,kind,item_id,inherited)
                    SELECT new.project_id,'note',new.id,1 WHERE new.project_id IS NOT NULL
                    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
            END;
CREATE TRIGGER clean_source_links AFTER DELETE ON sources BEGIN
          DELETE FROM project_items WHERE kind='source' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='source' AND from_id=old.id) OR (to_kind='source' AND to_id=old.id);
          END;
CREATE TRIGGER clean_issue_links AFTER DELETE ON issues BEGIN
          DELETE FROM project_items WHERE kind='issue' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='issue' AND from_id=old.id) OR (to_kind='issue' AND to_id=old.id);
          END;
PRAGMA user_version=3;
COMMIT;
