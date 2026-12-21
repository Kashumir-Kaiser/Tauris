-- Names and aliases are mutable. References always use the stable UUID.
CREATE TABLE entities(
    id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL,
    symbol TEXT, exchange TEXT, aliases TEXT NOT NULL,
    identity_key TEXT NOT NULL UNIQUE, revision INTEGER NOT NULL, updated_at TEXT NOT NULL,
    inferred INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX entities_recent ON entities(updated_at DESC,id);
CREATE TABLE entity_aliases(
    alias TEXT NOT NULL, head TEXT NOT NULL,
    entity_id TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    PRIMARY KEY(alias,entity_id)
) WITHOUT ROWID;
CREATE INDEX entity_alias_heads ON entity_aliases(head,alias,entity_id);
CREATE INDEX aliases_for_entity ON entity_aliases(entity_id);

-- Unlike an ordinary labeled link, a tag can coexist with any manual link.
CREATE TABLE entity_tags(
    kind TEXT NOT NULL, item_id TEXT NOT NULL, entity_id TEXT NOT NULL REFERENCES entities(id),
    PRIMARY KEY(kind,item_id,entity_id)
) WITHOUT ROWID;
CREATE INDEX entities_tagged ON entity_tags(entity_id,kind,item_id);

-- Preserve unresolved markers, so adding/renaming a ticker only needs to
-- revisit matching tokens. Never index a whole book on a symbol change.
CREATE TABLE entity_mentions(
    kind TEXT NOT NULL, item_id TEXT NOT NULL, part TEXT NOT NULL,
    token TEXT NOT NULL, head TEXT NOT NULL,
    locator TEXT NOT NULL, snippet TEXT NOT NULL,
    entity_id TEXT REFERENCES entities(id),
    PRIMARY KEY(kind,item_id,part,token)
) WITHOUT ROWID;
CREATE INDEX entity_markers ON entity_mentions(head,token);
CREATE INDEX entities_mentioned ON entity_mentions(entity_id,kind,item_id) WHERE entity_id IS NOT NULL;
CREATE TABLE entity_backfill(
    collection TEXT PRIMARY KEY, cursor INTEGER NOT NULL, last_row INTEGER NOT NULL
);

-- Only the small subset of new blocks containing markers needs processing
-- after a save. Draft history and proposals must not contribute backlinks.
CREATE TABLE entity_changed_blocks(
    version INTEGER PRIMARY KEY REFERENCES document_blocks(version) ON DELETE CASCADE
);
CREATE TRIGGER mark_entity_block AFTER INSERT ON document_blocks
WHEN instr(new.plain,'$') OR instr(new.plain,'@') BEGIN
    INSERT INTO entity_changed_blocks VALUES(new.version);
END;
CREATE TRIGGER clean_page_mentions AFTER DELETE ON source_pages BEGIN
    DELETE FROM entity_mentions WHERE kind='source' AND item_id=old.id AND part=cast(old.page AS TEXT);
END;

-- For entity pages, keep the origin and the source location of each
-- reference. The graph has just one edge per relationship type.
CREATE VIEW entity_references(entity_id,kind,item_id,origin,locator,snippet) AS
    SELECT entity_id,kind,item_id,'manual','','' FROM entity_tags
    UNION ALL SELECT entity_id,kind,item_id,'mention',locator,snippet
        FROM entity_mentions WHERE entity_id IS NOT NULL
    UNION ALL SELECT l.target_id,'document',b.document_id,'inline',b.block_id,''
        FROM document_links l JOIN document_blocks b ON b.version=l.block_version
        JOIN draft_fts f ON f.rowid=b.version WHERE l.kind='entity'
    UNION ALL SELECT t.entity_id,'deadline',n.deadline_id,'research','',''
        FROM entity_tags t JOIN research_notes n ON n.id=t.item_id WHERE t.kind='note' AND n.deadline_id IS NOT NULL
    UNION ALL SELECT m.entity_id,'deadline',n.deadline_id,'research','',''
        FROM entity_mentions m JOIN research_notes n ON n.id=m.item_id
        WHERE m.kind='note' AND m.entity_id IS NOT NULL AND n.deadline_id IS NOT NULL
    UNION ALL SELECT to_id,from_kind,from_id,'link','','' FROM item_links WHERE to_kind='entity'
    UNION ALL SELECT from_id,to_kind,to_id,'link',locator,'' FROM item_links WHERE from_kind='entity';
