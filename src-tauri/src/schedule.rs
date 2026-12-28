//! Calendar, projects and reminder queue. All writes share the caller's transaction.
use anyhow::{anyhow, bail, ensure, Context, Result};
use chrono::{
    DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone,
    Utc,
};
use chrono_tz::Tz;
use rusqlite::{params, params_from_iter, types::Value as Sql, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS projects(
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
        END;",
    )?;
    Ok(())
}

fn required<'a>(args: &'a Value, field: &str) -> Result<&'a str> {
    args[field]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .with_context(|| format!("{field} is required"))
}

fn uuid() -> String {
    Uuid::new_v4().to_string()
}

fn project(row: &Row<'_>) -> rusqlite::Result<Value> {
    Ok(
        json!({"id":row.get::<_,String>(0)?, "name":row.get::<_,String>(1)?, "color":row.get::<_,String>(2)?}),
    )
}

pub fn projects(db: &Connection) -> Result<Value> {
    let mut stmt = db.prepare_cached("SELECT id,name,color FROM projects ORDER BY name")?;
    let rows = stmt
        .query_map([], project)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

pub fn project_list(db: &Connection, counts: bool) -> Result<Value> {
    if !counts {
        return projects(db);
    }
    // Count memberships in one index scan. Subtract only the items hidden
    // by trash instead of opening every research note and source in the
    // catalog. Sheets remain visible even when their deadline is in trash.
    let mut stmt = db.prepare_cached(
        "WITH trash(id) AS (SELECT id FROM deadlines WHERE status='trashed'),
         hidden(kind,id) AS (
           SELECT 'deadline',id FROM trash
           UNION ALL SELECT 'entity',entity_id FROM entity_trash
           UNION ALL SELECT 'document',d.id FROM trash t CROSS JOIN documents d ON d.deadline_id=t.id
           UNION ALL SELECT 'note',n.id FROM trash t CROSS JOIN research_notes n ON n.deadline_id=t.id
           UNION ALL SELECT 'issue',i.id FROM trash t CROSS JOIN documents d ON d.deadline_id=t.id
             CROSS JOIN issues i ON i.kind='document' AND i.file_id=d.id
         ),
         removed AS (
           SELECT m.project_id,count(*) n FROM hidden h CROSS JOIN project_items m
             ON m.kind=h.kind AND m.item_id=h.id GROUP BY m.project_id
         ),
         totals AS (SELECT project_id,count(*) n FROM project_items GROUP BY project_id)
         SELECT p.id,p.name,p.color,coalesce(t.n,0)-coalesce(r.n,0)
         FROM projects p LEFT JOIN totals t ON t.project_id=p.id
         LEFT JOIN removed r ON r.project_id=p.id ORDER BY p.name"
    )?;
    let rows = stmt.query_map([], |row| {
        let mut item = project(row)?;
        item["item_count"] = json!(row.get::<_, i64>(3)?);
        Ok(item)
    })?;
    Ok(Value::Array(rows.collect::<rusqlite::Result<_>>()?))
}

fn save_project(db: &Connection, args: &Value) -> Result<Value> {
    let name = required(args, "name")?;
    let color = required(args, "color")?;
    ensure!(
        color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|b| b.is_ascii_hexdigit()),
        "Color must be a six-digit hex code, e.g. #167768"
    );
    let result = if args.get("id").is_some() {
        db.query_row(
            "UPDATE projects SET name=?1,color=?2 WHERE id=?3 RETURNING id,name,color",
            params![name, color, required(args, "id")?],
            project,
        )
    } else {
        db.query_row(
            "INSERT INTO projects VALUES(?1,?2,?3) RETURNING id,name,color",
            params![uuid(), name, color],
            project,
        )
    };
    result.context("Project missing or name already in use")
}

fn project_id(db: &Connection, name: Option<&str>) -> Result<String> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok("personal".into());
    };
    let id = db
        .query_row("SELECT id FROM projects WHERE name=?", [name], |r| r.get(0))
        .optional()?;
    if let Some(id) = id {
        return Ok(id);
    }
    let id = uuid();
    db.execute(
        "INSERT INTO projects VALUES(?1,?2,'#4675A4')",
        params![id, name],
    )?;
    Ok(id)
}

