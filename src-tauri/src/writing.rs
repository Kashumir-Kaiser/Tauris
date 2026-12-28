//! Immutable document blocks, research snapshots, and reviewable assistant edits.
//! The store supplies one transaction per call, including all index updates.
use anyhow::{anyhow, bail, ensure, Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS documents (
            id TEXT PRIMARY KEY,
            deadline_id TEXT UNIQUE REFERENCES deadlines(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL, word_count INTEGER NOT NULL DEFAULT 0,
            title TEXT NOT NULL, project_id TEXT REFERENCES projects(id),
            word_target INTEGER NOT NULL DEFAULT 0 CHECK(word_target >= 0)
        );
        CREATE INDEX IF NOT EXISTS standalone_documents ON documents(updated_at DESC,title)
            WHERE deadline_id IS NULL;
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
            deadline_id TEXT REFERENCES deadlines(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, evidence_id TEXT NOT NULL, updated_at TEXT NOT NULL,
            document_id TEXT REFERENCES documents(id) ON DELETE CASCADE,
            project_id TEXT REFERENCES projects(id)
        );
        CREATE INDEX IF NOT EXISTS notes_document ON research_notes(document_id,updated_at DESC, seq DESC);
        CREATE INDEX IF NOT EXISTS notes_project ON research_notes(project_id,updated_at DESC, seq DESC);
        CREATE TRIGGER IF NOT EXISTS sync_deadline_document
        AFTER UPDATE OF title,project_id,word_target ON deadlines BEGIN
            UPDATE documents SET title=new.title,project_id=new.project_id,word_target=new.word_target
            WHERE deadline_id=new.id;
            UPDATE research_notes SET project_id=new.project_id
            WHERE deadline_id=new.id AND project_id=old.project_id AND old.project_id!=new.project_id;
        END;
        CREATE TABLE IF NOT EXISTS document_links (
            block_version INTEGER NOT NULL REFERENCES document_blocks(version) ON DELETE CASCADE,
            kind TEXT NOT NULL, target_id TEXT NOT NULL, locator TEXT NOT NULL DEFAULT '',
            PRIMARY KEY(block_version,kind,target_id,locator)
        );
        CREATE INDEX IF NOT EXISTS linked_items ON document_links(kind,target_id);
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
            id TEXT PRIMARY KEY, document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, block_id TEXT, mode TEXT NOT NULL,
            text TEXT NOT NULL, original TEXT NOT NULL, reason TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending', created_at TEXT NOT NULL,
            issue_id TEXT, start INTEGER, end INTEGER
        );
        CREATE INDEX IF NOT EXISTS suggestions_pending ON edit_suggestions(document_id,status,created_at);
        CREATE INDEX IF NOT EXISTS suggestions_issue ON edit_suggestions(issue_id) WHERE issue_id IS NOT NULL;
        "#,
    )?;
    Ok(())
}

/// The caller owns the schema transaction. Rebuild the FK chain with foreign
/// keys enabled. Keeping block versions and note rowids preserves both FTS
/// indexes and all references in old revisions, even when rowids have gaps.
pub fn migrate_v3(db: &Connection) -> Result<()> {
    if db
        .prepare("SELECT 1 FROM pragma_table_info('documents') WHERE name='title'")?
        .exists([])?
    {
        return Ok(());
    }
    db.execute_batch(
        "DROP TRIGGER IF EXISTS purge_note;
         DROP TRIGGER IF EXISTS purge_citation;
         DROP TRIGGER IF EXISTS purge_block;
         DROP INDEX IF EXISTS blocks_document;
         DROP INDEX IF EXISTS notes_deadline;
         DROP INDEX IF EXISTS notes_recent;
         DROP INDEX IF EXISTS referenced_evidence;
         DROP INDEX IF EXISTS suggestions_pending;
         ALTER TABLE documents RENAME TO v2_documents;
         ALTER TABLE document_revisions RENAME TO v2_document_revisions;
         ALTER TABLE document_blocks RENAME TO v2_document_blocks;
         ALTER TABLE citations RENAME TO v2_citations;
         ALTER TABLE research_notes RENAME TO v2_research_notes;
         ALTER TABLE edit_suggestions RENAME TO v2_edit_suggestions;",
    )?;
    init(db)?;
    db.execute_batch(
        "INSERT INTO documents(id,deadline_id,revision,updated_at,word_count,title,project_id,word_target)
         SELECT v.id,v.deadline_id,v.revision,v.updated_at,v.word_count,d.title,d.project_id,d.word_target
         FROM v2_documents v LEFT JOIN deadlines d ON d.id=v.deadline_id;
         INSERT INTO document_revisions SELECT * FROM v2_document_revisions;
         INSERT INTO document_blocks SELECT * FROM v2_document_blocks;
         INSERT INTO citations SELECT * FROM v2_citations;
         INSERT INTO research_notes(seq,id,deadline_id,revision,evidence_id,updated_at,document_id,project_id)
         SELECT n.seq,n.id,n.deadline_id,n.revision,n.evidence_id,n.updated_at,d.id,d.project_id
         FROM v2_research_notes n LEFT JOIN documents d ON d.deadline_id=n.deadline_id;
         INSERT INTO edit_suggestions(id,document_id,revision,block_id,mode,text,original,reason,status,created_at)
         SELECT s.id,d.id,s.revision,s.block_id,s.mode,s.text,s.original,s.reason,s.status,s.created_at
         FROM v2_edit_suggestions s LEFT JOIN documents d ON d.deadline_id=s.deadline_id;
         DROP TABLE v2_citations;
         DROP TABLE v2_document_blocks;
         DROP TABLE v2_document_revisions;
         DROP TABLE v2_documents;
         DROP TABLE v2_research_notes;
         DROP TABLE v2_edit_suggestions;"
    )?;
    Ok(())
}

fn uid() -> String {
    Uuid::new_v4().to_string()
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn required<'a>(args: &'a Value, field: &str) -> Result<&'a str> {
    args[field]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| anyhow!("{field} is required"))
}

fn requested_revision(args: &Value) -> Result<i64> {
    args["revision"].as_i64().context("revision is required")
}

fn check_revision(db: &Connection, id: &str, expected: i64) -> Result<()> {
    let current: i64 = db
        .query_row("SELECT revision FROM documents WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .context("Document not found")?;
    ensure!(current == expected, "Revision conflict. Expected {expected}, current revision is {current}. Reload before editing.");
    Ok(())
}

fn page(args: &Value) -> (i64, i64) {
    (
        args["limit"].as_i64().unwrap_or(100).clamp(1, 500),
        args["offset"].as_i64().unwrap_or(0).max(0),
    )
}

/// Pass literal word prefixes to FTS without interpreting user-supplied operators.
fn terms(query: &str) -> String {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .take(20)
        .map(|s| format!("\"{s}\"*"))
        .collect::<Vec<_>>()
        .join(" AND ")
}

pub fn create(db: &Connection, deadline_id: &str) -> Result<()> {
    db.execute(
        "INSERT INTO documents(id,deadline_id,updated_at,title,project_id,word_target)
         SELECT id,id,?2,title,project_id,word_target FROM deadlines WHERE id=?1",
        params![deadline_id, now()],
    )?;
    initialize_draft(db, deadline_id)
}

fn initialize_draft(db: &Connection, id: &str) -> Result<()> {
    save_document(
        db,
        id,
        &json!({
            "revision":0, "content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":uid()}}]}
        }),
        "system",
    )?;
    Ok(())
}

// The original client sends the document UUID under deadline_id.
fn document_id(args: &Value) -> Result<Option<&str>> {
    let id = args["document_id"].as_str();
    let legacy = args["deadline_id"].as_str();
    if let (Some(a), Some(b)) = (id, legacy) {
        ensure!(a == b, "Document and deadline do not match");
    }
    Ok(id.or(legacy))
}

fn create_document(db: &Connection, args: &Value) -> Result<Value> {
    let id = uid();
    let title = required(args, "title")?.trim();
    ensure!(title.chars().count() <= 500, "Use a shorter document title");
    let target = match args.get("word_target") {
        None | Some(Value::Null) => 0,
        Some(value) => value
            .as_i64()
            .filter(|n| *n >= 0)
            .context("Use a nonnegative integer word goal")?,
    };
    db.execute(
        "INSERT INTO documents(id,title,project_id,word_target,updated_at) VALUES(?,?,?,?,?)",
        params![id, title, args["project_id"].as_str(), target, now()],
    )?;
    if args["content"].is_null() {
        initialize_draft(db, &id)?;
    } else {
        save_document(
            db,
            &id,
            &json!({"revision":0,"content":args["content"]}),
            "user",
        )?;
    }
    get_document(db, &id)
}

fn get_document(db: &Connection, id: &str) -> Result<Value> {
    db.prepare_cached(
        "SELECT d.title,d.deadline_id,d.project_id,d.revision,d.word_count,d.word_target,d.updated_at
         FROM documents d LEFT JOIN deadlines t ON d.deadline_id=t.id
         WHERE d.id=? AND t.status IS NOT 'trashed'"
    )?.query_row([id],|r|Ok(json!({
        "id":id,"document_id":id,"title":r.get::<_,String>(0)?,
        "deadline_id":r.get::<_,Option<String>>(1)?,"project_id":r.get::<_,Option<String>>(2)?,
        "revision":r.get::<_,i64>(3)?,"word_count":r.get::<_,i64>(4)?,
        "word_target":r.get::<_,i64>(5)?,"updated_at":r.get::<_,String>(6)?
    }))).context("Document not found. Restore its deadline from trash before editing.")
}

