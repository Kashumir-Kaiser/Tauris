-- Replace the v3/v4 views in existing workspaces and in staged backups.
DROP VIEW IF EXISTS graph;
DROP VIEW IF EXISTS derived_links;
DROP VIEW IF EXISTS file_links;
DROP VIEW IF EXISTS project_catalog;
DROP VIEW IF EXISTS catalog;

CREATE VIEW catalog(kind,id,title,updated_at,revision,status,deadline_id,due_local,format) AS
 SELECT 'entity',id,name,updated_at,revision,NULL,NULL,NULL,kind FROM active_entities
 UNION ALL SELECT 'deadline',id,title,updated_at,revision,status,id,due_local,NULL FROM deadlines WHERE status!='trashed'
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
CREATE VIEW file_links(from_kind,from_id,to_kind,to_id,label,locator,manual) AS
 SELECT 'deadline',deadline_id,'document',id,'Draft','',0 FROM documents WHERE deadline_id IS NOT NULL
 UNION ALL SELECT 'deadline',deadline_id,'sheet',id,'Spreadsheet','',0 FROM sheets WHERE deadline_id IS NOT NULL
 UNION ALL SELECT 'document',document_id,'note',id,'Research','',0 FROM research_notes WHERE document_id IS NOT NULL
 UNION ALL SELECT 'issue',id,kind,file_id,'Highlights',coalesce(range,''),0 FROM issues
 UNION ALL SELECT 'document',b.document_id,'note',e.note_id,'Cites','',0 FROM citations c
    JOIN document_blocks b ON c.block_version=b.version JOIN draft_fts f ON f.rowid=b.version
    JOIN evidence_revisions e ON e.id=c.evidence_id
 UNION ALL SELECT 'document',b.document_id,l.kind,l.target_id,'References',l.locator,0 FROM document_links l
    JOIN document_blocks b ON l.block_version=b.version JOIN draft_fts f ON f.rowid=b.version
    WHERE l.kind!='entity' OR EXISTS(SELECT 1 FROM active_entities e WHERE e.id=l.target_id)
 UNION ALL SELECT 'document',b.document_id,'sheet',l.sheet_id,'Embeds',l.range,0 FROM figure_links l
    JOIN document_blocks b ON l.version=b.version JOIN draft_fts f ON f.rowid=b.version;

CREATE VIEW derived_links AS SELECT * FROM file_links
 UNION ALL SELECT kind,item_id,'entity',entity_id,'Tagged','',0 FROM entity_tags t
    WHERE NOT EXISTS(SELECT 1 FROM entity_trash x WHERE x.entity_id=t.entity_id)
 UNION ALL SELECT kind,item_id,'entity',entity_id,'Mentions','',0 FROM entity_mentions m WHERE entity_id IS NOT NULL
    AND NOT EXISTS(SELECT 1 FROM entity_trash x WHERE x.entity_id=m.entity_id);

CREATE VIEW active_item_links AS SELECT * FROM item_links l
 WHERE (from_kind!='entity' OR NOT EXISTS(SELECT 1 FROM entity_trash t WHERE t.entity_id=l.from_id))
 AND (to_kind!='entity' OR NOT EXISTS(SELECT 1 FROM entity_trash t WHERE t.entity_id=l.to_id));
CREATE VIEW graph AS SELECT from_kind,from_id,to_kind,to_id,label,locator,1 AS manual FROM active_item_links
 UNION ALL SELECT * FROM derived_links;

-- Put the membership index first. A request for one project must not
-- materialize every item (or every full-text record) in the workspace.
CREATE VIEW project_catalog(project_id,kind,id,title,updated_at,revision,status,deadline_id,due_local,format,x,y,pinned,label,group_name,inherited) AS
 SELECT p.project_id,p.kind,p.item_id,e.name,e.updated_at,e.revision,NULL,NULL,NULL,e.kind,p.x,p.y,p.pinned,p.label,p.group_name,p.inherited
 FROM project_items p CROSS JOIN active_entities e ON p.kind='entity' AND e.id=p.item_id
 UNION ALL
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
