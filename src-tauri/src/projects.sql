-- Project membership and layout are independent of an item's lifetime.
CREATE TABLE project_items(
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL, item_id TEXT NOT NULL, x REAL, y REAL,
    pinned INTEGER NOT NULL DEFAULT 0, label TEXT, group_name TEXT,
    inherited INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(project_id,kind,item_id)
) WITHOUT ROWID;
CREATE INDEX item_projects ON project_items(kind,item_id);
CREATE TABLE item_links(
    from_kind TEXT NOT NULL,from_id TEXT NOT NULL,to_kind TEXT NOT NULL,to_id TEXT NOT NULL,
    label TEXT NOT NULL,locator TEXT NOT NULL DEFAULT '',
    PRIMARY KEY(from_kind,from_id,to_kind,to_id,locator)
) WITHOUT ROWID;
CREATE INDEX backlinks ON item_links(to_kind,to_id);
CREATE TABLE figure_links(
    version INTEGER PRIMARY KEY REFERENCES document_blocks(version) ON DELETE CASCADE,
    sheet_id TEXT NOT NULL, range TEXT NOT NULL
);
CREATE INDEX figures_by_sheet ON figure_links(sheet_id);
CREATE TRIGGER figure_relationship AFTER INSERT ON document_blocks
WHEN instr(new.body,'"figure"') AND json_extract(new.body,'$.type')='figure'
 AND json_extract(new.body,'$.attrs.sheet_id') IS NOT NULL BEGIN
    INSERT INTO figure_links VALUES(new.version,json_extract(new.body,'$.attrs.sheet_id'),json_extract(new.body,'$.attrs.range'));
END;
INSERT INTO figure_links SELECT version,json_extract(body,'$.attrs.sheet_id'),json_extract(body,'$.attrs.range')
    FROM document_blocks WHERE json_extract(body,'$.type')='figure' AND json_extract(body,'$.attrs.sheet_id') IS NOT NULL;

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

-- Only current blocks contribute edges. Revision history remains intact.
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

-- Put the membership index first. A request for one project must not
-- materialize every item (or every full-text record) in the workspace.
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

-- Detach a shared draft before the deadline's FK cascade. Prefer a project
-- already holding part of its notebook when there are multiple destinations.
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