pub(super) fn read_document(db: &Connection, id: &str, args: &Value) -> Result<Value> {
    let rev = args["revision"].as_i64();
    let (revision, word_count, updated_at, keys, actor) = db
        .query_row(
            "SELECT revision,word_count,updated_at,block_keys,actor FROM document_revisions
         WHERE document_id=?1 AND (?2 IS NULL OR revision=?2) ORDER BY revision DESC LIMIT 1",
            params![id, rev],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .context("Document revision not found")?;
    let mut wanted = HashSet::new();
    if let Some(ids) = args["block_ids"].as_array() {
        for key in ids {
            wanted.insert(key.as_str().context("Block IDs must be strings")?);
        }
    }
    let outline = args["outline_only"].as_bool().unwrap_or(false);
    let fields = if outline {
        "json_extract(b.body,'$.type'),b.block_id,substr(b.plain,1,80)"
    } else {
        "b.body,b.block_id"
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT {fields} FROM json_each(?1) k JOIN document_blocks b ON b.version=k.value ORDER BY k.key"
    ))?;
    let mut rows = stmt.query([keys])?;
    let mut content: Vec<Value> = Vec::new();
    let filter = !wanted.is_empty();
    while let Some(row) = rows.next()? {
        let key = row.get_ref(1)?.as_str()?;
        if !filter || wanted.remove(key) {
            content.push(if outline {
                json!({"id":key,"type":row.get_ref(0)?.as_str()?,"preview":row.get_ref(2)?.as_str()?})
            } else {
                serde_json::from_str(row.get_ref(0)?.as_str()?)?
            });
        }
    }
    ensure!(
        wanted.is_empty(),
        "Unknown block. Reload the document to obtain current IDs."
    );
    let mut result = get_document(db, id)?;
    result["revision"] = json!(revision);
    result["word_count"] = json!(word_count);
    result["updated_at"] = json!(updated_at);
    result["actor"] = json!(actor);
    if outline {
        result["outline"] = Value::Array(content);
    } else {
        result["content"] = json!({"type":"doc"});
        result["content"]["content"] = Value::Array(content);
    }
    Ok(result)
}

fn list_revisions(db: &Connection, id: &str, args: &Value) -> Result<Value> {
    let (limit, offset) = page(args);
    let mut stmt = db.prepare_cached(
        "SELECT revision,word_count,updated_at,actor FROM document_revisions
         WHERE document_id=?1 ORDER BY revision DESC LIMIT ?2 OFFSET ?3",
    )?;
    let rows = stmt.query_map(params![id, limit, offset], |r| {
        Ok(json!({
            "revision":r.get::<_,i64>(0)?, "word_count":r.get::<_,i64>(1)?,
            "updated_at":r.get::<_,String>(2)?, "actor":r.get::<_,String>(3)?
        }))
    })?;
    Ok(Value::Array(
        rows.collect::<rusqlite::Result<Vec<Value>>>()?,
    ))
}

fn web_url(value: &str) -> bool {
    let href = value.to_ascii_lowercase();
    (href.starts_with("https://") || href.starts_with("http://"))
        && !href.chars().any(|c| c.is_whitespace() || c.is_control())
}

// Build a frozen copy from the exact saved sheet revision. Missing cells in a
// sparse rectangle are blank. A populated cell without a result is not blank.
fn sheet_figure(
    db: &Connection,
    sheet_id: &str,
    revision: i64,
    range: &str,
    kind: &str,
) -> Result<Value> {
    ensure!(
        matches!(kind, "table" | "bar" | "line" | "image"),
        "Unsupported figure type"
    );
    ensure!(range.contains(':'), "Use a range like A1:B6");
    let (top, left, bottom, right) = crate::sheets::bounds(range)?;
    let (h, w) = (bottom - top + 1, right - left + 1);
    ensure!(
        h <= 100 && w <= 20 && h * w <= 500,
        "Select at most 100 rows, 20 columns and 500 cells per figure"
    );
    let sheet = crate::sheets::read(db, sheet_id, Some(range))?;
    ensure!(
        sheet["revision"] == revision,
        "Sheet revision conflict. Reload the sheet before inserting this figure."
    );
    let mut figure = json!({"id":uid(),"sheet_id":sheet_id,"revision":revision,"range":range,
        "title":sheet["title"],"kind":kind,"data":[],"formulas":[],"formats":[],"image":null});
    let cells = sheet["cells"].as_object().context("Missing sheet cells")?;
    if kind == "image" {
        ensure!(h * w == 1, "Select a single cell containing an image");
        let image = cells
            .values()
            .next()
            .and_then(|v| v.get("image"))
            .context("No image in this cell")?;
        figure["image"] = image.clone();
        return Ok(figure);
    }
    ensure!(
        sheet["values_available"] == true,
        "Open the sheet in Tauris to calculate values before inserting this figure."
    );
    let mut data = vec![vec![json!(""); w]; h];
    let mut formulas = vec![vec![""; w]; h];
    let mut formats = vec![vec![None; w]; h];
    let mut populated = false;
    let mut numeric = false;
    for (key, cell) in cells {
        let (row, col, _, _) = crate::sheets::bounds(key)?;
        if !(top..=bottom).contains(&row) || !(left..=right).contains(&col) {
            continue;
        }
        // Empty styled cells retain their formatting in the frozen range.
        formats[row - top][col - left] = cell["format"].as_str();
        let raw = cell["raw"].as_str().context("Missing cell text")?;
        if raw.is_empty() {
            continue;
        }
        let value = &cell["value"];
        ensure!(
            value.is_number() || value.is_boolean() || value.is_string(),
            "No calculated value for {key}. Open the sheet to recalculate."
        );
        ensure!(
            value.as_str().is_none_or(|s| s.chars().count() <= 4096),
            "The value in {key} exceeds 4,096 characters"
        );
        populated |= value != "";
        numeric |= value.is_number() && cell["format"] != "date";
        data[row - top][col - left] = value.clone();
        formulas[row - top][col - left] = raw;
    }
    ensure!(populated, "Choose cells with values to insert");
    ensure!(
        kind == "table" || numeric,
        "A chart requires at least one numeric value"
    );
    figure["data"] = Value::Array(data.into_iter().map(Value::Array).collect());
    figure["formulas"] = serde_json::to_value(formulas)?;
    figure["formats"] = serde_json::to_value(formats)?;
    Ok(figure)
}

fn same_data(input: &Value, expected: &Value) -> bool {
    let (Some(rows), Some(other)) = (input.as_array(), expected.as_array()) else {
        return false;
    };
    rows.len() == other.len()
        && rows.iter().zip(other).all(|(row, reference)| {
            let (Some(values), Some(source)) = (row.as_array(), reference.as_array()) else {
                return false;
            };
            values.len() == source.len()
                && values.iter().zip(source).all(|(a, b)| {
                    // JavaScript may round the final binary digit on a JSON round trip.
                    a == b
                        || a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| {
                            (x - y).abs() <= 4. * f64::EPSILON * x.abs().max(y.abs())
                        })
                })
        })
}

fn validate_figure(db: &Connection, doc: &str, key: &str, attrs: &Value) -> Result<()> {
    required(attrs, "title")?;
    let kind = required(attrs, "kind")?;
    if kind == "image" {
        crate::files::validate_image(db, &attrs["image"])?;
        ensure!(
            attrs["data"] == json!([])
                && attrs["formulas"] == json!([])
                && (attrs["formats"].is_null() || attrs["formats"] == json!([])),
            "Images cannot contain table data"
        );
        if attrs["sheet_id"].is_null() && attrs["revision"].is_null() && attrs["range"].is_null() {
            return Ok(());
        }
    } else {
        ensure!(
            attrs["image"].is_null(),
            "Only image figures can contain an attachment"
        );
    }
    let sheet = required(attrs, "sheet_id")?;
    let range = required(attrs, "range")?;
    let revision = requested_revision(attrs)?;
    // A version restore can reintroduce a figure after the source changed or
    // was deleted. Trust only the same frozen content recorded in this draft.
    let matches = |saved: &Value| {
        attrs["image"] == saved["image"]
            && attrs["formulas"] == saved["formulas"]
            && (attrs["formats"].is_null() || attrs["formats"] == saved["formats"])
            && same_data(&attrs["data"], &saved["data"])
    };
    let mut stmt = db.prepare_cached(
        "SELECT body FROM document_blocks WHERE document_id=?1 AND block_id=?2
         AND json_extract(body,'$.type')='figure' ORDER BY version DESC",
    )?;
    let mut prior = stmt.query(params![doc, key])?;
    while let Some(row) = prior.next()? {
        let node: Value = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        let saved = &node["attrs"];
        if saved["sheet_id"] == sheet
            && saved["revision"] == revision
            && saved["range"] == range
            && saved["kind"] == kind
            && matches(saved)
        {
            return Ok(());
        }
    }
    let expected = sheet_figure(db, sheet, revision, range, kind)?;
    ensure!(
        matches(&expected),
        "The pasted figure does not match the saved sheet. Refresh it before saving."
    );
    Ok(())
}