fn system_zone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

fn date(s: &str) -> Result<NaiveDate> {
    let day = NaiveDate::parse_from_str(s, "%Y-%m-%d").context("Expected YYYY-MM-DD")?;
    ensure!(day.to_string() == s && s.len() == 10, "Expected YYYY-MM-DD");
    Ok(day)
}

fn resolve(zone: Tz, local: NaiveDateTime) -> Result<DateTime<Utc>> {
    match zone.from_local_datetime(&local) {
        LocalResult::Single(dt) => Ok(dt.to_utc()),
        LocalResult::None => {
            bail!("{local} does not exist in {zone}. Choose a different local time.")
        }
        LocalResult::Ambiguous(..) => {
            bail!("{local} is ambiguous in {zone}. Choose a different local time.")
        }
    }
}

// A date-only deadline stays a date. 09:00 is only a basis for relative reminders.
fn due_time(local: &str, timezone: &str) -> Result<(Option<String>, DateTime<Utc>)> {
    let zone: Tz = timezone
        .parse()
        .context("Expected an IANA time zone, e.g. Europe/Paris")?;
    if local.len() == 10 {
        return Ok((
            None,
            resolve(zone, date(local)?.and_hms_opt(9, 0, 0).unwrap())?,
        ));
    }
    let format = "%Y-%m-%dT%H:%M";
    let naive = NaiveDateTime::parse_from_str(local, format)
        .context("Expected YYYY-MM-DD or YYYY-MM-DDTHH:MM")?;
    ensure!(
        local.len() == 16 && naive.format(format).to_string() == local,
        "Expected YYYY-MM-DDTHH:MM"
    );
    let instant = resolve(zone, naive)?;
    Ok((
        Some(instant.to_rfc3339_opts(SecondsFormat::Secs, true)),
        instant,
    ))
}

fn instant(s: &str) -> Result<i64> {
    Ok(DateTime::parse_from_rfc3339(s)
        .context("Expected RFC3339 with an explicit UTC offset")?
        .timestamp_millis())
}

