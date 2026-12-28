//! Discussion is independent of file revisions. Keep immutable anchor snapshots
//! separate from the live location computed for each read. A relocated quote
//! never silently changes the stored evidence or makes a stale proposal valid.
use crate::{projects, sheets, text};
use anyhow::{bail, ensure, Context, Result};
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, params_from_iter, types::Value as Sql, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use uuid::Uuid;

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS issues(
            id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('document','sheet')),
            file_id TEXT NOT NULL, file_revision INTEGER NOT NULL,
            body TEXT NOT NULL, actor TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 1,
            status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','in_review','resolved')),
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            segments TEXT NOT NULL, range TEXT, original TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS issue_file ON issues(kind,file_id,updated_at DESC,id);
        CREATE INDEX IF NOT EXISTS issue_recency ON issues(updated_at DESC,id);
        CREATE INDEX IF NOT EXISTS issue_status ON issues(status,updated_at DESC,id);
        CREATE TABLE IF NOT EXISTS issue_replies(
            id TEXT PRIMARY KEY, issue_id TEXT NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
            body TEXT NOT NULL, actor TEXT NOT NULL, created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS issue_thread ON issue_replies(issue_id,created_at,id);
        CREATE TRIGGER IF NOT EXISTS document_issue_cleanup AFTER DELETE ON documents BEGIN
            DELETE FROM issues WHERE kind='document' AND file_id=old.id;
        END;
        CREATE TRIGGER IF NOT EXISTS sheet_issue_cleanup AFTER DELETE ON sheets BEGIN
            DELETE FROM issues WHERE kind='sheet' AND file_id=old.id;
        END;
        CREATE TRIGGER IF NOT EXISTS unlink_suggestion_issue AFTER DELETE ON issues BEGIN
            UPDATE edit_suggestions SET issue_id=NULL WHERE issue_id=old.id;
        END;",
    )?;
    if !db
        .prepare("SELECT 1 FROM pragma_table_info('sheet_suggestions') WHERE name='issue_id'")?
        .exists([])?
    {
        db.execute_batch(
            "ALTER TABLE sheet_suggestions ADD COLUMN issue_id TEXT REFERENCES issues(id) ON DELETE SET NULL;",
        )?;
    }
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS sheet_suggestion_issue ON sheet_suggestions(issue_id) WHERE issue_id IS NOT NULL;",
    )?;
    Ok(())
}