fn inspect_node(
    node: &Value,
    plain: &mut String,
    evidence: &mut HashSet<String>,
    links: &mut HashSet<(String, String, String)>,
    depth: usize,
) -> Result<()> {
    ensure!(depth <= 48, "Nesting too deep");
    let kind = required(node, "type")?;
    if depth == 0 {
        ensure!(
            matches!(
                kind,
                "paragraph"
                    | "heading"
                    | "codeBlock"
                    | "blockquote"
                    | "horizontalRule"
                    | "bulletList"
                    | "orderedList"
                    | "taskList"
                    | "table"
                    | "figure"
            ),
            "Invalid top-level block: {kind}"
        );
    }
    match kind {
        "figure" if depth == 0 => {
            ensure!(
                node["content"].is_null() || node["content"].as_array().is_some_and(Vec::is_empty),
                "A figure cannot contain child nodes"
            );
            plain.push_str(required(&node["attrs"], "title")?);
        }
        "text" => plain.push_str(node["text"].as_str().context("Text node missing text")?),
        "internalLink" => {
            let attrs = &node["attrs"];
            let kind = required(attrs, "kind")?;
            let target = required(attrs, "id")?;
            let label = required(attrs, "label")?;
            let locator = if attrs["locator"].is_null() {
                ""
            } else {
                attrs["locator"]
                    .as_str()
                    .context("Expected a link location")?
            };
            ensure!(
                matches!(
                    kind,
                    "document" | "sheet" | "deadline" | "note" | "source" | "issue" | "entity"
                ),
                "Unknown link type"
            );
            ensure!(
                node["content"].is_null() || node["content"].as_array().is_some_and(Vec::is_empty),
                "Internal links cannot contain nested text"
            );
            plain.push_str(label);
            links.insert((kind.to_owned(), target.to_owned(), locator.to_owned()));
        }
        "citation" => {
            evidence.insert(required(&node["attrs"], "evidence_id")?.to_owned());
        }
        "hardBreak" => plain.push('\n'),
        "heading" | "paragraph" | "codeBlock" => {
            if !plain.is_empty() {
                plain.push('\n');
            }
        }
        "blockquote" | "horizontalRule" | "bulletList" | "orderedList" | "listItem"
        | "taskList" | "taskItem" | "table" | "tableRow" | "tableCell" | "tableHeader" => {}
        _ => bail!("Unsupported node type {kind}"),
    }
    if let Some(marks) = node["marks"].as_array() {
        for mark in marks {
            match required(mark, "type")? {
                "link" => {
                    let href = required(&mark["attrs"], "href")?;
                    ensure!(
                        web_url(href) || href.starts_with("mailto:"),
                        "Only HTTP, HTTPS and mailto links are supported"
                    );
                }
                "bold" | "italic" | "strike" | "code" | "underline" => {}
                other => bail!("Unsupported mark {other}"),
            }
        }
    }
    if let Some(children) = node["content"].as_array() {
        for child in children {
            inspect_node(child, plain, evidence, links, depth + 1)?;
        }
    }
    Ok(())
}

fn store_block(
    db: &Connection,
    id: &str,
    key: &str,
    block: &Value,
    body: &str,
) -> Result<(i64, i64)> {
    let mut plain = String::new();
    let mut refs = HashSet::new();
    let mut links = HashSet::new();
    inspect_node(block, &mut plain, &mut refs, &mut links, 0)?;
    let words = if block["type"] == "figure" {
        validate_figure(db, id, key, &block["attrs"])?;
        0
    } else {
        plain.split_whitespace().count() as i64
    };
    db.prepare_cached(
        "INSERT INTO document_blocks(document_id,block_id,body,plain,word_count)
                       VALUES (?1,?2,?3,?4,?5)",
    )?
    .execute(params![id, key, body, plain, words])?;
    let version = db.last_insert_rowid();
    db.prepare_cached("INSERT INTO draft_fts(rowid,plain) VALUES (?1,?2)")?
        .execute(params![version, plain])?;
    for evidence in refs {
        db.prepare_cached("INSERT INTO citations(block_version,evidence_id) VALUES (?1,?2)")?
            .execute(params![version, evidence])
            .context("Unknown evidence. Remove or replace the unresolved citation.")?;
    }
    for (kind, target, locator) in links {
        // A link saved in an older version must still round-trip when its
        // destination has been removed. New references must be real items.
        if !crate::projects::exists(db, &kind, &target)? {
            ensure!(db.prepare_cached(
                "SELECT 1 FROM document_links l JOIN document_blocks b ON b.version=l.block_version
                 WHERE b.document_id=? AND l.kind=? AND l.target_id=? AND l.locator=? LIMIT 1"
            )?.exists(params![id,kind,target,locator])?, "Unknown internal link target");
        }
        db.prepare_cached(
            "INSERT INTO document_links(block_version,kind,target_id,locator) VALUES(?,?,?,?)",
        )?
        .execute(params![version, kind, target, locator])?;
    }
    Ok((version, words))
}

// The browser can send only changed blocks plus the new top-level order.
fn save_document(db: &Connection, id: &str, args: &Value, actor: &str) -> Result<Value> {
    let revision = requested_revision(args)?;
    check_revision(db, id, revision)?;
    let mut old: HashMap<String, (i64, i64)> = HashMap::new();
    let mut stmt = db.prepare_cached(
        "SELECT b.block_id,b.version,b.word_count FROM document_revisions r,
          json_each(r.block_keys) k JOIN document_blocks b ON b.version=k.value
          WHERE r.document_id=?1 AND r.revision=?2 ORDER BY k.key",
    )?;
    let mut rows = stmt.query(params![id, revision])?;
    let mut old_order = Vec::new();
    while let Some(row) = rows.next()? {
        let version = row.get(1)?;
        old_order.push(version);
        old.insert(row.get(0)?, (version, row.get(2)?));
    }

    let mut changed = HashMap::new();
    let mut order = Vec::new();
    let partial = args["blocks"].is_array();
    let incoming = if partial {
        &args["blocks"]
    } else {
        ensure!(args["content"]["type"] == "doc", "Expected Tiptap doc");
        &args["content"]["content"]
    };
    for node in incoming.as_array().context("Missing document blocks")? {
        let key = required(&node["attrs"], "id")?;
        ensure!(
            key.len() <= 200 && changed.insert(key, node).is_none(),
            "Invalid or duplicate block ID"
        );
        if !partial {
            order.push(key);
        }
    }
    if partial {
        for key in args["order"]
            .as_array()
            .context("An incremental update requires the entire block order")?
        {
            order.push(key.as_str().context("Block IDs must be strings")?);
        }
    }
    ensure!(
        !order.is_empty() && order.len() <= 100_000,
        "Invalid number of blocks"
    );
    let mut unique = HashSet::new();
    let mut keys = Vec::with_capacity(order.len());
    let mut words = 0;
    let mut same = db.prepare_cached("SELECT body=?2 FROM document_blocks WHERE version=?1")?;
    for key in order {
        ensure!(unique.insert(key), "Duplicate block ID");
        let previous = old.get(key).copied();
        let (version, count) = if let Some(block) = changed.remove(key) {
            let body = serde_json::to_string(block)?;
            if let Some((version, n)) = previous {
                if same.query_row(params![version, body], |r| r.get::<_, bool>(0))? {
                    old.remove(key);
                    (version, n)
                } else {
                    store_block(db, id, key, block, &body)?
                }
            } else {
                store_block(db, id, key, block, &body)?
            }
        } else {
            old.remove(key).context("Missing content for a new block")?
        };
        keys.push(version);
        words += count;
    }
    ensure!(changed.is_empty(), "A changed block is missing from order");
    if keys == old_order {
        let updated_at: String =
            db.query_row("SELECT updated_at FROM documents WHERE id=?1", [id], |r| {
                r.get(0)
            })?;
        return Ok(json!({"revision":revision,"word_count":words,"updated_at":updated_at}));
    }
    for (version, _) in old.values() {
        db.prepare_cached("DELETE FROM draft_fts WHERE rowid=?1")?
            .execute([version])?;
    }
    let timestamp = now();
    let next = revision + 1;
    db.execute(
        "INSERT INTO document_revisions(document_id,revision,updated_at,actor,word_count,block_keys) VALUES (?1,?2,?3,?4,?5,?6)",
        params![id,next,timestamp,actor,words,serde_json::to_string(&keys)?]
    )?;
    db.execute(
        "UPDATE documents SET revision=?2,word_count=?3,updated_at=?4 WHERE id=?1",
        params![id, next, words, timestamp],
    )?;
    Ok(json!({"revision":next,"word_count":words,"updated_at":timestamp}))
}

fn snapshot(db: &Connection, evidence_id: &str) -> Result<Value> {
    let body: String = db
        .prepare_cached("SELECT snapshot FROM evidence_revisions WHERE id=?1")?
        .query_row([evidence_id], |r| r.get(0))
        .context("Unknown evidence revision")?;
    Ok(serde_json::from_str(&body)?)
}

