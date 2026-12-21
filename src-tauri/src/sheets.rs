//! A sparse sheet is a single revisioned record. Only explicit sheet reads
//! decode the potentially large grid. Formulas are stored verbatim as data.
use super::{files, issues, text};
use anyhow::{bail, ensure, Context, Result};
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MAX_CELLS: usize = 50_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_COLUMNS: usize = 100;
const MAX_ROWS: usize = 10_000;

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE sheets (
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
        );",
    )?;
    Ok(())
}

// Reject aliases (e.g. A01, +1) so a sheet has exactly one key per address.
fn decimal(raw: &str) -> Option<usize> {
    if !raw.as_bytes().iter().all(u8::is_ascii_digit) || (raw.len() > 1 && raw.starts_with('0')) {
        return None;
    }
    raw.parse().ok()
}

fn position(key: &str) -> Option<(usize, usize)> {
    let letters = key.bytes().take_while(u8::is_ascii_uppercase).count();
    if !(1..=2).contains(&letters) {
        return None;
    }
    let (column, row) = key.split_at(letters);
    let number = column
        .bytes()
        .fold(0, |n, c| n * 26 + usize::from(c - b'A' + 1));
    let row = decimal(row)?;
    (number <= MAX_COLUMNS && (1..=MAX_ROWS).contains(&row)).then_some((row, number))
}

/// Inclusive, one-based (first row, first column, last row, last column).
pub fn bounds(range: &str) -> Result<(usize, usize, usize, usize)> {
    let (start, end) = range.split_once(':').unwrap_or((range, range));
    let (y1, x1) = position(start).context("Invalid start cell. Use A1 through CV10000")?;
    let (y2, x2) = position(end).context("Invalid end cell. Use A1 through CV10000")?;
    ensure!(
        y1 <= y2 && x1 <= x2,
        "Range must run from top left to bottom right"
    );
    Ok((y1, x1, y2, x2))
}

fn validate_grid(db: &Connection, cells: &Value, widths: &Value, assistant: bool) -> Result<()> {
    let cells = cells.as_object().context("Expected a map of cells")?;
    ensure!(
        cells.len() <= MAX_CELLS,
        "A sheet can have at most 50,000 cells"
    );
    // Reject oversized raw payloads before allocating an escaped JSON copy.
    let mut raw_bytes = 0;
    for (key, value) in cells {
        ensure!(
            position(key).is_some(),
            "Invalid cell address. Use A1 through CV10000"
        );
        let cell = value.as_object().context("Expected a cell object")?;
        let raw = value["raw"]
            .as_str()
            .with_context(|| format!("Missing text at {key}"))?;
        raw_bytes += raw.len();
        ensure!(raw_bytes <= MAX_BYTES, "A sheet can be at most 4 MB");
        ensure!(
            raw.chars().count() <= 4096,
            "{key} exceeds 4,096 characters"
        );
        for (field, v) in cell {
            match field.as_str() {
                "raw" => (),
                "format" => ensure!(
                    matches!(
                        v.as_str(),
                        Some(
                            "general"
                                | "number"
                                | "currency"
                                | "percent"
                                | "accounting"
                                | "date"
                                | "integer"
                        )
                    ),
                    "Invalid format at {key}"
                ),
                "bold" | "italic" => ensure!(v.is_boolean(), "Invalid style at {key}"),
                "image" => {
                    ensure!(!assistant, "Only the user can attach an image");
                    files::validate_image(db, v)?;
                }
                _ => bail!("Unknown cell property at {key}"),
            }
        }
    }
    let widths = widths
        .as_object()
        .context("Expected a map of column widths")?;
    for (key, value) in widths {
        ensure!(
            decimal(key).is_some_and(|n| n < MAX_COLUMNS),
            "Invalid column index"
        );
        ensure!(
            value.as_f64().is_some_and(|w| (56.0..=480.0).contains(&w)),
            "Column width must be between 56 and 480 pixels"
        );
    }
    Ok(())
}

fn link(args: &Value) -> Result<Option<&str>> {
    match args.get("deadline_id") {
        None | Some(Value::Null) => Ok(None),
        _ => Ok(Some(text(args, "deadline_id")?)),
    }
}

const META: &str = "s.id, s.title, s.deadline_id, d.title, s.revision, s.updated_at";
const TABLE: &str = "sheets s LEFT JOIN deadlines d ON d.id=s.deadline_id";