fn stamp(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .expect("validated timestamp")
        .to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum Reminder {
    Relative { before_minutes: i64 },
    Absolute { at: String },
}

impl Reminder {
    fn time(&self, anchor: DateTime<Utc>) -> Result<i64> {
        match self {
            Self::Relative { before_minutes } => {
                ensure!(*before_minutes >= 0, "before_minutes cannot be negative");
                let delta =
                    Duration::try_minutes(*before_minutes).context("Reminder offset too large")?;
                Ok(anchor
                    .checked_sub_signed(delta)
                    .context("Reminder out of range")?
                    .timestamp_millis())
            }
            Self::Absolute { at } => instant(at),
        }
    }
}

#[derive(Deserialize)]
struct Deadline {
    title: String,
    due_local: String,
    #[serde(default = "system_zone")]
    timezone: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    word_target: i64,
    project: Option<String>,
    priority: Option<String>,
    status: Option<String>,
    reminders: Option<Vec<Reminder>>,
}

fn status_valid(s: &str) -> bool {
    matches!(s, "open" | "archived" | "completed" | "trashed")
}

pub(super) const SELECT: &str = "SELECT d.id,d.title,d.description,p.name,p.color,d.due_local,d.timezone,
    d.due_utc,d.status,d.priority,d.word_target,d.revision,d.reminders,doc.word_count,d.updated_at
    FROM deadlines d JOIN projects p ON p.id=d.project_id JOIN documents doc ON doc.deadline_id=d.id";

pub(super) fn deadline(row: &Row<'_>) -> rusqlite::Result<Value> {
    let id: String = row.get(0)?;
    let text = |i: usize| row.get::<_, String>(i);
    let number = |i: usize| row.get::<_, i64>(i);
    let reminders: Value = serde_json::from_str(&text(12)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(12, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(json!({
        "id":id, "document_id":id, "title":text(1)?, "description":text(2)?, "project":text(3)?,
        "color":text(4)?, "due_local":text(5)?, "timezone":text(6)?, "due_utc":row.get::<_,Option<String>>(7)?,
        "status":text(8)?, "priority":text(9)?, "word_target":number(10)?, "revision":number(11)?,
        "reminders":reminders, "word_count":number(13)?, "updated_at":text(14)?
    }))
}

fn get(db: &Connection, id: &str) -> Result<Value> {
    db.prepare_cached(&format!("{SELECT} WHERE d.id=?"))?
        .query_row([id], deadline)
        .optional()?
        .context("Deadline not found")
}

// Reconcile occurrences instead of resending an already delivered reminder on every edit.
fn reconcile(db: &Connection, id: &str, active: bool, times: &[i64], now: i64) -> Result<()> {
    // Keep retries and overdue alarms when editing unrelated fields. New
    // alarms whose time has already passed are intentionally skipped.
    let times = if active { times } else { &[] };
    db.prepare_cached(
        "DELETE FROM reminder_occurrences WHERE deadline_id=?1 AND status<>'delivered'
        AND at_ms NOT IN (SELECT value FROM json_each(?2))",
    )?
    .execute(params![id, serde_json::to_string(times)?])?;
    let mut insert = db.prepare_cached(
        "INSERT INTO reminder_occurrences(id,deadline_id,at_ms,next_ms)
        VALUES(?1,?2,?3,?3) ON CONFLICT(deadline_id,at_ms) DO NOTHING",
    )?;
    for &at in times {
        if at >= now {
            insert.execute(params![uuid(), id, at])?;
        }
    }
    Ok(())
}

fn save(db: &Connection, args: &Value, create: bool, actor: &str) -> Result<Value> {
    let input = if create {
        args.clone()
    } else {
        let id = required(args, "id")?;
        let current = get(db, id)?;
        if actor == "assistant" {
            ensure!(
                current["status"] == "open" && args.get("status").is_none_or(|s| s == "completed"),
                "MCP can edit or complete an open deadline. Only the owner can reopen it."
            );
        }
        ensure!(
            args["revision"] == current["revision"],
            "Revision conflict. Current revision is {}",
            current["revision"]
        );
        db.execute(
            "INSERT INTO deadline_history(deadline_id,revision,project_id,snapshot)
            SELECT id,revision,project_id,? FROM deadlines WHERE id=?",
            params![current.to_string(), id],
        )?;
        let mut merged = current;
        for (key, value) in args.as_object().context("Expected an object")? {
            merged[key] = value.clone();
        }
        merged
    };
    let conversion = create && !args["document_id"].is_null();
    let id = if conversion {
        required(args, "document_id")?.to_owned()
    } else if create {
        uuid()
    } else {
        required(&input, "id")?.to_owned()
    };
    let revision = if create {
        1
    } else {
        input["revision"].as_i64().context("Missing revision")? + 1
    };
    let item: Deadline =
        serde_json::from_value(input).context("Invalid deadline fields or reminder rules")?;
    let title = item.title.trim();
    ensure!(!title.is_empty(), "Title is required");
    ensure!(item.word_target >= 0, "word_target cannot be negative");
    let priority = item.priority.as_deref().unwrap_or("normal");
    ensure!(
        matches!(priority, "high" | "normal" | "low"),
        "Invalid priority"
    );
    let status = item.status.as_deref().unwrap_or("open");
    ensure!(
        status_valid(status) && (!create || status == "open"),
        "Invalid deadline status"
    );
    let (due, anchor) = due_time(&item.due_local, &item.timezone)?;
    let reminders = item.reminders.unwrap_or_else(|| {
        vec![
            Reminder::Relative {
                before_minutes: 1440,
            },
            Reminder::Relative {
                before_minutes: if due.is_some() { 120 } else { 0 },
            },
        ]
    });
    ensure!(reminders.len() <= 64, "Maximum 64 reminders per deadline");
    let times = reminders
        .iter()
        .map(|r| r.time(anchor))
        .collect::<Result<Vec<_>>>()?;
    let project = if conversion {
        // Treat the dialog's saved metadata as a precondition. A stale
        // dialog cannot change the document or create a new project.
        let mut draft = db.prepare_cached(
            "SELECT p.id FROM documents d JOIN projects p ON p.id=coalesce(d.project_id,'personal')
             WHERE d.id=?1 AND d.deadline_id IS NULL AND d.title=?2 AND d.word_target=?3
             AND p.name COLLATE BINARY=?4",
        )?;
        draft
            .query_row(
                params![id, item.title, item.word_target, item.project],
                |r| r.get(0),
            )
            .optional()?
            .context("Document changed or already scheduled. Reopen it and try again.")?
    } else {
        project_id(db, item.project.as_deref())?
    };
    let now = Utc::now().timestamp_millis();
    let rows = db.execute(
        "INSERT INTO deadlines(id,title,description,project_id,due_local,timezone,due_utc,
            status,priority,word_target,revision,reminders,updated_at,trashed_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
         ON CONFLICT(id) DO UPDATE SET title=?2,description=?3,project_id=?4,due_local=?5,
            timezone=?6,due_utc=?7,status=?8,priority=?9,word_target=?10,revision=?11,reminders=?12,
            updated_at=?13,trashed_at=CASE WHEN ?8='trashed' THEN coalesce(trashed_at,?14) END
         WHERE deadlines.revision=?11-1",
        params![
            id,
            title,
            item.description,
            project,
            item.due_local,
            item.timezone,
            due,
            status,
            priority,
            item.word_target,
            revision,
            serde_json::to_string(&reminders)?,
            stamp(now),
            (status == "trashed").then_some(now)
        ],
    )?;
    ensure!(rows == 1, "Revision conflict");
    if conversion {
        // Only the live associations change. Immutable blocks, revisions,
        // evidence and pending suggestions keep their original identities.
        let linked = db.execute(
            "UPDATE documents SET deadline_id=id,project_id=coalesce(project_id,?2)
             WHERE id=?1 AND deadline_id IS NULL",
            params![id, project],
        )?;
        ensure!(linked == 1, "This document already has a deadline");
        db.execute(
            "UPDATE research_notes SET deadline_id=?1,project_id=coalesce(project_id,?2)
             WHERE document_id=?1 AND deadline_id IS NULL",
            params![id, project],
        )?;
        // Revision zero records that the draft predates the first schedule.
        db.execute(
            "INSERT INTO deadline_history(deadline_id,revision,project_id,snapshot) VALUES(?,0,?,?)",
            params![id, project, json!({"document_id":id}).to_string()],
        )?;
    } else if create {
        crate::writing::create(db, &id)?;
    }
    reconcile(db, &id, status == "open", &times, now)?;
    get(db, &id)
}

// Undo is a new revision, never a rewind of the document or its research.
pub fn undo(db: &Connection, id: &str, revision: i64) -> Result<Value> {
    ensure!(revision >= 1, "Invalid revision");
    let mut input = if revision == 1 {
        ensure!(
            !db.prepare_cached(
                "SELECT 1 FROM deadline_history WHERE deadline_id=? AND revision=0"
            )?
            .exists([id])?,
            "Undo would put an existing draft in the trash. Its deadline has been kept."
        );
        json!({"id":id,"status":"trashed"})
    } else {
        let (snapshot,project): (String,String) = db.query_row(
            "SELECT h.snapshot,p.name FROM deadline_history h JOIN projects p ON p.id=h.project_id
            WHERE h.deadline_id=? AND h.revision=?",params![id,revision-1],|r|Ok((r.get(0)?,r.get(1)?)))
            .optional()?.context("No prior schedule found")?;
        let mut previous: Value = serde_json::from_str(&snapshot)?;
        previous["project"] = json!(project);
        previous
    };
    input["revision"] = json!(revision);
    save(db, &input, false, "user")
}

pub fn purge(db: &Connection) -> Result<usize> {
    Ok(db.execute(
        "DELETE FROM deadlines WHERE status='trashed' AND trashed_at<=?",
        [(Utc::now() - Duration::days(30)).timestamp_millis()],
    )?)
}

// FTS5 trigram indexes literal substrings, including punctuation. Shorter terms
// have no trigrams, so only those terms fall back to a scan.
fn search_clause(query: &str, title_only: bool) -> (&'static str, String) {
    if query.chars().count() < 3 {
        let test = if title_only {
            "instr(lower(d.title),lower(?1))>0"
        } else {
            "(instr(lower(d.title),lower(?1))>0 OR instr(lower(d.description),lower(?1))>0)"
        };
        (test, query.to_owned())
    } else {
        let field = if title_only { "title:" } else { "" };
        (
            "d.rowid IN (SELECT rowid FROM deadline_search WHERE deadline_search MATCH ?1)",
            format!("{field}\"{}\"", query.replace('"', "\"\"")),
        )
    }
}

pub fn search(db: &Connection, query: &str) -> Result<Vec<Value>> {
    let (clause, term) = search_clause(query.trim(), false);
    let mut stmt=db.prepare_cached(&format!("SELECT d.id,d.title,substr(d.description,1,180)
        FROM deadlines d WHERE {clause} AND d.status<>'trashed' ORDER BY d.updated_at DESC LIMIT 25"))?;
    let result = stmt
        .query_map([term], |r| {
            Ok(
                json!({"kind":"deadline","deadline_id":r.get::<_,String>(0)?,
        "title":r.get::<_,String>(1)?,"snippet":r.get::<_,String>(2)?}),
            )
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(result)
}

fn list(db: &Connection, args: &Value) -> Result<Value> {
    let mut sql = String::from(SELECT);
    sql.push_str(" WHERE ");
    let mut values: Vec<Sql> = Vec::new();
    if let Some(query) = args["query"]
        .as_str()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    {
        let (clause, term) = search_clause(query, true);
        sql.push_str(clause);
        sql.push_str(" AND ");
        values.push(term.into());
    }
    let status = args["status"].as_str().unwrap_or("open");
    if status == "all" {
        sql.push_str("d.status<>'trashed'");
    } else {
        ensure!(status_valid(status), "Invalid status");
        sql.push_str("d.status=?");
        values.push(status.to_string().into());
    }
    if let Some(name) = args["project"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sql.push_str(" AND p.name=?");
        values.push(name.to_string().into());
    }
    if let Some(from) = args["from"].as_str() {
        date(from)?;
        sql.push_str(" AND d.due_local>=?");
        values.push(from.to_string().into());
    }
    if let Some(to) = args["to"].as_str() {
        date(to)?;
        sql.push_str(" AND d.due_local<=?");
        values.push(format!("{to}T23:59").into());
    }
    match args["sort"].as_str().unwrap_or("due") {
        "due" => sql.push_str(" ORDER BY d.due_local,d.id"),
        "recent" => sql
            .push_str(" ORDER BY max(julianday(doc.updated_at),julianday(d.updated_at)) DESC,d.id"),
        _ => bail!("Expected due or recent sort"),
    }
    sql.push_str(" LIMIT ? OFFSET ?");
    values.push(args["limit"].as_i64().unwrap_or(100).clamp(1, 1000).into());
    values.push(args["offset"].as_i64().unwrap_or(0).max(0).into());
    let mut stmt = db.prepare_cached(&sql)?;
    let rows = stmt
        .query_map(params_from_iter(values), deadline)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

const SESSION_SELECT:&str="SELECT s.id,d.id,d.title,s.start_ms,s.end_ms,p.name,p.color,d.status
    FROM work_sessions s CROSS JOIN deadlines d ON d.id=s.deadline_id JOIN projects p ON p.id=d.project_id";

fn session(r: &Row<'_>) -> rusqlite::Result<Value> {
    let text = |i: usize| r.get::<_, String>(i);
    Ok(
        json!({"id":text(0)?,"deadline_id":text(1)?,"title":text(2)?,
        "start":stamp(r.get(3)?),"end":stamp(r.get(4)?),"project":text(5)?,
        "color":text(6)?,"status":text(7)?}),
    )
}

fn schedule_session(db: &Connection, args: &Value) -> Result<Value> {
    let start = instant(required(args, "start")?)?;
    let end = instant(required(args, "end")?)?;
    ensure!(start < end, "Session must end after its start");
    let id = uuid();
    let rows = db.execute(
        "INSERT INTO work_sessions(id,deadline_id,start_ms,end_ms)
        SELECT ?1,id,?2,?3 FROM deadlines WHERE id=?4 AND status='open'",
        params![id, start, end, required(args, "deadline_id")?],
    )?;
    ensure!(rows == 1, "Choose an open deadline");
    Ok(db.query_row(&format!("{SESSION_SELECT} WHERE s.id=?"), [id], session)?)
}

fn sessions(db: &Connection, args: &Value) -> Result<Value> {
    let zone: Tz = system_zone().parse()?;
    let first = date(required(args, "from")?)?;
    let last = date(required(args, "to")?)?;
    ensure!(first <= last, "Invalid calendar range");
    let midnight = |day: NaiveDate| -> Result<i64> {
        let naive = day.and_hms_opt(0, 0, 0).unwrap();
        // In zones advancing at midnight the first valid instant can be 01:00.
        for minute in 0..=1440 {
            if let Some(start) = zone
                .from_local_datetime(&(naive + Duration::minutes(minute)))
                .earliest()
            {
                return Ok(start.timestamp_millis());
            }
        }
        bail!("Could not resolve calendar range in {zone}")
    };
    let from = midnight(first)?;
    let to = midnight(last.succ_opt().context("Invalid date")?)?;
    let mut stmt = db.prepare_cached(&format!(
        "{SESSION_SELECT} WHERE s.start_ms<? AND s.end_ms>?
        AND d.status IN ('open','completed') ORDER BY s.start_ms,s.id"
    ))?;
    let rows = stmt
        .query_map(params![to, from], session)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

fn reminders(db: &Connection, args: &Value) -> Result<Value> {
    let id = args["deadline_id"].as_str();
    // CROSS JOIN keeps SQLite on the time-ordered occurrence index instead
    // of scanning every open deadline before applying the page limit.
    let filter = if id.is_some() {
        " AND r.deadline_id=?3"
    } else {
        ""
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT r.id,d.id,d.title,r.at_ms,r.status
        FROM reminder_occurrences r CROSS JOIN deadlines d ON r.deadline_id=d.id
        WHERE r.status IN ('pending','failed') AND d.status='open'{filter}
        ORDER BY r.at_ms,r.id LIMIT ?1 OFFSET ?2",
    ))?;
    let mut params: Vec<Sql> = vec![
        args["limit"]
            .as_i64()
            .map(|n| n.clamp(1, 1000))
            .unwrap_or(-1)
            .into(),
        args["offset"].as_i64().unwrap_or(0).max(0).into(),
    ];
    if let Some(id) = id {
        params.push(id.to_string().into());
    }
    let rows = stmt
        .query_map(params_from_iter(params), |r| {
            Ok(
                json!({"id":r.get::<_,String>(0)?, "deadline_id":r.get::<_,String>(1)?,
        "title":r.get::<_,String>(2)?,"at":stamp(r.get(3)?),"status":r.get::<_,String>(4)?}),
            )
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

// Match the dashboard's Monday-first grid, including the leading and trailing
// days in adjacent months. Seek the last open deadline per day directly in
// deadlines_by_due, without transferring hundreds of unused draft records.
fn month_dots(db: &Connection, month: &str) -> Result<Value> {
    let mut stmt = db.prepare_cached(
        "WITH RECURSIVE grid(day) AS (
          SELECT date(?1,'-6 days','weekday 1')
          UNION ALL SELECT date(day,'+1 day') FROM grid
          WHERE day < date(?1,'+1 month','-1 day','weekday 0')
        )
        SELECT day,(
          SELECT p.color FROM deadlines d JOIN projects p ON p.id=d.project_id
          WHERE d.status='open' AND d.due_local BETWEEN day AND day||'T23:59'
          ORDER BY d.due_local DESC,d.id DESC LIMIT 1
        ) FROM grid",
    )?;
    let mut rows = stmt.query([month])?;
    let mut dots = serde_json::Map::new();
    while let Some(row) = rows.next()? {
        if let Some(color) = row.get::<_, Option<String>>(1)? {
            dots.insert(row.get(0)?, Value::String(color));
        }
    }
    Ok(Value::Object(dots))
}

pub fn today(db: &Connection, args: &Value, dots_only: bool) -> Result<Value> {
    let day = required(args, "today")?;
    let current = date(day)?;
    let selected = args["month"]
        .as_str()
        .map(date)
        .transpose()?
        .unwrap_or(current);
    let month = selected.with_day(1).context("Invalid month")?.to_string();
    let mut result = json!({"day":day,"month":month});
    result["dots"] = month_dots(db, &month)?;
    if dots_only {
        return Ok(result);
    }
    let items = list(db, &json!({"limit":8}))?;
    let open = items[0].is_object();
    result["initialized"] = json!(
        open || db
            .prepare_cached("SELECT 1 FROM deadlines WHERE status IN ('completed','archived')")?
            .exists([])?
    );
    result["items"] = items;
    result["alarms"] = reminders(db, &json!({"limit":4}))?;
    result["sessions"] = sessions(db, &json!({"from":day,"to":day}))?;
    result["recent"] = Value::Null;
    if open {
        if let Some(id) = args["resume"].as_str() {
            result["recent"] = db
                .prepare_cached(&format!("{SELECT} WHERE d.id=? AND d.status='open'"))?
                .query_row([id], deadline)
                .optional()?
                .unwrap_or(Value::Null);
        }
        if result["recent"].is_null() {
            result["recent"] = list(db, &json!({"sort":"recent","limit":1}))?[0].take();
        }
    }
    Ok(result)
}

pub fn dispatch(db: &Connection, notify: &dyn Fn(&str, &str) -> bool) -> Result<i64> {
    dispatch_at(db, notify, Utc::now().timestamp_millis())
}

// The owner holds its exclusive service lock through the transaction. Collapse
// missed alerts for the same deadline after sleep and back off failed sends.
// Keep the indexed next_ms range scan first even on databases without ANALYZE.
fn dispatch_at(db: &Connection, notify: &dyn Fn(&str, &str) -> bool, now: i64) -> Result<i64> {
    let mut stmt = db.prepare_cached(
        "SELECT d.id,d.title,d.due_local,d.timezone
        FROM reminder_occurrences r CROSS JOIN deadlines d ON d.id=r.deadline_id
        WHERE r.status='pending' AND r.next_ms<=? AND d.status='open'
        GROUP BY d.id ORDER BY min(r.next_ms) LIMIT 32",
    )?;
    let batch = stmt
        .query_map([now], |r| {
            let text = |i: usize| r.get::<_, String>(i);
            Ok((text(0)?, text(1)?, text(2)?, text(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, title, local, zone) in batch {
        let body = format!("Due {} ({zone})", local.replace('T', " "));
        if notify(&title, &body) {
            db.execute(
                "UPDATE reminder_occurrences SET status='delivered'
                WHERE deadline_id=? AND status='pending' AND at_ms<=?",
                params![id, now],
            )?;
        } else {
            db.execute(
                "UPDATE reminder_occurrences SET
                next_ms=?1+(30000 << attempts), attempts=attempts+1,
                status=CASE WHEN attempts>=4 THEN 'failed' ELSE 'pending' END
                WHERE deadline_id=?2 AND status='pending' AND next_ms<=?1",
                params![now, id],
            )?;
        }
    }
    let next: Option<i64> = db.query_row(
        "SELECT min(next_ms) FROM reminder_occurrences WHERE status='pending'",
        [],
        |r| r.get(0),
    )?;
    Ok(next.map_or(3600, |time| ((time - now + 999) / 1000).max(1)))
}

pub fn handle(db: &Connection, action: &str, args: &Value, actor: &str) -> Result<Value> {
    match action {
        "list_deadlines" => list(db, args),
        "get_deadline" => get(db, required(args, "id")?),
        "create_deadline" => save(db, args, true, actor),
        "update_deadline" => save(db, args, false, actor),
        "save_project" => save_project(db, args),
        "list_reminders" => reminders(db, args),
        "schedule_work_session" => schedule_session(db, args),
        "list_work_sessions" => sessions(db, args),
        "delete_work_session" => {
            let rows = db.execute(
                "DELETE FROM work_sessions WHERE id=?",
                [required(args, "id")?],
            )?;
            ensure!(rows == 1, "Session not found");
            Ok(json!({}))
        }
        _ => Err(anyhow!("Unknown schedule command: {action}")),
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