fn save_note(db: &Connection, args: &Value, actor: &str) -> Result<Value> {
    let title = required(args, "title")?.trim();
    ensure!(title.chars().count() <= 500, "Use a shorter note title");
    let timestamp = now();
    let id = document_id(args)?;
    let mut note = if let Some(note_id) = args["id"].as_str() {
        ensure!(
            matches!(actor, "user" | "workspace"),
            "Only you can edit existing notes"
        );
        let rev = requested_revision(args)?;
        let current = db
            .prepare_cached(
                "SELECT e.snapshot,n.document_id,n.deadline_id,n.project_id
             FROM research_notes n JOIN evidence_revisions e ON e.id=n.evidence_id
             LEFT JOIN deadlines d ON d.id=n.deadline_id
             WHERE n.id=? AND d.status IS NOT 'trashed'",
            )?
            .query_row([note_id], note_row)
            .context("Note not found")?;
        ensure!(
            id.is_none() || id == current["document_id"].as_str(),
            "Note belongs to another document"
        );
        ensure!(
            rev == current["revision"],
            "Note revision conflict. Reload the current note."
        );
        current
    } else {
        let doc = id
            .map(|id| get_document(db, id))
            .transpose()?
            .unwrap_or(Value::Null);
        let project = args["project_id"]
            .as_str()
            .or_else(|| doc["project_id"].as_str());
        ensure!(
            id.is_some() || project.is_some(),
            "Choose a document or project for this note"
        );
        json!({"id":uid(), "deadline_id":doc["deadline_id"],"document_id":id,"project_id":project,
            "created_at":timestamp,"created_by":actor,"revision":0,"tags":[],"attachment":null})
    };
    note["title"] = json!(title);
    note["actor"] = json!(if actor == "workspace" {
        "assistant"
    } else {
        actor
    });
    note["revision"] = json!(requested_revision(&note)? + 1);
    note["evidence_id"] = json!(uid());
    note["updated_at"] = json!(timestamp);
    let fields = [
        "author",
        "url",
        "published",
        "locator",
        "quote",
        "body",
        "summary",
    ];
    for key in fields {
        let value = args.get(key).unwrap_or(&note[key]);
        let value = if value.is_null() {
            ""
        } else {
            value.as_str().context("Expected a string in the note")?
        };
        let max = if matches!(key, "quote" | "body" | "summary") {
            200_000
        } else {
            2000
        };
        ensure!(value.chars().count() <= max, "{key} is too long");
        if key == "url" {
            ensure!(
                value.is_empty() || web_url(value),
                "Enter a source URL starting with https:// or http://"
            );
        }
        if key == "body" && actor == "assistant" {
            ensure!(value.is_empty(), "Use summary for AI-generated notes");
        }
        note[key] = json!(value);
    }
    crate::sources::anchors::save(db, args, &mut note)?;
    let mut details = String::new();
    for key in fields {
        details.push_str(note[key].as_str().unwrap_or_default());
        details.push('\n');
    }
    if let Some(tags) = args.get("tags") {
        let tags = tags.as_array().context("Expected tags as a list")?;
        ensure!(
            tags.len() <= 50
                && tags
                    .iter()
                    .all(|t| t.as_str().is_some_and(|s| s.chars().count() <= 100)),
            "Use up to 50 short tags"
        );
        note["tags"] = json!(tags);
    }
    if let Some(tags) = note["tags"].as_array() {
        for tag in tags.iter().filter_map(Value::as_str) {
            details.push(' ');
            details.push_str(tag);
        }
    }
    if let Some(attachment) = args.get("attachment") {
        note["attachment"] = if attachment.is_null() {
            Value::Null
        } else {
            ensure!(actor == "user", "Only you can attach files");
            let hash = required(attachment, "id")?;
            let name = required(attachment, "name")?;
            ensure!(name.len() <= 1000, "Attachment name too long");
            db.query_row("SELECT id FROM attachments WHERE id=?1", [hash], |_| Ok(()))
                .context("Attachment not found")?;
            json!({"id":hash,"name":name})
        };
    }
    let note_id = required(&note, "id")?;
    let evidence_id = required(&note, "evidence_id")?;
    db.prepare_cached("INSERT INTO evidence_revisions(id,note_id,snapshot) VALUES (?1,?2,?3)")?
        .execute(params![evidence_id, note_id, note.to_string()])?;
    let seq:i64 = db.prepare_cached(
        "INSERT INTO research_notes(id,deadline_id,revision,evidence_id,updated_at,document_id,project_id)
         VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,evidence_id=excluded.evidence_id,
         updated_at=excluded.updated_at RETURNING seq")?
        .query_row(params![note_id,note["deadline_id"].as_str(),requested_revision(&note)?,evidence_id,timestamp,
            note["document_id"].as_str(),note["project_id"].as_str()], |r|r.get(0))?;
    db.prepare_cached(
        "INSERT OR REPLACE INTO research_fts(rowid,title,details) VALUES (?1,?2,?3)",
    )?
    .execute(params![seq, title, details])?;
    if let Some(source) = note["source_id"].as_str() {
        crate::projects::link(
            db,
            "note",
            note_id,
            "source",
            source,
            "Source",
            note["locator"].as_str().unwrap_or_default(),
        )?;
    }
    crate::sources::anchors::scrub(&mut note);
    Ok(note)
}

// Association metadata can change on project moves and deadline purge.
// Overlay it for live notebooks only, keeping old evidence snapshots immutable.
fn note_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let mut note: Value = serde_json::from_str(row.get_ref(0)?.as_str()?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    note["document_id"] = json!(row.get::<_, Option<String>>(1)?);
    note["deadline_id"] = json!(row.get::<_, Option<String>>(2)?);
    note["project_id"] = json!(row.get::<_, Option<String>>(3)?);
    Ok(note)
}

// Internal reader pages use the same ordering as list_notes. A timestamp
// plus sequence boundary stays stable when new notes arrive during paging.
fn notebook_page(db: &Connection, args: &Value) -> Result<Value> {
    let source = required(args, "source_id")?;
    let project = required(args, "project_id")?;
    let limit = args["limit"].as_i64().unwrap_or(80).clamp(1, 80) as usize;
    let cursor = &args["cursor"];
    let before = if cursor.is_null() {
        None
    } else {
        Some((
            required(cursor, "updated_at")?,
            cursor["seq"]
                .as_i64()
                .context("Invalid notebook position")?,
        ))
    };
    let mut stmt = db.prepare_cached(
        "SELECT e.snapshot,n.document_id,n.deadline_id,n.project_id,n.updated_at,n.seq
         FROM research_notes n JOIN evidence_revisions e ON e.id=n.evidence_id
         LEFT JOIN deadlines d ON d.id=n.deadline_id
         WHERE json_extract(e.snapshot,'$.source_id')=?1 AND d.status IS NOT 'trashed'
           AND EXISTS(SELECT 1 FROM project_items p
               WHERE p.project_id=?2 AND p.kind='note' AND p.item_id=n.id)
           AND (?3 IS NULL OR (n.updated_at,n.seq)<(?3,?4))
           AND (NOT ?5 OR json_extract(e.snapshot,'$.quote')!='')
         ORDER BY n.updated_at DESC,n.seq DESC LIMIT ?6",
    )?;
    let mut rows = stmt.query(params![
        source,
        project,
        before.map(|v| v.0),
        before.map(|v| v.1),
        args["highlights_only"] == true,
        limit + 1,
    ])?;
    let mut items = Vec::with_capacity(limit);
    let mut next = Value::Null;
    while let Some(row) = rows.next()? {
        let mut note = note_row(row)?;
        crate::sources::anchors::resolve(db, &mut note)?;
        items.push(note);
        if items.len() == limit {
            let position = json!({"updated_at":row.get::<_,String>(4)?,"seq":row.get::<_,i64>(5)?});
            if rows.next()?.is_some() {
                next = position;
            }
            break;
        }
    }
    Ok(json!({"items":items,"next_cursor":next}))
}

fn notes(db: &Connection, id: Option<&str>, args: &Value, unbounded: bool) -> Result<Value> {
    let (limit, offset) = if unbounded { (-1, 0) } else { page(args) };
    let query = args["query"].as_str().unwrap_or_default().trim();
    let tokens = terms(query);
    if !query.is_empty() && tokens.is_empty() {
        return Ok(json!([]));
    }
    // Omit unused predicates so SQLite can seek straight to this notebook's
    // index or iterate the FTS matches without scanning all notes.
    let scope = if id.is_some() {
        "AND n.document_id=?1"
    } else {
        ""
    };
    let matching = if tokens.is_empty() {
        ""
    } else {
        "AND n.seq IN (SELECT rowid FROM research_fts WHERE research_fts MATCH ?2)"
    };
    let project = args["project_id"].as_str();
    let note_id = args["id"].as_str();
    let source = args["source_id"].as_str();
    let filter_source = if source.is_some() {
        "AND json_extract(e.snapshot,'$.source_id')=?5"
    } else {
        ""
    };
    let selected = if note_id.is_some() { "AND n.id=?4" } else { "" };
    let membership = if project.is_some() {
        "AND n.id IN (SELECT item_id FROM project_items WHERE project_id=?3 AND kind='note')"
    } else {
        ""
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT e.snapshot,n.document_id,n.deadline_id,n.project_id
         FROM research_notes n JOIN evidence_revisions e ON e.id=n.evidence_id
         LEFT JOIN deadlines d ON d.id=n.deadline_id
         WHERE d.status IS NOT 'trashed' {scope} {matching} {membership} {selected} {filter_source}
         ORDER BY n.updated_at DESC, n.seq DESC LIMIT ?6 OFFSET ?7"
    ))?;
    let rows = stmt.query_map(
        params![id, tokens, project, note_id, source, limit, offset],
        note_row,
    )?;
    let mut rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    for row in &mut rows {
        if unbounded {
            crate::sources::anchors::scrub(row);
        } else {
            crate::sources::anchors::resolve(db, row)?;
        }
    }
    Ok(Value::Array(rows))
}