fn meta(row: &Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_,String>(0)?,
        "title": row.get::<_,String>(1)?,
        "deadline_id": row.get::<_,Option<String>>(2)?,
        "deadline_title": row.get::<_,Option<String>>(3)?,
        "revision": row.get::<_,i64>(4)?,
        "updated_at": row.get::<_,String>(5)?,
    }))
}

fn get(db: &Connection, id: &str, grid: bool) -> Result<Value> {
    let columns = if grid { ", s.cells, s.widths" } else { "" };
    let mut stmt =
        db.prepare_cached(&format!("SELECT {META}{columns} FROM {TABLE} WHERE s.id=?"))?;
    let mut rows = stmt.query([id])?;
    let row = rows.next()?.context("Sheet not found")?;
    let mut sheet = meta(row)?;
    if grid {
        sheet["cells"] = serde_json::from_str(row.get_ref(6)?.as_str()?)?;
        sheet["widths"] = serde_json::from_str(row.get_ref(7)?.as_str()?)?;
    }
    Ok(sheet)
}

/// Values always belong to the displayed revision. A missing value is
/// unavailable, never a numeric 0 or a made-up result for a formula.
pub fn read(db: &Connection, id: &str, range: Option<&str>) -> Result<Value> {
    let rect = range.map(bounds).transpose()?;
    let mut stmt = db.prepare_cached(&format!(
        "SELECT {META}, s.cells, v.results FROM {TABLE}
         LEFT JOIN sheet_values v ON v.sheet_id=s.id AND v.revision=s.revision WHERE s.id=?"
    ))?;
    let mut rows = stmt.query([id])?;
    let row = rows.next()?.context("Sheet not found")?;
    let mut sheet = meta(row)?;
    let mut cells: serde_json::Map<String, Value> =
        serde_json::from_str(row.get_ref(6)?.as_str()?)?;
    if let Some((y1, x1, y2, x2)) = rect {
        cells.retain(|key, _| {
            position(key).is_some_and(|(y, x)| (y1..=y2).contains(&y) && (x1..=x2).contains(&x))
        });
    }
    let mut available = false;
    if let Some(json) = row
        .get_ref(7)?
        .as_str_or_null()?
        .filter(|_| !cells.is_empty())
    {
        let values: serde_json::Map<String, Value> = serde_json::from_str(json)?;
        for (key, value) in values {
            if let Some(cell) = cells.get_mut(&key) {
                cell["value"] = value;
                available = true;
            }
        }
    }
    sheet["values_available"] = json!(available);
    sheet["cells"] = Value::Object(cells);
    Ok(sheet)
}

fn cache(
    db: &Connection,
    id: &str,
    revision: i64,
    cells: &Value,
    values: Option<&Value>,
) -> Result<()> {
    if let Some(values) = values {
        let map = values
            .as_object()
            .context("Expected a map of computed cell values")?;
        let mut bytes = 0;
        for (key, value) in map {
            ensure!(cells.get(key).is_some(), "No cell at {key}");
            ensure!(
                value.is_boolean() || value.is_number() || value.is_string(),
                "Invalid result at {key}"
            );
            bytes += value.as_str().map_or(0, str::len);
        }
        // Computed text can be much larger than its source formulas. Never
        // fail a grid save just because its optional result cache is too big.
        if bytes <= 2 * MAX_BYTES {
            let results = serde_json::to_string(values)?;
            if results.len() <= 2 * MAX_BYTES {
                db.execute(
                    "INSERT INTO sheet_values(sheet_id,revision,results) VALUES(?,?,?)
                     ON CONFLICT(sheet_id) DO UPDATE SET revision=excluded.revision, results=excluded.results
                     WHERE revision!=excluded.revision OR results!=excluded.results",
                    params![id, revision, results],
                )?;
                return Ok(());
            }
        }
    }
    db.execute("DELETE FROM sheet_values WHERE sheet_id=?", [id])?;
    Ok(())
}