fn uid() -> String {
    Uuid::new_v4().to_string()
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn body(args: &Value) -> Result<&str> {
    let value = text(args, "body")?.trim();
    ensure!(
        value.chars().count() <= 8000,
        "Issue notes must be at most 8,000 characters."
    );
    Ok(value)
}

fn status(value: &str) -> Result<&str> {
    ensure!(
        matches!(value, "open" | "in_review" | "resolved"),
        "Invalid issue status"
    );
    Ok(value)
}

fn anchor_revision(db: &Connection, args: &Value, kind: &str, id: &str) -> Result<i64> {
    let sql = match kind {
        "document" => {
            "SELECT d.revision FROM documents d LEFT JOIN deadlines t ON t.id=d.deadline_id
            WHERE d.id=? AND t.status IS NOT 'trashed'"
        }
        "sheet" => "SELECT revision FROM sheets WHERE id=?",
        _ => bail!("An issue belongs to a document or sheet"),
    };
    let revision: i64 = db
        .query_row(sql, [id], |r| r.get(0))
        .optional()?
        .context("File not found")?;
    ensure!(
        args["file_revision"].as_i64() == Some(revision),
        "File revision conflict. Reload revision {revision} and select the content again."
    );
    Ok(revision)
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// When the original words no longer exist, show where the edit happened,
// including for selections far down a long paragraph.
fn nearby(s: &str, offset: u64) -> String {
    let mut units = 0;
    let mut cut = s.len();
    for (i, ch) in s.char_indices() {
        if units >= offset {
            cut = i;
            break;
        }
        units += ch.len_utf16() as u64;
    }
    let from = s[..cut].char_indices().rev().nth(191).map_or(0, |(i, _)| i);
    clip(&s[from..], 512)
}

// The editor measures offsets in UTF-16 units. Never accept the middle of a
// surrogate pair. Format marks do not contribute to offsets.
fn utf16_span(s: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    if from >= to {
        return None;
    }
    let mut units = 0;
    let mut start = None;
    for (i, ch) in s.char_indices() {
        if units == from {
            start = Some(i)
        }
        if units == to {
            return Some((start?, i));
        }
        if units > to {
            return None;
        }
        units += ch.len_utf16();
    }
    if units == to {
        Some((start?, s.len()))
    } else {
        None
    }
}

#[derive(Default)]
struct Block {
    text: String,
    atoms: Vec<(usize, String)>,
}

impl Block {
    fn push(&mut self, node: &Value) {
        match node["type"].as_str() {
            Some("text") => self
                .text
                .push_str(node["text"].as_str().unwrap_or_default()),
            Some("hardBreak") => self.text.push('\n'),
            Some("citation" | "internalLink") => {
                self.atoms
                    .push((self.text.len(), node["attrs"].to_string()));
                self.text.push('\u{fffc}');
            }
            _ => {
                if let Some(children) = node["content"].as_array() {
                    for child in children {
                        self.push(child);
                    }
                }
            }
        }
    }

    fn fingerprint(&self, start: usize, end: usize) -> String {
        let mut digest = Sha256::new();
        for (pos, attrs) in &self.atoms {
            if (start..end).contains(pos) {
                digest.update(((*pos - start) as u64).to_be_bytes());
                digest.update(attrs);
            }
        }
        format!("{:x}", digest.finalize())
    }
}

fn original_span(s: &str, part: &Value) -> Result<(usize, usize)> {
    let offset = |key: &str| {
        part[key]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .context("Each text selection requires start and end offsets")
    };
    let (start, end) = utf16_span(s, offset("start")?, offset("end")?)
        .context("Select a nonempty UTF-16 range within the block.")?;
    if !part["quote"].is_null() {
        ensure!(
            part["quote"] == s[start..end],
            "Selected text changed. Reload and select the text again."
        );
    }
    Ok((start, end))
}

// Stay in the original block. Duplicate quotations require their surrounding
// context even if one occurrence subsequently disappeared.
fn locate(s: &str, part: &Value, previous: &Value) -> Option<(usize, usize)> {
    let quote = part["quote"].as_str().filter(|q| !q.is_empty())?;
    // find/rfind also accounts for overlapping matches such as "aa" in "aaa".
    let first = s.find(quote)?;
    if previous["repeated"] != true && s.rfind(quote) == Some(first) {
        return Some((first, first + quote.len()));
    }
    let prefix = part["prefix"].as_str()?;
    let suffix = part["suffix"].as_str()?;
    let context = format!("{prefix}{quote}{suffix}");
    let position = s.find(&context)?;
    let start = position + prefix.len();
    (s.rfind(&context) == Some(position)).then_some((start, start + quote.len()))
}

fn figure(attrs: &Value) -> Value {
    let title = attrs["title"].as_str().unwrap_or_default();
    let mut truncated = title.chars().nth(240).is_some();
    let mut result = json!({"title":clip(title,240),
        "kind":attrs["kind"],"sheet_id":attrs["sheet_id"],"range":attrs["range"],
        "revision":attrs["revision"],"image":attrs["image"]});
    for field in ["data", "formulas", "formats"] {
        let mut rows = vec![];
        if let Some(data) = attrs[field].as_array() {
            truncated |= data.len() > 6;
            for row in data.iter().take(6) {
                if let Some(entries) = row.as_array() {
                    truncated |= entries.len() > 6;
                    let preview = entries
                        .iter()
                        .take(6)
                        .map(|v| match v.as_str() {
                            Some(s) => {
                                let excerpt = clip(s, 96);
                                truncated |= excerpt.len() < s.len();
                                Value::String(excerpt)
                            }
                            None if v.is_number() || v.is_boolean() => v.clone(),
                            _ => Value::Null,
                        })
                        .collect();
                    rows.push(Value::Array(preview));
                }
            }
        }
        result[field] = Value::Array(rows);
    }
    result["truncated"] = json!(truncated);
    result
}

fn document_snapshot(
    db: &Connection,
    id: &str,
    parts: &[Value],
    original: Option<&Value>,
) -> Result<(Value, bool)> {
    ensure!(parts.len() <= 32, "Select up to 32 passages for one issue.");
    if parts.is_empty() {
        let mut stmt = db.prepare_cached(
            "SELECT b.block_id,json_extract(b.body,'$.type'),substr(b.plain,1,513)
            FROM documents d JOIN document_revisions r ON r.document_id=d.id AND r.revision=d.revision
            JOIN json_each(r.block_keys) k JOIN document_blocks b ON b.version=k.value
            WHERE d.id=? LIMIT 6",
        )?;
        let mut blocks = stmt
            .query_map([id], |r| {
                let plain = r.get::<_, String>(2)?;
                let excerpt = clip(&plain, 512);
                Ok(
                    json!({"block_id":r.get::<_,String>(0)?, "type":r.get::<_,String>(1)?,
                    "text":excerpt,"truncated":plain.len()>excerpt.len()}),
                )
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let truncated = blocks.len() > 5 || blocks.iter().any(|b| b["truncated"] == true);
        blocks.truncate(5);
        return Ok((
            json!({"segments":[],"blocks":blocks,"truncated":truncated}),
            false,
        ));
    }
    let mut stmt = db.prepare_cached(
        "SELECT b.body,b.version FROM document_blocks b JOIN draft_fts f ON f.rowid=b.version
        WHERE b.document_id=?1 AND b.block_id=?2",
    )?;
    let mut occupied = HashMap::<&str, Vec<(usize, usize)>>::new();
    let mut segments = Vec::new();
    let mut blocks = Vec::new();
    let mut stale = false;
    let mut chars = 0;
    for (i, part) in parts.iter().enumerate() {
        let key = text(part, "block_id")?;
        let mut rows = stmt.query(params![id, key])?;
        let Some(row) = rows.next()? else {
            ensure!(
                original.is_some(),
                "Block not found. Reload and select the text again."
            );
            stale = true;
            blocks.push(json!({"block_id":key,"missing":true}));
            segments.push(part.clone());
            continue;
        };
        let previous = original.map(|o| &o["blocks"][i]);
        let version = row.get::<_, i64>(1)?;
        // Editing any other block bumps the file revision. Reuse our original
        // snapshot when the source block itself is still the immutable version.
        if let Some(saved) = previous.filter(|old| old["version"] == version) {
            blocks.push(saved.clone());
            segments.push(part.clone());
            continue;
        }
        let body = row.get_ref(0)?.as_str()?;
        let node: Value = serde_json::from_str(body)?;
        let mut block = Block::default();
        block.push(&node);
        let s = &block.text;
        let mut entry = json!({"block_id":key,"type":node["type"],"version":version});
        if node["type"] == "figure" {
            entry["figure"] = figure(&node["attrs"]);
        }
        let bounds = if part["start"].is_null() && part["end"].is_null() {
            ensure!(
                part["quote"].is_null(),
                "A quotation needs start and end offsets."
            );
            let signature = format!("{:x}", Sha256::digest(body));
            stale |= previous.is_some_and(|old| old["signature"] != signature);
            entry["signature"] = json!(signature);
            entry["text"] = json!(clip(s, 512));
            segments.push(json!({"block_id":key}));
            Some((0, usize::MAX))
        } else {
            let span = if let Some(old) = previous {
                locate(s, part, old)
            } else {
                Some(original_span(s, part)?)
            };
            if let Some((start, end)) = span {
                let quote = &s[start..end];
                chars += quote.chars().count();
                ensure!(chars <= 8000, "Select up to 8,000 characters for an issue.");
                let prefix = s[..start]
                    .chars()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>();
                let suffix = clip(&s[end..], 40);
                let offset = s[..start].encode_utf16().count();
                let signature = block.fingerprint(start, end);
                stale |= previous.is_some_and(|old| old["signature"] != signature);
                entry["signature"] = json!(signature);
                entry["repeated"] = json!(s.find(quote) != s.rfind(quote));
                entry["text"] = json!(format!("{prefix}{quote}{suffix}"));
                segments.push(
                    json!({"block_id":key,"start":offset,"end":offset+quote.encode_utf16().count(),
                    "quote":quote,"prefix":prefix,"suffix":suffix}),
                );
                Some((start, end))
            } else {
                stale = true;
                entry["text"] = json!(nearby(s, part["start"].as_u64().unwrap_or_default()));
                segments.push(part.clone());
                None
            }
        };
        if let Some((start, end)) = bounds {
            let spans = occupied.entry(key).or_default();
            if spans.iter().any(|&(a, b)| a < end && start < b) {
                ensure!(original.is_some(), "Issue selections must not overlap.");
                stale = true;
            }
            spans.push((start, end));
        }
        entry["truncated"] = json!(
            entry["figure"]["truncated"] == true
                || entry["text"].as_str().is_some_and(|v| v.len() < s.len())
        );
        blocks.push(entry);
    }
    let truncated = blocks.iter().any(|b| b["truncated"] == true);
    Ok((
        json!({"segments":segments,"blocks":blocks,"truncated":truncated}),
        stale,
    ))
}

fn address(row: usize, col: usize) -> String {
    let suffix = (b'A' + ((col - 1) % 26) as u8) as char;
    if col <= 26 {
        format!("{suffix}{row}")
    } else {
        let prefix = (b'A' + ((col - 1) / 26 - 1) as u8) as char;
        format!("{prefix}{suffix}{row}")
    }
}

// A snapshot never includes cells outside the selected rectangle. Hash the
// entire selection even when the visible preview has to be truncated.
fn sheet_snapshot(sheet: &Value, range: Option<&str>) -> Result<Value> {
    let cells = sheet["cells"].as_object().context("Invalid sheet data")?;
    let mut keys = Vec::new();
    if let Some(range) = range {
        let (top, left, bottom, right) = sheets::bounds(range)?;
        ensure!(
            (bottom - top + 1) * (right - left + 1) <= 500,
            "Select at most 500 cells for one issue."
        );
        for row in top..=bottom {
            for col in left..=right {
                keys.push(address(row, col));
            }
        }
    } else {
        keys.extend(cells.keys().take(25).cloned());
    }
    let mut values = Sha256::new();
    let mut raw = Sha256::new();
    let mut has_values = false;
    let mut preview = json!({});
    let mut bytes = 0;
    let mut truncated = range.is_none() && cells.len() > keys.len();
    for key in keys {
        if let Some(cell) = cells.get(&key) {
            let mut snapshot = cell.clone();
            if let Some(v) = snapshot.as_object_mut().and_then(|c| c.remove("value")) {
                has_values = true;
                serde_json::to_writer(&mut values, &(&key, &v))?;
            }
            serde_json::to_writer(&mut raw, &(&key, &snapshot))?;
            let item = serde_json::to_vec(cell)?;
            if bytes + item.len() <= 64 * 1024 {
                preview[&key] = cell.clone();
                bytes += item.len();
            } else {
                truncated = true;
            }
        }
    }
    Ok(
        json!({"range":range,"cells":preview,"truncated":truncated,"values_available":has_values,
        "signature":format!("{:x}",raw.finalize()),
        "value_signature":has_values.then(||format!("{:x}",values.finalize()))}),
    )
}

fn parts(value: &Value) -> Result<&[Value]> {
    match value {
        Value::Null => Ok(&[]),
        Value::Array(rows) => Ok(rows),
        _ => bail!("Expected a list of document segments"),
    }
}

fn anchor(db: &Connection, kind: &str, file_id: &str, args: &Value) -> Result<(i64, Value)> {
    let rev = anchor_revision(db, args, kind, file_id)?;
    let segments = parts(&args["segments"])?;
    let range = if args["range"].is_null() {
        None
    } else {
        Some(text(args, "range")?)
    };
    let snapshot = if kind == "document" {
        ensure!(
            range.is_none(),
            "Use document segments instead of a sheet range."
        );
        document_snapshot(db, file_id, segments, None)?.0
    } else {
        ensure!(
            segments.is_empty(),
            "Use a sheet range instead of document segments."
        );
        sheet_snapshot(&sheets::read(db, file_id, range)?, range)?
    };
    Ok((rev, snapshot))
}

fn public_snapshot(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.remove("signature");
        map.remove("value_signature");
    }
    let mut available = true;
    if let Some(blocks) = value.get_mut("blocks").and_then(Value::as_array_mut) {
        available = blocks.iter().all(|block| block["missing"] != true);
        for item in blocks {
            if let Some(map) = item.as_object_mut() {
                map.remove("signature");
                map.remove("repeated");
                map.remove("version");
            }
        }
    }
    value["available"] = json!(available);
    value
}

// Parse the large sheet at most once when checking a page of highlights on
// the same file. The ordinary path for unchanged files reads no file content.
fn resolve(
    db: &Connection,
    issue: &mut Value,
    original: Value,
    sheet: &mut Value,
    context: bool,
) -> Result<()> {
    let unchanged = issue["current_revision"] == issue["file_revision"];
    let id = text(issue, "file_id")?;
    let range = issue["range"].as_str();
    let segments = parts(&issue["segments"])?;
    let reuse = unchanged && (!context || issue["kind"] == "document");
    let (current, stale) = if reuse {
        (Value::Null, false)
    } else if issue["kind"] == "document" {
        document_snapshot(db, id, segments, Some(&original))?
    } else {
        if sheet["id"] != id {
            *sheet = sheets::read(db, id, None)?;
        }
        let live = sheet_snapshot(sheet, range)?;
        let values_changed = !original["value_signature"].is_null()
            && !live["value_signature"].is_null()
            && original["value_signature"] != live["value_signature"];
        let stale = !unchanged
            && range.is_some()
            && (live["signature"] != original["signature"] || values_changed);
        (live, stale)
    };
    issue["stale"] = json!(stale);
    if !stale && !unchanged && issue["kind"] == "document" {
        issue["segments"] = current["segments"].clone();
    }
    if context {
        issue["original"] = public_snapshot(original);
        issue["current"] = if reuse {
            issue["original"].clone()
        } else {
            public_snapshot(current)
        };
    }
    Ok(())
}

fn read(db: &Connection, filters: &Value, only: Option<&str>, context: bool) -> Result<Vec<Value>> {
    let mut sql=String::from(
        "SELECT i.id,i.kind,i.file_id,i.file_revision,i.revision,i.status,i.actor,i.body,
            i.created_at,i.updated_at,i.segments,i.range,
            coalesce(d.title,s.title),coalesce(d.revision,s.revision),coalesce(d.deadline_id,s.deadline_id),
            (SELECT count(*) FROM issue_replies r WHERE r.issue_id=i.id),
            (SELECT json_group_array(json_object('kind',to_kind,'id',to_id,'label',label,'locator',locator))
             FROM (SELECT to_kind,to_id,label,locator FROM item_links
                   WHERE from_kind='issue' AND from_id=i.id
                   AND EXISTS(SELECT 1 FROM catalog c WHERE c.kind=to_kind AND c.id=to_id)
                   LIMIT 100)),
            CASE WHEN ? OR i.file_revision<>coalesce(d.revision,s.revision) THEN i.original END
        FROM issues i
        LEFT JOIN documents d ON i.kind='document' AND d.id=i.file_id
        LEFT JOIN deadlines t ON t.id=d.deadline_id
        LEFT JOIN sheets s ON i.kind='sheet' AND s.id=i.file_id
        WHERE (d.id IS NOT NULL OR s.id IS NOT NULL) AND t.status IS NOT 'trashed'",
    );
    let mut params = vec![Sql::Integer(i64::from(context))];
    if let Some(id) = only {
        sql.push_str(" AND i.id=?");
        params.push(id.to_owned().into());
    }
    if let Some(kind) = filters["kind"].as_str() {
        ensure!(matches!(kind, "document" | "sheet"), "Invalid file kind");
        sql.push_str(" AND i.kind=?");
        params.push(kind.to_owned().into());
    }
    if let Some(id) = filters["file_id"].as_str() {
        sql.push_str(" AND i.file_id=?");
        params.push(id.to_owned().into());
    }
    if let Some(project) = filters["project_id"].as_str() {
        sql.push_str(
            " AND i.id IN (SELECT item_id FROM project_items WHERE project_id=? AND kind='issue')",
        );
        params.push(project.to_owned().into());
    }
    if let Some(filter) = filters["status"].as_str().filter(|s| *s != "all") {
        sql.push_str(" AND i.status=?");
        params.push(status(filter)?.to_owned().into());
    }
    sql.push_str(" ORDER BY i.updated_at DESC,i.id LIMIT ? OFFSET ?");
    params.push(
        filters["limit"]
            .as_i64()
            .unwrap_or(100)
            .clamp(1, 500)
            .into(),
    );
    params.push(filters["offset"].as_i64().unwrap_or_default().max(0).into());
    let mut stmt = db.prepare_cached(&sql)?;
    let mut rows = stmt.query(params_from_iter(params))?;
    let mut issues = vec![];
    let mut last_sheet = Value::Null;
    while let Some(row) = rows.next()? {
        let string = |i| row.get_ref(i)?.as_str().map_err(anyhow::Error::from);
        let number = |i| row.get::<_, i64>(i);
        let links: Value = serde_json::from_str(string(16)?)?;
        let segments: Value = serde_json::from_str(string(10)?)?;
        let mut issue = json!({
            "id":string(0)?,"kind":string(1)?,"file_id":string(2)?,"file_revision":number(3)?,
            "revision":number(4)?,"status":string(5)?,"actor":string(6)?,"body":string(7)?,
            "created_at":string(8)?,"updated_at":string(9)?,"segments":segments,
            "range":row.get_ref(11)?.as_str_or_null()?,"file_title":string(12)?,
            "current_revision":number(13)?,"deadline_id":row.get_ref(14)?.as_str_or_null()?,
            "reply_count":number(15)?,"links":links,"stale":false
        });
        if let Some(saved) = row.get_ref(17)?.as_str_or_null()? {
            if context || issue["range"].is_string() || !parts(&issue["segments"])?.is_empty() {
                resolve(
                    db,
                    &mut issue,
                    serde_json::from_str(saved)?,
                    &mut last_sheet,
                    context,
                )?;
            }
        }
        issues.push(issue);
    }
    Ok(issues)
}

fn get(db: &Connection, id: &str, context: bool) -> Result<Value> {
    read(db, &Value::Null, Some(id), context)?
        .pop()
        .context("Issue not found")
}

// Preview only explicit, currently visible outgoing links. Limit both work and
// text independently of the size of a book, model, or conversation. The tool
// arguments describe the exact item or revision from which the excerpt came.
fn source_excerpt(db: &Connection, id: &str, locator: &str) -> Result<(Value, String)> {
    let (format, count): (String, i64) = db
        .prepare_cached("SELECT format,page_count FROM sources WHERE id=?")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    // Deep links encode an exact source selection. Preserve its range in
    // the suggested read, and never widen a broken anchor to the whole page.
    if locator.starts_with("page=") {
        let mut args = json!({"id":id});
        let empty = || {
            (
                json!({"tool":"read_source","args":{"id":id},"format":format}),
                String::new(),
            )
        };
        for field in locator.split('&') {
            let Some((key, value)) = field.split_once('=') else {
                return Ok(empty());
            };
            if !matches!(
                key,
                "page" | "paragraph" | "start" | "end" | "start_ms" | "end_ms"
            ) || args.get(key).is_some()
            {
                return Ok(empty());
            }
            let Ok(value) = value.parse::<u64>() else {
                return Ok(empty());
            };
            if key != "end_ms" {
                args[key] = json!(value)
            }
        }
        if args.get("start").is_some() {
            args.as_object_mut().unwrap().remove("paragraph");
        }
        let Ok(p) = crate::sources::anchors::passage(db, &args) else {
            return Ok(empty());
        };
        let info = json!({"tool":"get_source_passage","args":args,"format":format,
             "source_anchor":p["source_anchor"],"source_locator":p["locator"]});
        return Ok((info, p["quote"].as_str().unwrap_or_default().to_owned()));
    }
    let label = locator.to_ascii_lowercase();
    let parts = label.split_whitespace().collect::<Vec<_>>();
    let number = match parts.as_slice() {
        [] => Some(1),
        [n] | ["page" | "slide" | "section" | "image" | "p.", n] => {
            n.parse::<i64>().ok().filter(|v| (1..=25000).contains(v))
        }
        // EPUB chapter and part labels need not match their page number.
        _ => db
            .prepare_cached(
                "SELECT page FROM source_pages WHERE id=? AND locator=? COLLATE NOCASE
             ORDER BY page LIMIT 1",
            )?
            .query_row([id, locator], |r| r.get(0))
            .optional()?,
    };
    let mut info = json!({"tool":"read_source","args":{"id":id,"limit":1},"format":format});
    let Some(page) = number else {
        return Ok((info, String::new()));
    };
    info["args"]["page"] = json!(page);
    if matches!(format.as_str(), "pdf" | "pptx" | "png" | "jpg" | "jpeg") {
        info["visual"] = json!({"tool":"read_source_image","args":{"id":id,"page":page}});
    }
    let found: Option<(String, String)> = db
        .prepare_cached(
            "SELECT locator,substr(text,1,8193) FROM source_pages WHERE id=? AND page=?",
        )?
        .query_row(params![id, page], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((label, excerpt)) = found else {
        return Ok((info, String::new()));
    };
    info["source_locator"] = json!(label);
    info["truncated"] = json!(locator.is_empty() && count > 1);
    Ok((info, excerpt))
}

fn note_excerpt(db: &Connection, id: &str) -> Result<(Value, String)> {
    let saved: String = db
        .prepare_cached(
            "SELECT e.snapshot FROM research_notes n
         JOIN evidence_revisions e ON e.id=n.evidence_id WHERE n.id=?",
        )?
        .query_row([id], |r| r.get(0))?;
    let mut note: Value = serde_json::from_str(&saved)?;
    crate::sources::anchors::resolve(db, &mut note)?;
    let mut info = json!({"tool":"get_evidence","source_anchor":note["source_anchor"],"args":{"evidence_id":note["evidence_id"]},
                "source_id":note["source_id"],"source_page":note["source_page"],"source_locator":note["locator"]});
    // A generated summary and a direct quote must never be conflated.
    let mut fields = ["quote", "body", "summary"]
        .into_iter()
        .filter(|&k| note[k].as_str().is_some_and(|s| !s.trim().is_empty()));
    let Some(field) = fields.next() else {
        return Ok((info, String::new()));
    };
    info["field"] = json!(field);
    info["truncated"] = json!(fields.next().is_some());
    Ok((info, note[field].as_str().unwrap_or_default().to_owned()))
}

fn document_excerpt(db: &Connection, id: &str, locator: &str) -> Result<(Value, String)> {
    let revision: i64 = db
        .prepare_cached("SELECT revision FROM documents WHERE id=?")?
        .query_row([id], |r| r.get(0))?;
    let mut info = json!({"tool":"read_document","args":{"document_id":id,"revision":revision}});
    let excerpt = if !locator.is_empty() {
        info["args"]["block_ids"] = json!([locator]);
        db.prepare_cached(
            "SELECT substr(b.plain,1,8193) FROM document_blocks b
             JOIN draft_fts f ON f.rowid=b.version WHERE b.document_id=? AND b.block_id=?",
        )?
        .query_row([id, locator], |r| r.get::<_, String>(0))
        .optional()?
        .unwrap_or_default()
    } else {
        let mut stmt = db.prepare_cached(
            "SELECT substr(b.plain,1,8193) FROM document_revisions r
             JOIN json_each(r.block_keys) k JOIN document_blocks b ON b.version=k.value
             WHERE r.document_id=? AND r.revision=? LIMIT 6",
        )?;
        let blocks = stmt
            .query_map(params![id, revision], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        info["truncated"] = json!(blocks.len() > 5);
        blocks.into_iter().take(5).collect::<Vec<_>>().join("\n")
    };
    Ok((info, excerpt))
}

fn sheet_excerpt(db: &Connection, id: &str, locator: &str) -> Result<(Value, String)> {
    let mut info = json!({"tool":"read_sheet","args":{"id":id}});
    let range = (!locator.is_empty()).then(|| locator.replace('$', "").to_ascii_uppercase());
    if let Some(r) = &range {
        if sheets::bounds(r).is_err() {
            return Ok((info, String::new()));
        }
        info["args"]["range"] = json!(r);
    }
    let sheet = sheets::read(db, id, range.as_deref())?;
    info["revision"] = sheet["revision"].clone();
    info["values_available"] = sheet["values_available"].clone();
    let cells = sheet["cells"].as_object().context("Invalid linked sheet")?;
    let mut lines = Vec::new();
    let mut bytes = 0;
    for (key, cell) in cells.iter().take(64) {
        let mut line = format!("{key}: {}", cell["raw"].as_str().unwrap_or_default());
        if !cell["value"].is_null() && cell["raw"].as_str().is_some_and(|v| v.starts_with('=')) {
            line.push_str(" → ");
            line.push_str(&cell["value"].to_string());
        }
        bytes += line.len();
        lines.push(line);
        if bytes > 8192 {
            break;
        }
    }
    info["truncated"] = json!(lines.len() < cells.len());
    Ok((info, lines.join("\n")))
}

fn linked_excerpt(db: &Connection, kind: &str, id: &str, locator: &str) -> Result<(Value, String)> {
    match kind {
        "source" => source_excerpt(db, id, locator),
        "note" => note_excerpt(db, id),
        "document" => document_excerpt(db, id, locator),
        "sheet" => sheet_excerpt(db, id, locator),
        "deadline" => Ok((
            json!({"tool":"get_deadline","args":{"id":id}}),
            db.prepare_cached(
                "SELECT title||char(10)||due_local||' '||timezone||char(10)
                 ||substr(description,1,8193) FROM deadlines WHERE id=?",
            )?
            .query_row([id], |r| r.get(0))?,
        )),
        "issue" => Ok((
            json!({"tool":"get_issue_context","args":{"id":id}}),
            db.prepare_cached("SELECT body FROM issues WHERE id=?")?
                .query_row([id], |r| r.get(0))?,
        )),
        _ => bail!("Unexpected issue link type"),
    }
}

fn evidence(db: &Connection, issue: &mut Value) -> Result<()> {
    let links = issue["links"].as_array().context("Invalid linked items")?;
    let count = links.len().min(5);
    let more = links.len() > count;
    let mut remaining = 8192;
    let mut evidence = Vec::with_capacity(count);
    for (index, link) in links.iter().take(count).enumerate() {
        let kind = text(link, "kind")?;
        let id = text(link, "id")?;
        let locator = link["locator"].as_str().unwrap_or_default().trim();
        let (mut info, mut excerpt) = linked_excerpt(db, kind, id, locator)?;
        let budget = remaining / (count - index);
        let mut end = budget.min(excerpt.len());
        while !excerpt.is_char_boundary(end) {
            end -= 1;
        }
        info["available"] = json!(!excerpt.trim().is_empty());
        info["truncated"] = json!(info["truncated"] == true || end < excerpt.len());
        excerpt.truncate(end);
        remaining -= end;
        info["kind"] = json!(kind);
        info["id"] = json!(id);
        info["locator"] = json!(locator);
        info["excerpt"] = Value::String(excerpt);
        evidence.push(info);
    }
    issue["evidence_more"] = json!(more);
    issue["evidence"] = Value::Array(evidence);
    Ok(())
}

fn context(db: &Connection, args: &Value) -> Result<Value> {
    let id = text(args, "id")?;
    let mut issue = get(db, id, true)?;
    // Only documents keep all past revisions. A historical sheet excerpt
    // cannot be reconstructed from the current sheet after a change.
    for (snapshot, revision) in [
        ("current", "current_revision"),
        ("original", "file_revision"),
    ] {
        if issue[snapshot]["truncated"] != true {
            continue;
        }
        if issue["kind"] == "document" {
            let ids: Vec<_> = parts(&issue[snapshot]["segments"])?
                .iter()
                .map(|part| part["block_id"].clone())
                .collect();
            let mut args = json!({"document_id":issue["file_id"],"revision":issue[revision]});
            if !ids.is_empty() {
                args["block_ids"] = json!(ids);
            } else {
                args["outline_only"] = json!(true);
            }
            issue[snapshot]["tool"] = json!("read_document");
            issue[snapshot]["args"] = args;
        } else if issue[revision] == issue["current_revision"] {
            let mut args = json!({"id":issue["file_id"]});
            if let Some(range) = issue["range"].as_str() {
                args["range"] = json!(range);
            }
            issue[snapshot]["tool"] = json!("read_sheet");
            issue[snapshot]["args"] = args;
        }
    }
    let limit = args["limit"].as_i64().unwrap_or(100).clamp(1, 200);
    let offset = args["offset"].as_i64().unwrap_or_default().max(0);
    let mut stmt = db.prepare_cached(
        "SELECT id,body,actor,created_at FROM issue_replies
        WHERE issue_id=? ORDER BY created_at,id LIMIT ? OFFSET ?",
    )?;
    let replies = stmt
        .query_map(params![id, limit, offset], |r| {
            Ok(json!({
                "id":r.get::<_,String>(0)?,"body":r.get::<_,String>(1)?,
                "actor":r.get::<_,String>(2)?,"created_at":r.get::<_,String>(3)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next = offset.saturating_add(replies.len() as i64);
    issue["next_offset"] =
        json!((next < issue["reply_count"].as_i64().unwrap_or(0)).then_some(next));
    issue["replies"] = Value::Array(replies);
    issue["connections"] = projects::connections(db, "issue", id)?;
    evidence(db, &mut issue)?;
    Ok(issue)
}

fn links(db: &Connection, id: &str, args: &Value) -> Result<()> {
    let Some(request) = args.get("links") else {
        return Ok(());
    };
    let targets = request
        .as_array()
        .context("Expected a list of issue links")?;
    ensure!(targets.len() <= 20, "Add up to 20 links at a time.");
    for link in targets {
        projects::link(
            db,
            "issue",
            id,
            text(link, "kind")?,
            text(link, "id")?,
            link["label"].as_str().unwrap_or_default(),
            link["locator"].as_str().unwrap_or_default(),
        )?;
    }
    Ok(())
}

fn create(db: &Connection, args: &Value, actor: &str) -> Result<Value> {
    let kind = text(args, "kind")?;
    let file = text(args, "file_id")?;
    let message = body(args)?;
    let (rev, original) = anchor(db, kind, file, args)?;
    let id = uid();
    let segments = original["segments"].as_array().cloned().unwrap_or_default();
    db.execute("INSERT INTO issues(id,kind,file_id,file_revision,body,actor,created_at,updated_at,segments,range,original)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?7,?8,?9,?10)",
        params![id,kind,file,rev,message,actor,now(),serde_json::to_string(&segments)?,
            original["range"].as_str(),original.to_string()])?;
    links(db, &id, args)?;
    get(db, &id, false)
}

fn change(db: &Connection, action: &str, args: &Value, actor: &str) -> Result<Value> {
    ensure!(
        matches!(actor, "user" | "workspace") || action == "reply_to_issue",
        "Only you can edit or delete an issue."
    );
    let id = text(args, "id")?;
    let issue = get(db, id, false)?;
    ensure!(
        args["revision"] == issue["revision"],
        "Issue revision conflict. Reload the thread at revision {}.",
        issue["revision"]
    );
    match action {
        "delete_issue" => {
            db.execute("DELETE FROM issues WHERE id=?", [id])?;
            return Ok(
                json!({"id":id,"kind":issue["kind"],"file_id":issue["file_id"],"deadline_id":issue["deadline_id"]}),
            );
        }
        "reply_to_issue" => {
            db.execute(
                "INSERT INTO issue_replies(id,issue_id,body,actor,created_at)
                VALUES(?,?,?,?,?)",
                params![uid(), id, body(args)?, actor, now()],
            )?;
        }
        "update_issue" => {
            let new_body = args.get("body").map(|_| body(args)).transpose()?;
            let new_status = args
                .get("status")
                .map(|_| status(text(args, "status")?))
                .transpose()?;
            let reanchor = args.get("segments").is_some() || args.get("range").is_some();
            ensure!(
                new_body.is_some()
                    || new_status.is_some()
                    || reanchor
                    || args.get("links").is_some(),
                "Choose an issue field to update."
            );
            if reanchor {
                let (rev, original) =
                    anchor(db, text(&issue, "kind")?, text(&issue, "file_id")?, args)?;
                let segments = original["segments"].as_array().cloned().unwrap_or_default();
                db.execute(
                    "UPDATE issues SET file_revision=?,segments=?,range=?,original=? WHERE id=?",
                    params![
                        rev,
                        serde_json::to_string(&segments)?,
                        original["range"].as_str(),
                        original.to_string(),
                        id
                    ],
                )?;
            }
            db.execute(
                "UPDATE issues SET body=coalesce(?,body),status=coalesce(?,status) WHERE id=?",
                params![new_body, new_status, id],
            )?;
        }
        _ => bail!("Unknown issue action"),
    }
    links(db, id, args)?;
    let changed = db.execute(
        "UPDATE issues SET revision=revision+1,updated_at=? WHERE id=? AND revision=?",
        params![now(), id, args["revision"].as_i64()],
    )?;
    ensure!(changed == 1, "Issue revision conflict");
    get(db, id, false)
}

pub fn handle(db: &Connection, action: &str, args: &Value, actor: &str) -> Result<Value> {
    match action {
        "list_issues" => Ok(Value::Array(read(db, args, None, false)?)),
        "get_issue_context" => context(db, args),
        "create_issue" => create(db, args, actor),
        "reply_to_issue" | "update_issue" | "delete_issue" => change(db, action, args, actor),
        _ => bail!("Unknown issue action"),
    }
}

fn for_suggestion(db: &Connection, id: &str, kind: &str, file_id: &str) -> Result<Value> {
    let issue = get(db, id, false)?;
    ensure!(
        issue["kind"] == kind && issue["file_id"] == file_id,
        "Issue belongs to a different file."
    );
    ensure!(
        issue["status"] != "resolved",
        "Reopen the resolved issue before suggesting edits."
    );
    ensure!(
        issue["stale"] == false,
        "Issue selection is stale. Re-anchor it before suggesting an edit."
    );
    Ok(issue)
}

pub fn check_suggestion(db: &Connection, id: &str, kind: &str, file_id: &str) -> Result<()> {
    for_suggestion(db, id, kind, file_id).map(|_| ())
}

pub fn check_selection(
    db: &Connection,
    id: &str,
    block_id: &str,
    from: i64,
    to: i64,
) -> Result<()> {
    let issue = get(db, id, false)?;
    let segments = parts(&issue["segments"])?;
    ensure!(
        segments.is_empty()
            || segments.iter().any(|s| {
                s["block_id"] == block_id
                    && s["start"].as_i64().is_none_or(|a| a <= from)
                    && s["end"].as_i64().is_none_or(|b| to <= b)
            }),
        "Proposed replacement falls outside the issue selection."
    );
    Ok(())
}

pub fn check_sheet(db: &Connection, id: &str, sheet_id: &str, changes: &Value) -> Result<()> {
    let issue = for_suggestion(db, id, "sheet", sheet_id)?;
    if let Some(range) = issue["range"].as_str() {
        let (top, left, bottom, right) = sheets::bounds(range)?;
        for key in changes.as_object().context("Expected cells")?.keys() {
            let (row, col, _, _) = sheets::bounds(key)?;
            ensure!(
                (top..=bottom).contains(&row) && (left..=right).contains(&col),
                "Proposed change at {key} falls outside this issue’s range."
            );
        }
    }
    Ok(())
}