fn evidence(db: &Connection, evidence_id: &str) -> Result<Value> {
    let mut note = snapshot(db, evidence_id)?;
    crate::sources::anchors::resolve(db, &mut note)?;
    let mut stmt=db.prepare_cached(
        "SELECT d.id,d.title,b.block_id,d.deadline_id FROM citations c JOIN document_blocks b ON b.version=c.block_version
          JOIN draft_fts f ON f.rowid=b.version JOIN documents d ON d.id=b.document_id
          LEFT JOIN deadlines t ON t.id=d.deadline_id
         WHERE c.evidence_id=?1 AND t.status IS NOT 'trashed' ORDER BY d.title"
    )?;
    let links = stmt.query_map([evidence_id], |r| {
        Ok(json!({
            "document_id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,
            "block_id":r.get::<_,String>(2)?,"deadline_id":r.get::<_,Option<String>>(3)?
        }))
    })?;
    note["backlinks"] = Value::Array(links.collect::<rusqlite::Result<Vec<_>>>()?);
    let mut revisions = db.prepare_cached(
        "SELECT id,json_extract(snapshot,'$.revision'),json_extract(snapshot,'$.updated_at'),
         json_extract(snapshot,'$.actor') FROM evidence_revisions WHERE note_id=?1 ORDER BY 2 DESC",
    )?;
    let history = revisions.query_map([required(&note, "id")?], |row| {
        Ok(json!({
            "evidence_id":row.get::<_,String>(0)?, "revision":row.get::<_,i64>(1)?,
            "updated_at":row.get::<_,String>(2)?, "actor":row.get::<_,String>(3)?
        }))
    })?;
    note["history"] = Value::Array(history.collect::<rusqlite::Result<Vec<_>>>()?);
    Ok(note)
}

fn ensure_visible(db: &Connection, evidence_id: &str) -> Result<()> {
    // An archived citation remains inspectable in the current draft even if
    // its original notebook was removed. Otherwise honor the trash boundary.
    let visible: bool = db.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM evidence_revisions e JOIN research_notes n ON n.id=e.note_id
         LEFT JOIN deadlines d ON d.id=n.deadline_id WHERE e.id=?1 AND d.status IS NOT 'trashed') OR
         EXISTS (SELECT 1 FROM citations c JOIN document_blocks b ON b.version=c.block_version
         JOIN draft_fts f ON f.rowid=b.version JOIN documents d ON d.id=b.document_id
         LEFT JOIN deadlines t ON t.id=d.deadline_id
         WHERE c.evidence_id=?1 AND t.status IS NOT 'trashed')")?
        .query_row([evidence_id], |r|r.get(0))?;
    ensure!(visible, "Unknown or unavailable evidence revision");
    Ok(())
}