fn list(db: &Connection, args: &Value) -> Result<Value> {
    let deadline = link(args)?;
    let project = args["project_id"].as_str();
    let mut filter = String::new();
    let mut values = Vec::new();
    if let Some(id) = deadline {
        filter.push_str(" WHERE s.deadline_id=?");
        values.push(id);
    }
    if let Some(id) = project {
        filter.push_str(if deadline.is_some() {
            " AND "
        } else {
            " WHERE "
        });
        filter.push_str(
            "s.id IN (SELECT item_id FROM project_items WHERE project_id=? AND kind='sheet')",
        );
        values.push(id);
    }
    let mut stmt = db.prepare_cached(&format!(
        "SELECT {META}, (SELECT COUNT(*) FROM sheet_suggestions p WHERE p.sheet_id=s.id)
         FROM {TABLE} {filter} ORDER BY s.updated_at DESC, s.id"
    ))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(values), |row| {
            let mut value = meta(row)?;
            let pending: i64 = row.get(6)?;
            if pending > 0 {
                value["pending"] = json!(pending);
            }
            Ok(value)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

fn revision(args: &Value) -> Result<i64> {
    args["revision"]
        .as_i64()
        .filter(|n| *n > 0)
        .context("Sheet revision is required")
}

fn check_change(db: &Connection, id: &str, changed: usize) -> Result<()> {
    if changed == 0 {
        let current = db
            .query_row("SELECT revision FROM sheets WHERE id=?", [id], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .context("Sheet not found")?;
        bail!("Revision conflict. The sheet is now at revision {current}. Reload before editing.");
    }
    Ok(())
}

// Assistant retries can arrive with a different operation ID. Never insert
// a second sheet under the same title in the same deadline or standalone list.
fn existing(
    db: &Connection,
    title: &str,
    deadline: Option<&str>,
    project: Option<&str>,
    cells: &Value,
) -> Result<Option<Value>> {
    let mut stmt = db.prepare_cached("SELECT id,title FROM sheets WHERE deadline_id IS ?1
        AND (?2 IS NULL OR id IN (SELECT item_id FROM project_items WHERE project_id=?2 AND kind='sheet'))")?;
    let title = title.to_lowercase();
    let mut rows = stmt.query(params![deadline, project])?;
    let mut duplicate = false;
    while let Some(row) = rows.next()? {
        if row.get_ref(1)?.as_str()?.trim().to_lowercase() == title {
            duplicate = true;
            let sheet = get(db, row.get_ref(0)?.as_str()?, true)?;
            if &sheet["cells"] == cells {
                return Ok(Some(sheet));
            }
        }
    }
    ensure!(
        !duplicate,
        "A sheet with this title already exists. Read it and propose an edit."
    );
    Ok(None)
}

fn save(db: &Connection, args: &Value, create: bool, assistant: bool) -> Result<Value> {
    let title = text(args, "title")?.trim();
    ensure!(title.len() <= MAX_BYTES, "A sheet can be at most 4 MB");
    let deadline = link(args)?;
    if let Some(id) = deadline {
        ensure!(
            db.prepare_cached("SELECT 1 FROM deadlines WHERE id=?")?
                .exists([id])?,
            "Deadline not found"
        );
    }
    if !create {
        ensure!(
            args.get("deadline_id").is_some(),
            "Missing deadline_id. Use null for an unlinked sheet"
        );
        ensure!(
            args.get("cells").is_some() && args.get("widths").is_some(),
            "Saving requires all cells and widths"
        );
    }
    let empty = json!({});
    let grid = args.get("cells").unwrap_or(&empty);
    let widths = args.get("widths").unwrap_or(&empty);
    validate_grid(db, grid, widths, assistant)?;
    let cells = serde_json::to_string(grid)?;
    let widths = serde_json::to_string(widths)?;
    // Count the serialized bytes, including multibyte text and JSON escaping.
    let overhead =
        serde_json::to_vec(&json!({"title":title,"deadline_id":deadline,"cells":{},"widths":{}}))?
            .len()
            - 4;
    ensure!(
        overhead + cells.len() + widths.len() <= MAX_BYTES,
        "A sheet can be at most 4 MB"
    );
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);
    if create {
        if assistant {
            ensure!(args.get("cells").is_some(), "Missing cells");
            if let Some(sheet) = existing(db, title, deadline, args["project_id"].as_str(), grid)? {
                return Ok(sheet);
            }
        }
        let id = Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO sheets(id,title,deadline_id,revision,updated_at,cells,widths)
            VALUES(?,?,?,1,?,?,?)",
            params![id, title, deadline, now, cells, widths],
        )?;
        if let Some(values) = args.get("values") {
            cache(db, &id, 1, grid, Some(values))?;
        }
        get(db, &id, true)
    } else {
        let id = text(args, "id")?;
        let revision = revision(args)?;
        let changed = db.execute("UPDATE sheets SET title=?,deadline_id=?,updated_at=?,cells=?,widths=?,revision=revision+1
            WHERE id=? AND revision=?", params![title,deadline,now,cells,widths,id,revision])?;
        check_change(db, id, changed)?;
        cache(db, id, revision + 1, grid, args.get("values"))?;
        get(db, id, false)
    }
}

fn current(db: &Connection, args: &Value) -> Result<Value> {
    let sheet = get(db, text(args, "id")?, true)?;
    ensure!(
        sheet["revision"] == revision(args)?,
        "Revision conflict. Current sheet revision is {}. Read it again.",
        sheet["revision"]
    );
    Ok(sheet)
}

fn suggestion(
    id: &str,
    sheet_id: Option<&str>,
    revision: i64,
    changes: &Value,
    reason: &str,
    issue: Option<&str>,
) -> Value {
    let mut value = json!({"id":id,"revision":revision,"changes":changes,"reason":reason});
    if let Some(sheet) = sheet_id {
        value["sheet_id"] = json!(sheet);
    }
    if let Some(id) = issue {
        value["issue_id"] = json!(id);
    }
    value
}

fn propose(db: &Connection, args: &Value) -> Result<Value> {
    let sheet_id = text(args, "id")?;
    let changes = args["changes"]
        .as_object()
        .context("Expected a map of changes")?;
    ensure!(
        (1..=500).contains(&changes.len()),
        "Propose between 1 and 500 cell edits"
    );
    let reason = args
        .get("reason")
        .map_or(Some(""), Value::as_str)
        .context("Invalid reason")?;
    ensure!(
        reason.chars().count() <= 4096,
        "Reason exceeds 4,096 characters"
    );
    let sheet = current(db, args)?;
    let cells = &sheet["cells"];
    let mut originals = json!({});
    let mut patch = json!({});
    for (key, raw) in changes {
        ensure!(
            position(key).is_some(),
            "Invalid cell address. Use A1 through CV10000"
        );
        let value = raw.as_str().context("Cell changes must be text")?;
        ensure!(
            value.chars().count() <= 4096,
            "{key} exceeds 4,096 characters"
        );
        if cells[key]["raw"].as_str().unwrap_or("") != value {
            patch[key] = raw.clone();
            originals[key] = cells[key].clone();
        }
    }
    ensure!(patch != json!({}), "No changed cells in this proposal");
    let issue = if args["issue_id"].is_null() {
        None
    } else {
        Some(text(args, "issue_id")?)
    };
    if let Some(id) = issue {
        issues::check_sheet(db, id, sheet_id, &patch)?;
    }
    // Deduplicate retries even if the reason or operation ID changed.
    // A newer conflicting change gets its own proposal and original snapshot.
    patch.sort_all_objects();
    originals.sort_all_objects();
    let patch_json = serde_json::to_string(&patch)?;
    let original_json = serde_json::to_string(&originals)?;
    let digest = Sha256::new()
        .chain_update(&patch_json)
        .chain_update(&original_json)
        .chain_update(issue.unwrap_or_default())
        .finalize();
    let signature = format!("{digest:x}");
    if let Some((id, rev, why)) = db
        .query_row(
            "SELECT id,revision,reason FROM sheet_suggestions WHERE sheet_id=? AND fingerprint=?",
            params![sheet_id, signature],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
    {
        return Ok(suggestion(&id, Some(sheet_id), rev, &patch, &why, issue));
    }
    let id = Uuid::new_v4().to_string();
    let rev = revision(args)?;
    db.execute(
        "INSERT INTO sheet_suggestions(id,sheet_id,revision,changes,originals,reason,fingerprint,issue_id) VALUES(?,?,?,?,?,?,?,?)",
        params![id,sheet_id,rev,patch_json,original_json,reason,signature,issue],
    )?;
    Ok(suggestion(&id, Some(sheet_id), rev, &patch, reason, issue))
}

fn suggestions(db: &Connection, id: &str) -> Result<Value> {
    let mut stmt = db.prepare_cached(
        "SELECT id,revision,changes,reason,issue_id FROM sheet_suggestions WHERE sheet_id=? ORDER BY rowid",
    )?;
    let mut rows = stmt.query([id])?;
    let mut pending = Vec::new();
    while let Some(row) = rows.next()? {
        let changes: Value = serde_json::from_str(row.get_ref(2)?.as_str()?)?;
        pending.push(suggestion(
            row.get_ref(0)?.as_str()?,
            None,
            row.get(1)?,
            &changes,
            row.get_ref(3)?.as_str()?,
            row.get_ref(4)?.as_str_or_null()?,
        ));
    }
    Ok(Value::Array(pending))
}

fn review(db: &Connection, args: &Value) -> Result<Value> {
    let id = text(args, "id")?;
    let proposal = text(args, "suggestion_id")?;
    let accept = args["accept"]
        .as_bool()
        .context("accept must be a boolean")?;
    let mut sheet = current(db, args)?;
    let (changes, originals, issue) = db
        .query_row(
            "DELETE FROM sheet_suggestions WHERE id=? AND sheet_id=?
             RETURNING changes,originals,issue_id",
            params![proposal, id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?
        .context("Pending suggestion not found")?;
    if !accept {
        return Ok(sheet);
    }
    // The surrounding Store transaction rolls back the removal above on
    // any error. Other cells, metadata, styles and pictures stay untouched.
    let changes: Value = serde_json::from_str(&changes)?;
    if let Some(issue) = issue {
        issues::check_sheet(db, &issue, id, &changes)?;
    }
    let Value::Object(changes) = changes else {
        bail!("Invalid pending sheet edit.")
    };
    let originals: Value = serde_json::from_str(&originals)?;
    let cells = sheet["cells"]
        .as_object_mut()
        .context("Invalid sheet cells")?;
    for (key, raw) in changes {
        let original = &originals[&key];
        ensure!(
            cells.get(&key).unwrap_or(&Value::Null) == original,
            "Edit conflict at {key}. The cell changed since this suggestion. Ask for a fresh edit."
        );
        if raw == "" && original.as_object().is_none_or(|cell| cell.len() == 1) {
            cells.remove(&key);
        } else {
            cells.entry(key).or_insert(Value::Null)["raw"] = raw;
        }
    }
    if let Some(values) = args.get("values") {
        sheet["values"] = values.clone();
    }
    let meta = save(db, &sheet, false, false)?;
    sheet.as_object_mut().unwrap().remove("values");
    sheet["revision"] = meta["revision"].clone();
    sheet["updated_at"] = meta["updated_at"].clone();
    Ok(sheet)
}

pub fn handle(db: &Connection, action: &str, args: &Value, actor: &str) -> Result<Value> {
    let assistant = actor == "assistant";
    if assistant {
        let allowed: &[&str] = match action {
            "list_sheets" => &["deadline_id", "project_id"],
            "read_sheet" => &["id", "range"],
            "create_sheet" => &[
                "entity_ids",
                "operation_id",
                "title",
                "deadline_id",
                "project_id",
                "cells",
            ],
            "propose_sheet_edit" => &[
                "operation_id",
                "id",
                "revision",
                "changes",
                "reason",
                "issue_id",
            ],
            _ => bail!("Tool not available to the assistant"),
        };
        for key in args.as_object().context("Expected an object")?.keys() {
            ensure!(
                allowed.contains(&key.as_str()),
                "Unsupported sheet field {key}"
            );
        }
    }
    match action {
        "list_sheets" => list(db, args),
        "get_sheet" => get(db, text(args, "id")?, true),
        "read_sheet" => read(
            db,
            text(args, "id")?,
            args.get("range")
                .map(|r| r.as_str().context("Expected a range"))
                .transpose()?,
        ),
        "create_sheet" => save(db, args, true, assistant),
        "save_sheet" => save(db, args, false, false),
        "cache_sheet_values" => {
            let sheet = current(db, args)?;
            cache(
                db,
                text(args, "id")?,
                revision(args)?,
                &sheet["cells"],
                Some(&args["values"]),
            )?;
            Ok(json!({}))
        }
        "propose_sheet_edit" if assistant => propose(db, args),
        "list_sheet_suggestions" => suggestions(db, text(args, "id")?),
        "review_sheet_suggestion" => review(db, args),
        "delete_sheet" => {
            let id = text(args, "id")?;
            let changed = db.execute(
                "DELETE FROM sheets WHERE id=? AND revision=?",
                params![id, revision(args)?],
            )?;
            check_change(db, id, changed)?;
            Ok(json!({}))
        }
        _ => bail!("Unknown sheet action"),
    }
}

pub fn search(db: &Connection, query: &str) -> Result<Vec<Value>> {
    let mut stmt = db.prepare_cached(&format!(
        "SELECT s.id, s.title, s.deadline_id, d.title FROM {TABLE}
         WHERE instr(lower(s.title),lower(?)) > 0 ORDER BY s.updated_at DESC, s.id LIMIT 25"
    ))?;
    let hits = stmt
        .query_map([query], |row| {
            Ok(json!({
                "kind":"Sheet",
                "sheet_id": row.get::<_,String>(0)?,
                "title": row.get::<_,String>(1)?,
                "deadline_id": row.get::<_,Option<String>>(2)?,
                "snippet": row.get::<_,Option<String>>(3)?.unwrap_or_default()
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(hits)
}