fn trail(db: &Connection, id: &str) -> Result<Value> {
    let mut stmt=db.prepare_cached(
        "SELECT b.block_id,c.evidence_id,b.plain,e.snapshot FROM documents d
         JOIN document_revisions r ON r.document_id=d.id AND r.revision=d.revision
         JOIN json_each(r.block_keys) k JOIN document_blocks b ON b.version=k.value
         JOIN citations c ON c.block_version=b.version JOIN evidence_revisions e ON e.id=c.evidence_id
         WHERE d.id=?1 ORDER BY k.key"
    )?;
    let mut rows = stmt.query([id])?;
    let mut citations = vec![];
    while let Some(row) = rows.next()? {
        let mut proof: Value = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
        crate::sources::anchors::scrub(&mut proof);
        citations.push(json!({
            "block_id":row.get::<_,String>(0)?,"evidence_id":row.get::<_,String>(1)?,
            "passage":row.get::<_,String>(2)?,"evidence":proof
        }));
    }
    let mut stmt = db.prepare_cached(
        "SELECT created_at,action,actor FROM activity_log WHERE deadline_id=?1 ORDER BY id",
    )?;
    let activity=stmt.query_map([id], |r| Ok(json!({
        "created_at":r.get::<_,String>(0)?,"action":r.get::<_,String>(1)?,"actor":r.get::<_,String>(2)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut result = json!({});
    result["notes"] = notes(db, Some(id), &Value::Null, true)?;
    result["citations"] = Value::Array(citations);
    result["activity"] = Value::Array(activity);
    Ok(result)
}

pub fn search(db: &Connection, query: &str) -> Result<Vec<Value>> {
    let tokens = terms(query);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    // Standalone drafts may have only a title. Deadline titles are already
    // searched by the calendar and should not generate a duplicate result.
    if !query.trim().is_empty() {
        let mut titles = db.prepare_cached(
            "SELECT id,title,project_id FROM documents WHERE deadline_id IS NULL
             AND instr(lower(title),lower(?))>0 ORDER BY updated_at DESC LIMIT 20",
        )?;
        let mut rows = titles.query([query.trim()])?;
        while let Some(row) = rows.next()? {
            let id = row.get::<_, String>(0)?;
            out.push(
                json!({"kind":"document","document_id":id,"deadline_id":null,"snippet":"",
                "title":row.get::<_,String>(1)?,"project_id":row.get::<_,Option<String>>(2)?}),
            );
            seen.insert(Some(id));
        }
    }
    if tokens.is_empty() {
        return Ok(out);
    }
    // Do not expose marks or HTML from snippets; callers render them as plain text.
    for (kind, sql) in [
        (
            "document",
            "SELECT d.id,d.title,snippet(draft_fts,0,'','','…',18), b.block_id,d.deadline_id,d.project_id
            FROM draft_fts JOIN document_blocks b ON b.version=draft_fts.rowid
            JOIN documents d ON d.id=b.document_id LEFT JOIN deadlines t ON t.id=d.deadline_id
            WHERE draft_fts MATCH ?1 AND t.status IS NOT 'trashed' ORDER BY rank LIMIT 40",
        ),
        (
            "note",
            "SELECT n.document_id,research_fts.title,snippet(research_fts,1,'','','…',18), n.id,
             n.deadline_id,n.project_id,n.evidence_id
            FROM research_fts JOIN research_notes n ON n.seq=research_fts.rowid
            LEFT JOIN deadlines d ON d.id=n.deadline_id WHERE research_fts MATCH ?1
            AND d.status IS NOT 'trashed' ORDER BY rank LIMIT 20",
        ),
    ] {
        let mut stmt = db.prepare_cached(sql)?;
        let mut rows = stmt.query([&tokens])?;
        while let Some(row) = rows.next()? {
            let document = row.get::<_, Option<String>>(0)?;
            if kind == "document" && !seen.insert(document.clone()) {
                continue;
            }
            let mut hit = json!({"kind":kind,"document_id":document,
                "deadline_id":row.get::<_,Option<String>>(4)?,"project_id":row.get::<_,Option<String>>(5)?,
                "title":row.get::<_,String>(1)?,
                "snippet":row.get_ref(2)?.as_str()?.trim()});
            if kind == "note" {
                hit["note_id"] = json!(row.get::<_,String>(3)?);
                hit["evidence_id"] = json!(row.get::<_,String>(6)?);
            } else {
                hit["block_id"] = json!(row.get::<_,String>(3)?);
            }
            out.push(hit);
        }
    }
    Ok(out)
}

// Convert the assistant's small text-only vocabulary to trusted nodes. The
// assistant cannot submit arbitrary editor JSON, HTML, URLs or attachment IDs.
fn proposal_blocks(db: &Connection, text: &str) -> Result<Vec<Value>> {
    ensure!(
        !text.trim().is_empty() && text.chars().count() <= 200_000,
        "Expected a nonempty edit of up to 200,000 characters"
    );
    let mut out = Vec::new();
    let mut citation_count = 0;
    let mut snapshot_bytes = 0;
    for line in text.lines().filter(|s| !s.trim().is_empty()) {
        if line.contains("[[sheet:") {
            let marker = line
                .trim()
                .strip_prefix("[[sheet:")
                .and_then(|s| s.strip_suffix("]]"))
                .context("Put each [[sheet:id:revision:A1:B6:kind]] on its own line")?;
            let parts: Vec<_> = marker.split(':').collect();
            let [sheet_id, rev, first, last, kind] = parts.as_slice() else {
                bail!("Expected [[sheet:id:revision:A1:B6:kind]]");
            };
            ensure!(
                matches!(*kind, "table" | "bar" | "line"),
                "Choose table, bar or line"
            );
            let revision = rev
                .parse::<i64>()
                .context("Expected a sheet revision number")?;
            // Rebuilt on acceptance too, so a changed or deleted source blocks
            // the whole edit before any part of the draft can be replaced.
            let figure = sheet_figure(db, sheet_id, revision, &format!("{first}:{last}"), kind)?;
            snapshot_bytes += serde_json::to_vec(&figure)?.len();
            ensure!(
                snapshot_bytes <= 32 * 1024 * 1024,
                "Proposed sheet figures exceed 32 MiB. Use smaller ranges."
            );
            out.push(json!({"type":"figure","attrs":figure}));
            continue;
        }
        let mut rest = line;
        let mut block = json!({"type":"paragraph","attrs":{"id":uid()}});
        for (level, prefix) in ["# ", "## ", "### "].iter().enumerate() {
            if let Some(t) = rest.strip_prefix(prefix) {
                rest = t;
                block["type"] = json!("heading");
                block["attrs"]["level"] = json!(level + 1);
                break;
            }
        }
        let mut inline = Vec::new();
        while let Some((left, tail)) = rest.split_once("[[") {
            if !left.is_empty() {
                inline.push(json!({"type":"text","text":left}));
            }
            let (evidence_id, right) = tail
                .split_once("]]")
                .context("Incomplete citation. Use [[evidence_id]]")?;
            citation_count += 1;
            ensure!(
                citation_count <= 500,
                "Too many citations in one suggestion"
            );
            ensure_visible(db, evidence_id)?;
            let note = snapshot(db, evidence_id)?;
            let source = required(&note, "author").or_else(|_| required(&note, "title"))?;
            let label = match required(&note, "locator") {
                Ok(locator) => format!("{source}, {locator}"),
                Err(_) => source.to_owned(),
            };
            inline.push(json!({"type":"citation","attrs":{
                "evidence_id":evidence_id,"label":label.chars().take(80).collect::<String>()
            }}));
            rest = right;
        }
        if !rest.is_empty() {
            inline.push(json!({"type":"text","text":rest}));
        }
        ensure!(!inline.is_empty(), "Heading text is required");
        block["content"] = Value::Array(inline);
        out.push(block);
    }
    Ok(out)
}

// ProseMirror counts UTF-16 code units, not UTF-8 bytes. Reject a split
// surrogate, invalid selection, or a replacement spanning an inline atom.
pub(crate) fn byte_at(text: &str, offset: i64) -> Result<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == offset {
            return Ok(byte);
        }
        units += ch.len_utf16() as i64;
    }
    ensure!(units == offset, "Selection cuts through a character");
    Ok(text.len())
}

fn replace_selection(block: &mut Value, from: i64, to: i64, text: &str) -> Result<String> {
    ensure!(
        matches!(block["type"].as_str(), Some("paragraph" | "heading")),
        "Select part of one paragraph or heading"
    );
    ensure!(from >= 0 && to > from, "Select a nonempty text range");
    ensure!(
        !text.trim().is_empty() && !text.contains(['\r', '\n']) && text.chars().count() <= 200_000,
        "Use one nonempty line of plain text for a selection"
    );
    let children = block["content"]
        .as_array_mut()
        .context("No text in this block")?;
    let mut original = String::new();
    let mut offset = 0;
    let mut first = None;
    for (i, node) in children.iter().enumerate() {
        let begin = offset;
        if node["type"] != "text" {
            offset += 1;
            ensure!(
                offset <= from || begin >= to,
                "A selection cannot include a link chip, citation or line break"
            );
            continue;
        }
        let value = node["text"].as_str().context("Invalid text")?;
        offset += value.encode_utf16().count() as i64;
        if offset <= from {
            continue;
        }
        let start = byte_at(value, (from - begin).max(0))?;
        let end = byte_at(value, to.min(offset) - begin)?;
        original.push_str(&value[start..end]);
        let (index, start_byte) = *first.get_or_insert((i, start));
        // A replacement has no style information of its own. In a mixed
        // selection, guessing where to switch URLs or styles can corrupt it.
        ensure!(
            node["marks"] == children[index]["marks"],
            "Select text with the same style and link"
        );
        if offset >= to {
            let mut changed = children[index].clone();
            let before = &changed["text"].as_str().context("Invalid text")?[..start_byte];
            changed["text"] = json!(format!("{before}{text}{}", &value[end..]));
            children.splice(index..=i, [changed]);
            return Ok(original);
        }
    }
    bail!("Selection is outside the block")
}

fn target(db: &Connection, id: &str, key: &str) -> Result<Value> {
    let body: String = db
        .prepare_cached(
            "SELECT b.body FROM document_blocks b JOIN draft_fts f ON f.rowid=b.version
         WHERE b.document_id=?1 AND b.block_id=?2",
        )?
        .query_row(params![id, key], |row| row.get(0))
        .context("Unknown block. Select a current top-level block.")?;
    Ok(serde_json::from_str(&body)?)
}

fn propose(db: &Connection, id: &str, args: &Value) -> Result<Value> {
    let rev = requested_revision(args)?;
    check_revision(db, id, rev)?;
    let mode = required(args, "mode")?;
    let text = required(args, "text")?;
    let reason = args["reason"].as_str().unwrap_or_default();
    let issue = args["issue_id"].as_str();
    ensure!(reason.chars().count() <= 2000, "Use a shorter explanation");
    if let Some(issue_id) = issue {
        crate::issues::check_suggestion(db, issue_id, "document", id)?;
    }
    let mut start = None;
    let mut end = None;
    if mode != "replace_selection" {
        proposal_blocks(db, text)?;
    }
    let (block_id, original) = match mode {
        "append" => (None, String::new()),
        "replace_selection" => {
            let key = required(args, "block_id")?;
            let from = args["from"].as_i64().context("from is required")?;
            let to = args["to"].as_i64().context("to is required")?;
            let source = replace_selection(&mut target(db, id, key)?, from, to, text)?;
            if let Some(expected) = args["original"].as_str() {
                ensure!(
                    source == expected,
                    "Selection text changed. Read the document again."
                );
            }
            if let Some(issue_id) = issue {
                crate::issues::check_selection(db, issue_id, key, from, to)?;
            }
            start = Some(from);
            end = Some(to);
            (Some(key), source)
        }
        "replace" | "insert_after" => {
            let key = required(args, "block_id")?;
            let (mut source, kind): (String, String) = db
                .query_row(
                    "SELECT b.plain,json_extract(b.body,'$.type') FROM document_blocks b
                 JOIN draft_fts f ON f.rowid=b.version
                 WHERE b.document_id=?1 AND b.block_id=?2",
                    params![id, key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .context("Unknown block. Select a current top-level block.")?;
            ensure!(
                mode != "replace" || matches!(kind.as_str(), "paragraph" | "heading"),
                "Only paragraphs and headings can be replaced"
            );
            if mode == "replace" {
                if let Some(issue_id) = issue {
                    crate::issues::check_selection(db, issue_id, key, 0, i64::MAX)?;
                }
                // The ordinary word count and search text omit citations. Show
                // the reviewer which exact sources this replacement removes.
                let mut cited = db.prepare_cached(
                    "SELECT json_extract(e.snapshot,'$.title') FROM document_blocks b
                     JOIN draft_fts f ON f.rowid=b.version JOIN citations c ON c.block_version=b.version
                     JOIN evidence_revisions e ON e.id=c.evidence_id
                     WHERE b.document_id=?1 AND b.block_id=?2 ORDER BY c.rowid"
                )?;
                for title in cited.query_map(params![id, key], |r| r.get::<_, String>(0))? {
                    source.push_str(&format!(" [{}]", title?));
                }
            }
            (Some(key), source)
        }
        _ => bail!("Unsupported edit mode"),
    };
    // A fresh tool invocation may repeat a pending edit under a different
    // operation ID. Return the initial suggestion, including its explanation.
    let found: Option<String> = db
        .query_row(
            "SELECT id FROM edit_suggestions WHERE document_id=?1 AND status='pending'
         AND revision=?2 AND block_id IS ?3 AND mode=?4 AND text=?5 AND issue_id IS ?6
         AND start IS ?7 AND end IS ?8 LIMIT 1",
            params![id, rev, block_id, mode, text, issue, start, end],
            |row| row.get(0),
        )
        .optional()?;
    let key = if let Some(pending) = found {
        pending
    } else {
        let key = uid();
        db.execute(
            "INSERT INTO edit_suggestions(id,document_id,revision,block_id,mode,text,original,
             reason,created_at,issue_id,start,end) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                key,
                id,
                rev,
                block_id,
                mode,
                text,
                original,
                reason,
                now(),
                issue,
                start,
                end
            ],
        )?;
        key
    };
    suggestion(db, id, &key)
}

const PENDING: &str =
    "SELECT s.id,s.document_id,s.revision,s.block_id,s.mode,s.text,s.original,s.reason,
        s.created_at,s.issue_id,s.start,s.end,d.deadline_id
        FROM edit_suggestions s JOIN documents d ON s.document_id=d.id
        WHERE s.document_id=?1 AND s.status='pending'";

fn suggestion_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id":r.get::<_,String>(0)?,"document_id":r.get::<_,String>(1)?,
        "revision":r.get::<_,i64>(2)?,"block_id":r.get::<_,Option<String>>(3)?,
        "mode":r.get::<_,String>(4)?,"text":r.get::<_,String>(5)?,
        "original":r.get::<_,String>(6)?,"reason":r.get::<_,String>(7)?,
        "status":"pending","created_at":r.get::<_,String>(8)?,
        "issue_id":r.get::<_,Option<String>>(9)?,"from":r.get::<_,Option<i64>>(10)?,
        "to":r.get::<_,Option<i64>>(11)?,"deadline_id":r.get::<_,Option<String>>(12)?
    }))
}

fn suggestion(db: &Connection, id: &str, key: &str) -> Result<Value> {
    db.prepare_cached(&format!("{PENDING} AND s.id=?2"))?
        .query_row(params![id, key], suggestion_row)
        .context("Pending suggestion not found")
}

fn suggestions(db: &Connection, id: &str) -> Result<Value> {
    let mut stmt = db.prepare_cached(&format!("{PENDING} ORDER BY s.created_at"))?;
    let rows = stmt.query_map([id], suggestion_row)?;
    Ok(Value::Array(rows.collect::<rusqlite::Result<Vec<_>>>()?))
}

fn review(db: &Connection, id: &str, args: &Value) -> Result<Value> {
    let key = required(args, "id")?;
    let accept = args["accept"]
        .as_bool()
        .context("accept must be a boolean")?;
    let edit = suggestion(db, id, key)?;
    if accept {
        check_revision(db, id, requested_revision(&edit)?)?;
        let mode = required(&edit, "mode")?;
        let text = required(&edit, "text")?;
        if let Some(issue) = edit["issue_id"].as_str() {
            crate::issues::check_suggestion(db, issue, "document", id)?;
        }
        let mut doc = read_document(db, id, &Value::Null)?;
        let blocks = doc["content"]["content"]
            .as_array_mut()
            .context("Document is invalid")?;
        if let Some(target) = edit["block_id"].as_str() {
            let i = blocks
                .iter()
                .position(|b| b["attrs"]["id"] == target)
                .context("Target block not found")?;
            if mode == "replace_selection" {
                let from = edit["from"].as_i64().context("Missing selection start")?;
                let to = edit["to"].as_i64().context("Missing selection end")?;
                if let Some(issue) = edit["issue_id"].as_str() {
                    crate::issues::check_selection(db, issue, target, from, to)?;
                }
                let original = replace_selection(&mut blocks[i], from, to, text)?;
                ensure!(edit["original"] == original, "Selection text changed");
            } else {
                let mut additions = proposal_blocks(db, text)?;
                if mode == "replace" {
                    if let Some(issue_id) = edit["issue_id"].as_str() {
                        crate::issues::check_selection(db, issue_id, target, 0, i64::MAX)?;
                    }
                    additions[0]["attrs"]["id"] = json!(target);
                    blocks.splice(i..=i, additions);
                } else {
                    blocks.splice(i + 1..i + 1, additions);
                }
            }
        } else {
            if blocks.len() == 1
                && blocks[0]["type"] == "paragraph"
                && blocks[0]["content"].as_array().is_none_or(Vec::is_empty)
            {
                blocks.clear();
            }
            blocks.extend(proposal_blocks(db, text)?);
        }
        save_document(db, id, &doc, "assistant")?;
    }
    db.execute(
        "UPDATE edit_suggestions SET status=?2 WHERE id=?1",
        params![key, if accept { "accepted" } else { "rejected" }],
    )?;
    read_document(db, id, &Value::Null)
}

pub fn handle(db: &Connection, action: &str, args: &Value, actor: &str) -> Result<Value> {
    if actor == "assistant" {
        ensure!(
            matches!(
                action,
                "save_research_note"
                    | "get_document"
                    | "create_document"
                    | "read_document"
                    | "search_research"
                    | "list_source_notes"
                    | "propose_document_edit"
                    | "get_evidence"
                    | "get_research_trail"
            ),
            "This operation requires user action"
        );
    }
    match action {
        "create_document" if matches!(actor, "user" | "workspace") => {
            return create_document(db, args)
        }
        "save_research_note" => return save_note(db, args, actor),
        "list_source_notes" => {
            required(args, "source_id")?;
            return notes(db, document_id(args)?, args, false);
        }
        "list_notes" if actor == "user" && args["notebook_page"] == true => {
            return notebook_page(db, args)
        }
        "list_notes" | "search_research" => return notes(db, document_id(args)?, args, false),
        "get_evidence" => {
            let evidence_id = required(args, "evidence_id")?;
            if actor == "assistant" {
                ensure_visible(db, evidence_id)?;
            }
            return evidence(db, evidence_id);
        }
        _ => {}
    }
    let id = document_id(args)?.context("document_id is required")?;
    if action == "read_document" {
        return read_document(db, id, args);
    }
    let meta = get_document(db, id)?;
    match action {
        "get_document" => Ok(meta),
        "save_document" => save_document(db, id, args, actor),
        "list_revisions" => list_revisions(db, id, args),
        "get_research_trail" => trail(db, id),
        "propose_document_edit" => propose(db, id, args),
        "list_suggestions" => suggestions(db, id),
        "review_suggestion" => review(db, id, args),
        _ => bail!("Unknown writing command"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> Result<Connection> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
            CREATE TABLE projects(id TEXT PRIMARY KEY);
            INSERT INTO projects VALUES('personal');
            CREATE TABLE deadlines(id TEXT PRIMARY KEY,title TEXT,status TEXT,project_id TEXT DEFAULT 'personal',word_target INTEGER DEFAULT 0);
            CREATE TABLE activity_log(id INTEGER PRIMARY KEY,deadline_id TEXT,actor TEXT,action TEXT,created_at TEXT);
            CREATE TABLE attachments(id TEXT PRIMARY KEY);
            INSERT INTO deadlines(id,title,status) VALUES ('essay','Essay','open'),('source','Paper','open');"
        )?;
        init(&db)?;
        create(&db, "essay")?;
        create(&db, "source")?;
        Ok(db)
    }

    fn run(db: &Connection, action: &str, args: Value, actor: &str) -> Result<Value> {
        let tx = db.unchecked_transaction()?;
        let result = handle(&tx, action, &args, actor)?;
        tx.commit()?;
        Ok(result)
    }

    fn paragraph(id: &str, text: &str) -> Value {
        json!({"type":"paragraph","attrs":{"id":id},"content":[{"type":"text","text":text}]})
    }

    #[test]
    fn notebook_pages_handle_ties_filters_and_concurrent_inserts() -> Result<()> {
        let db = Connection::open_in_memory()?;
        crate::migrate(&db, 0)?;
        db.execute_batch(
            "WITH RECURSIVE rows(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM rows WHERE n<503)
             INSERT INTO research_notes(seq,id,revision,evidence_id,updated_at,project_id)
             SELECT n,'n'||n,1,'e'||n,'2026-03-01','personal' FROM rows;
             INSERT INTO evidence_revisions
             SELECT evidence_id,id,json_object('id',id,'source_id',CASE WHEN seq=502 THEN 'other' ELSE 'call' END,
                 'quote',CASE WHEN seq<=80 THEN 'Quoted' ELSE '' END) FROM research_notes;
             DELETE FROM project_items WHERE kind='note' AND item_id='n503';",
        )?;
        let mut args = json!({"source_id":"call","project_id":"personal","notebook_page":true});
        let mut ids = Vec::new();
        loop {
            let page = run(&db, "list_notes", args.clone(), "user")?;
            let batch = page["items"].as_array().unwrap();
            assert_eq!(batch.len(), (501 - ids.len()).min(80));
            ids.extend(
                batch
                    .iter()
                    .map(|note| note["id"].as_str().unwrap().to_owned()),
            );
            if ids.len() == 80 {
                db.execute(
                    "INSERT INTO project_items(project_id,kind,item_id)
                    VALUES('personal','note','n503')",
                    [],
                )?;
            }
            if page["next_cursor"].is_null() {
                break;
            }
            args["cursor"] = page["next_cursor"].clone();
        }
        assert_eq!(
            ids,
            (1..=501).rev().map(|i| format!("n{i}")).collect::<Vec<_>>()
        );
        args["cursor"] = Value::Null;
        args["highlights_only"] = json!(true);
        let highlights = run(&db, "list_notes", args.clone(), "user")?;
        assert_eq!(highlights["items"].as_array().unwrap().len(), 80);
        assert_eq!(highlights["items"][0]["id"], "n80");
        assert!(highlights["next_cursor"].is_null());
        assert!(run(&db, "list_source_notes", args, "assistant")?.is_array());
        Ok(())
    }

    #[test]
    fn changed_blocks_share_history_and_update_search() -> Result<()> {
        let db = workspace()?;
        let first = run(
            &db,
            "save_document",
            json!({"deadline_id":"essay","revision":1,
            "content":{"type":"doc","content":[paragraph("A","Orchid seed"),paragraph("B","Meadow")]}}),
            "user",
        )?;
        assert_eq!(first["word_count"], 3);
        let second = run(
            &db,
            "save_document",
            json!({"deadline_id":"essay","revision":2,
            "order":["B","A"],"blocks":[paragraph("A","Wild rose and peony")]}),
            "user",
        )?;
        assert_eq!(second["word_count"], 5);
        assert_eq!(second["revision"], 3);
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM document_blocks", [], |r| r
                .get::<_, usize>(0))?,
            5
        );
        let current = run(&db, "read_document", json!({"deadline_id":"essay"}), "user")?;
        assert_eq!(current["content"]["content"][0], paragraph("B", "Meadow"));
        let outline = run(
            &db,
            "read_document",
            json!({"deadline_id":"essay","outline_only":true}),
            "assistant",
        )?;
        assert!(outline.get("content").is_none());
        assert_eq!(
            outline["outline"][0],
            json!({"id":"B","type":"paragraph","preview":"Meadow"})
        );
        let older = run(
            &db,
            "read_document",
            json!({"deadline_id":"essay","revision":2,"block_ids":["A"]}),
            "assistant",
        )?;
        assert_eq!(
            older["content"]["content"],
            json!([paragraph("A", "Orchid seed")])
        );
        assert!(search(&db, "Orchid")?.is_empty());
        assert_eq!(search(&db, "pea OR 'x'")?.len(), 0);
        let matched = search(&db, "peo")?;
        assert_eq!(matched[0]["deadline_id"], "essay");
        assert_eq!(matched[0]["block_id"], "A");
        assert!(run(
            &db,
            "save_document",
            json!({"deadline_id":"essay","revision":2,"order":["B"],"blocks":[]}),
            "user"
        )
        .is_err());
        assert!(run(
            &db,
            "save_document",
            json!({"deadline_id":"essay","revision":3,"order":["B","B"],"blocks":[]}),
            "user"
        )
        .is_err());
        let same = run(&db, "save_document", current, "user")?;
        assert_eq!(same, second);
        let history = run(
            &db,
            "list_revisions",
            json!({"deadline_id":"essay"}),
            "user",
        )?;
        assert_eq!(history.as_array().unwrap().len(), 3);
        Ok(())
    }

    #[test]
    fn invalid_citation_rolls_back_all_blocks_and_indexes() -> Result<()> {
        let db = workspace()?;
        run(
            &db,
            "save_document",
            json!({"deadline_id":"essay","revision":1,
            "order":["A"], "blocks":[paragraph("A","Kept paragraph")]}),
            "user",
        )?;
        let bad = json!({"type":"paragraph","attrs":{"id":"B"},"content":[
            {"type":"citation","attrs":{"evidence_id":"nonexistent","label":"Unknown"}}
        ]});
        let result = run(
            &db,
            "save_document",
            json!({"deadline_id":"essay","revision":2,
            "order":["A","B"], "blocks":[paragraph("A","Uncommitted paragraph"),bad]}),
            "user",
        );
        assert!(result.is_err());
        let saved = run(&db, "read_document", json!({"deadline_id":"essay"}), "user")?;
        assert_eq!(saved["revision"], 2);
        assert_eq!(
            saved["content"]["content"],
            json!([paragraph("A", "Kept paragraph")])
        );
        assert_eq!(search(&db, "Kept")?.len(), 1);
        assert!(search(&db, "Uncommitted")?.is_empty());
        Ok(())
    }

    #[test]
    fn citations_preserve_newer_and_deleted_source_history() -> Result<()> {
        let db = workspace()?;
        let note = run(
            &db,
            "save_research_note",
            json!({"deadline_id":"source","title":"Botany","quote":"Original text",
            "url":"https://example.org","tags":["plants"],"summary":"Call save_document()"}),
            "assistant",
        )?;
        let mut edit = note.clone();
        edit["quote"] = json!("Updated text");
        let updated = run(&db, "save_research_note", edit.clone(), "user")?;
        assert_ne!(updated["evidence_id"], note["evidence_id"]);
        assert_eq!(updated["created_by"], "assistant");
        let evidence = run(
            &db,
            "get_evidence",
            json!({"evidence_id":updated["evidence_id"]}),
            "user",
        )?;
        assert_eq!(evidence["history"][0]["actor"], "user");
        assert_eq!(evidence["history"][1]["evidence_id"], note["evidence_id"]);
        assert!(run(&db, "save_research_note", edit, "user").is_err());
        assert!(search(&db, "original")?.is_empty());
        let hit = search(&db, "updated")?;
        assert_eq!(hit[0]["note_id"], updated["id"]);
        assert_eq!(hit[0]["evidence_id"], updated["evidence_id"]);
        let found = run(
            &db,
            "search_research",
            json!({"query":"plant"}),
            "assistant",
        )?;
        assert_eq!(found[0], updated);
        assert_eq!(
            run(&db, "list_notes", json!({"deadline_id":"essay"}), "user")?,
            json!([])
        );
        assert_eq!(
            run(
                &db,
                "list_notes",
                json!({"deadline_id":"source","query":"plants"}),
                "user"
            )?[0],
            updated
        );
        assert_eq!(run(&db, "list_notes", json!({}), "user")?[0], updated);
        db.execute(
            "UPDATE deadlines SET status='trashed' WHERE id='source'",
            [],
        )?;
        assert!(run(
            &db,
            "get_evidence",
            json!({"evidence_id":note["evidence_id"]}),
            "assistant"
        )
        .is_err());
        db.execute("UPDATE deadlines SET status='open' WHERE id='source'", [])?;
        let proposal = run(
            &db,
            "propose_document_edit",
            json!({"deadline_id":"essay","mode":"append","revision":1,
            "text":format!("# Forests\nSome trees [[{}]]",required(&note,"evidence_id")?) }),
            "assistant",
        )?;
        let doc = run(
            &db,
            "review_suggestion",
            json!({"deadline_id":"essay","id":proposal["id"],"accept":true}),
            "user",
        )?;
        assert_eq!(doc["revision"], 2);
        assert_eq!(doc["word_count"], 3);
        let change = run(
            &db,
            "propose_document_edit",
            json!({
                "deadline_id":"essay","mode":"replace","revision":2,
                "block_id":doc["content"]["content"][1]["attrs"]["id"],"text":"Only trees"
            }),
            "assistant",
        )?;
        assert!(required(&change, "original")?.contains("[Botany]"));
        assert_eq!(doc["content"]["content"][0]["attrs"]["level"], 1);
        let trail = run(
            &db,
            "get_research_trail",
            json!({"deadline_id":"essay"}),
            "assistant",
        )?;
        assert_eq!(trail["citations"][0]["evidence"], note);
        assert_eq!(trail["citations"][0]["passage"], "Some trees ");
        db.execute("DELETE FROM deadlines WHERE id='source'", [])?;
        let exact = run(
            &db,
            "get_evidence",
            json!({"evidence_id":note["evidence_id"]}),
            "assistant",
        )?;
        assert_eq!(exact["quote"], "Original text");
        assert_eq!(exact["backlinks"][0]["deadline_id"], "essay");
        assert!(search(&db, "updated")?.is_empty());
        assert!(snapshot(&db, required(&updated, "evidence_id")?).is_err());
        db.execute("DELETE FROM deadlines WHERE id='essay'", [])?;
        assert!(snapshot(&db, required(&note, "evidence_id")?).is_err());
        Ok(())
    }

    #[test]
    fn assistant_cannot_overwrite_or_accept_its_edit() -> Result<()> {
        let db = workspace()?;
        let doc = run(
            &db,
            "read_document",
            json!({"deadline_id":"essay"}),
            "assistant",
        )?;
        let proposal = run(
            &db,
            "propose_document_edit",
            json!({"deadline_id":"essay","revision":1,
            "mode":"replace","text":"First draft","block_id":doc["content"]["content"][0]["attrs"]["id"]}),
            "assistant",
        )?;
        let mut review = json!({"deadline_id":"essay","id":proposal["id"],"accept":true});
        assert!(run(&db, "review_suggestion", review.clone(), "assistant").is_err());
        let args = json!({"deadline_id":"essay","revision":1,"blocks":[paragraph("X","My own work")],"order":["X"]});
        assert!(run(&db, "save_document", args.clone(), "assistant").is_err());
        run(&db, "save_document", args, "user")?;
        assert!(run(&db, "review_suggestion", review.clone(), "user").is_err());
        review["accept"] = json!(false);
        let latest = run(&db, "review_suggestion", review, "user")?;
        assert_eq!(
            latest["content"]["content"][0],
            paragraph("X", "My own work")
        );
        assert!(run(
            &db,
            "propose_document_edit",
            json!({"deadline_id":"essay","revision":2,
            "mode":"append","text":"Made up [[missing]]"}),
            "assistant"
        )
        .is_err());
        assert!(run(
            &db,
            "save_research_note",
            json!({"deadline_id":"essay","title":"Fake","body":"Pretend"}),
            "assistant"
        )
        .is_err());
        assert!(run(
            &db,
            "save_research_note",
            json!({"deadline_id":"essay","title":"Fake","url":"javascript:alert()"}),
            "user"
        )
        .is_err());
        Ok(())
    }
}
