//! Both the desktop UI and the optional web host use this service. The MCP
//! adapter is a client of the running service and never opens the database.
mod bridge;
mod files;
mod issues;
mod projects;
mod schedule;
mod sheets;
pub mod sources;
mod writing;

use anyhow::{bail, ensure, Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use tokio::sync::broadcast;

pub use bridge::{remote_call, start_bridge};

pub fn data_dir() -> PathBuf {
    std::env::var_os("TAURIS_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            directories::BaseDirs::new()
                .expect("No user home directory")
                .data_local_dir()
                .join(if cfg!(windows) {
                    "TaurisData"
                } else {
                    "Tauris"
                })
        })
}

pub struct Store {
    // WAL lets lookups proceed while long saves are in flight. Only one
    // connection has write access. Restore holds both in writer-first order.
    db: Mutex<Connection>,
    reader: Mutex<Connection>,
    dir: PathBuf,
    changes: broadcast::Sender<Value>,
    _lock: File,
    pub(crate) assistant_enabled: std::sync::atomic::AtomicBool,
    last_call: std::sync::atomic::AtomicI64,
}

const READ: &[&str] = &[
    "read_project",
    "list_items",
    "get_connections",
    "get_document",
    "list_issues",
    "get_issue_context",
    "list_sources",
    "read_source",
    "read_source_image",
    "search_sources",
    "read_source_chunk",
    "export_source",
    "get_context",
    "list_deadlines",
    "get_deadline",
    "list_work_sessions",
    "list_reminders",
    "list_sheets",
    "get_sheet",
    "read_sheet",
    "list_sheet_suggestions",
    "read_document",
    "list_notes",
    "list_revisions",
    "list_suggestions",
    "search_research",
    "get_research_trail",
    "get_evidence",
    "search_workspace",
    "get_activity",
    "get_settings",
    "list_backups",
    "read_file",
    "get_changes",
];
const ASSISTANT: &[&str] = &[
    "read_project",
    "get_connections",
    "list_issues",
    "get_issue_context",
    "list_sources",
    "read_source",
    "read_source_image",
    "search_sources",
    "link_items",
    "create_issue",
    "reply_to_issue",
    "import_source",
    "get_context",
    "list_deadlines",
    "get_deadline",
    "create_deadline",
    "update_deadline",
    "schedule_work_session",
    "list_work_sessions",
    "list_reminders",
    "list_sheets",
    "read_sheet",
    "create_sheet",
    "propose_sheet_edit",
    "read_document",
    "propose_document_edit",
    "search_research",
    "save_research_note",
    "get_evidence",
    "get_research_trail",
    "search_workspace",
];

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Missing {key}"))
}
fn setting(db: &Connection, key: &str) -> Result<Value> {
    let opt: Option<String> = db
        .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(match opt {
        Some(s) => serde_json::from_str(&s)?,
        None => Value::Null,
    })
}
fn configure(db: &Connection) -> Result<()> {
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA busy_timeout=3000;")?;
    Ok(())
}

const SCHEMA_VERSION: i64 = 3;

fn schema_version(db: &Connection) -> Result<i64> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

// Also used for a staged copy of an older backup. Never migrate the snapshot
// itself or publish a partially upgraded schema.
fn migrate(db: &Connection, version: i64) -> Result<()> {
    ensure!(
        (0..=SCHEMA_VERSION).contains(&version),
        "This database needs a newer version of Tauris"
    );
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    let t = db.unchecked_transaction()?;
    if version == 0 {
        t.execute_batch("CREATE TABLE IF NOT EXISTS activity_log(id INTEGER PRIMARY KEY,deadline_id TEXT,action TEXT NOT NULL,actor TEXT NOT NULL,created_at TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS activity_by_deadline ON activity_log(deadline_id,id);
        CREATE TABLE IF NOT EXISTS operation_receipts(id TEXT PRIMARY KEY,fingerprint TEXT NOT NULL,response TEXT NOT NULL,created_at TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS attachments(id TEXT PRIMARY KEY,size INTEGER NOT NULL);")?;
        schedule::init(&t)?;
        writing::init(&t)?;
    }
    if version < 2 {
        sheets::init(&t)?;
    }
    if version < 3 {
        writing::migrate_v3(&t)?;
        sources::init(&t)?;
        issues::init(&t)?;
        projects::init(&t)?;
    }
    t.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    t.commit()?;
    Ok(())
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("owner.lock"))?;
        lock.try_lock().context(
            "Tauris is already using this workspace. Quit it before starting another host.",
        )?;
        let db = Connection::open(dir.join("tauris.db"))?;
        configure(&db)?;
        let version = schema_version(&db)?;
        if (1..SCHEMA_VERSION).contains(&version) {
            files::snapshot(dir, &db, "before-upgrade")?;
        }
        migrate(&db, version)?;
        let enabled = setting(&db, "assistant")? == true;
        let reader = Connection::open_with_flags(
            dir.join("tauris.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let s = Self {
            dir: dir.into(),
            db: Mutex::new(db),
            reader: Mutex::new(reader),
            changes: broadcast::channel(128).0,
            _lock: lock,
            assistant_enabled: enabled.into(),
            last_call: 0.into(),
        };
        s.maintain()?;
        Ok(s)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.db
            .lock()
            .map_err(|_| anyhow::anyhow!("Database unavailable. Restart Tauris."))
    }
    fn read_lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.reader
            .lock()
            .map_err(|_| anyhow::anyhow!("Database reader unavailable. Restart Tauris."))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.changes.subscribe()
    }
    pub fn dispatch(&self, notify: &dyn Fn(&str, &str) -> bool) -> Result<i64> {
        self.maintain()?;
        let db = self.lock()?;
        let tx = db.unchecked_transaction()?;
        let before = tx.total_changes();
        let next = schedule::dispatch(&tx, notify)?;
        let changed = tx.total_changes() != before;
        tx.commit()?;
        if changed {
            let _ = self.changes.send(json!({"action":"reminders_changed"}));
        }
        Ok(next)
    }
    fn maintain(&self) -> Result<()> {
        let db = self.lock()?;
        let date = Utc::now().date_naive().to_string();
        if setting(&db, "last_maintenance")? != date {
            if !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_items) OR EXISTS(SELECT 1 FROM sheets) OR EXISTS(SELECT 1 FROM projects WHERE id!='personal') OR EXISTS(SELECT 1 FROM documents)",
                [],
                |r| r.get::<_, bool>(0),
            )? {
                return Ok(());
            }
            let warning = match files::daily(&self.dir, &db) {
                Ok(warning) => warning,
                Err(err) => {
                    eprintln!("Automatic backup: {err}");
                    db.execute(
                        "INSERT OR REPLACE INTO settings VALUES('backup_error',?)",
                        [json!(err.to_string()).to_string()],
                    )?;
                    return Ok(());
                }
            };
            let tx = db.unchecked_transaction()?;
            schedule::purge(&tx)?;
            // Keep every immutable revision that is still linked to a note
            // or a historical citation. Never remove an upload mid-edit.
            let obsolete = files::prune_unreferenced(&self.dir, &tx)?;
            tx.execute(
                "DELETE FROM operation_receipts WHERE created_at < datetime('now','-30 days')",
                [],
            )?;
            if let Some(message) = warning {
                tx.execute(
                    "INSERT OR REPLACE INTO settings VALUES('backup_error',?)",
                    [json!(message).to_string()],
                )?;
            } else {
                tx.execute("DELETE FROM settings WHERE key='backup_error'", [])?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES('last_maintenance',?)",
                [json!(date).to_string()],
            )?;
            tx.commit()?;
            for file in obsolete {
                if let Err(e) = fs::remove_file(file) {
                    eprintln!("Attachment cleanup: {e}");
                }
            }
        }
        Ok(())
    }
    pub fn call(&self, action: &str, args: Value, actor: &str) -> Result<Value> {
        use std::sync::atomic::Ordering::SeqCst;
        let write = !READ.contains(&action);
        let mut db = if write {
            self.lock()?
        } else {
            self.read_lock()?
        };
        ensure!(args.is_object(), "Expected an object");
        if actor == "assistant" {
            ensure!(
                self.assistant_enabled.load(SeqCst),
                "Enable MCP access in Tauris settings first"
            );
            ensure!(
                ASSISTANT.contains(&action),
                "Tool not available to the assistant"
            );
            ensure!(
                action != "create_deadline" || args["document_id"].is_null(),
                "Schedule an existing draft in Tauris"
            );
            ensure!(
                READ.contains(&action)
                    || (args["status"] != "trashed" && args["status"] != "archived"),
                "This action requires the desktop app"
            );
            self.last_call.store(Utc::now().timestamp(), SeqCst);
        } else {
            ensure!(actor == "user", "Invalid actor");
        }
        match action {
            "create_backup" => return files::snapshot(&self.dir, &db, "manual"),
            "restore_backup" => {
                let _exclusive = self.read_lock()?;
                let result = files::restore(&self.dir, &mut db, text(&args, "name")?)?;
                configure(&db)?;
                self.assistant_enabled.store(false, SeqCst);
                db.execute(
                    "DELETE FROM settings WHERE key IN ('assistant','last_maintenance')",
                    [],
                )?;
                let _ = self.changes.send(json!({"action":action,"actor":actor}));
                return Ok(result);
            }
            "save_file" => return files::export(&self.dir, &args),
            _ => {}
        }
        let tx = db.unchecked_transaction()?;
        let receipt = if write && actor == "assistant" {
            let id = text(&args, "operation_id")?;
            ensure!(id.len() <= 128, "Operation ID too long");
            let fingerprint = format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&(actor, action, &args))?)
            );
            if let Some((previous, json)) = tx
                .query_row(
                    "SELECT fingerprint,response FROM operation_receipts WHERE id=?",
                    [id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                ensure!(
                    previous == fingerprint,
                    "Operation ID already used with different input"
                );
                return Ok(serde_json::from_str(&json)?);
            }
            Some((id, fingerprint))
        } else {
            None
        };
        let now = Utc::now().to_rfc3339();
        let changes_before = tx.total_changes();
        let result = match action {
            "get_context" => {
                let mut projects = schedule::projects(&tx)?;
                if actor == "user" {
                    let mut q = tx.prepare_cached(
                        "SELECT count(*) FROM project_catalog WHERE project_id=?",
                    )?;
                    for p in projects.as_array_mut().unwrap() {
                        p["item_count"] =
                            json!(q.query_row([text(p, "id")?], |r| r.get::<_, i64>(0))?);
                    }
                }
                json!({"now":now,"timezone":iana_time_zone::get_timezone().unwrap_or_else(|_|"UTC".into()),"projects":projects,"focus":projects::focus(&tx)?})
            }
            "get_settings" => {
                json!({"assistant":self.assistant_enabled.load(SeqCst),"last_call":self.last_call.load(SeqCst),"theme":setting(&tx,"theme")?,"path":self.dir,"backup_error":setting(&tx,"backup_error")?})
            }
            "set_preferences" => {
                if let Some(theme) = args["theme"].as_str() {
                    ensure!(
                        ["light", "dark", "system"].contains(&theme),
                        "Unknown theme"
                    );
                    tx.execute(
                        "INSERT OR REPLACE INTO settings VALUES('theme',?)",
                        [json!(theme).to_string()],
                    )?;
                }
                if let Some(enabled) = args["assistant"].as_bool() {
                    tx.execute(
                        "INSERT OR REPLACE INTO settings VALUES('assistant',?)",
                        [json!(enabled).to_string()],
                    )?;
                }
                json!({})
            }
            "get_activity" => {
                let mut stmt=tx.prepare("SELECT id,deadline_id,action,actor,created_at FROM activity_log WHERE (?1 IS NULL OR deadline_id=?1) ORDER BY id DESC LIMIT 100")?;
                let rows=stmt.query_map([args["deadline_id"].as_str()],|r|Ok(json!({
                    "id":r.get::<_,i64>(0)?,"deadline_id":r.get::<_,Option<String>>(1)?,"action":r.get::<_,String>(2)?,"actor":r.get::<_,String>(3)?,"created_at":r.get::<_,String>(4)?
                })))?.collect::<rusqlite::Result<Vec<_>>>()?;
                json!(rows)
            }
            "get_changes" => json!(tx.query_row(
                "SELECT COALESCE(MAX(id),0) FROM activity_log",
                [],
                |r| r.get::<_, i64>(0)
            )?),
            "search_workspace" => {
                let q = text(&args, "query")?.trim();
                let mut rows = schedule::search(&tx, q)?;
                rows.extend(sheets::search(&tx, q)?);
                rows.extend(writing::search(&tx, q)?);
                rows.extend(projects::search(&tx, q)?);
                if (3..=2000).contains(&q.chars().count()) {
                    let passages = sources::handle(
                        &self.dir,
                        &tx,
                        "search_sources",
                        &json!({"query":q,"limit":10}),
                        actor,
                    )?;
                    if let Value::Array(items) = passages {
                        for mut hit in items {
                            hit["kind"] = json!("source");
                            hit["snippet"] = json!(format!(
                                "{} · {}",
                                hit["locator"].as_str().unwrap_or(""),
                                hit["snippet"].as_str().unwrap_or("")
                            ));
                            rows.push(hit)
                        }
                    }
                }
                json!(rows)
            }
            "list_sheets"
            | "get_sheet"
            | "read_sheet"
            | "create_sheet"
            | "save_sheet"
            | "delete_sheet"
            | "cache_sheet_values"
            | "propose_sheet_edit"
            | "list_sheet_suggestions"
            | "review_sheet_suggestion" => sheets::handle(&tx, action, &args, actor)?,
            "undo_deadline" => schedule::undo(
                &tx,
                text(&args, "id")?,
                args["revision"].as_i64().context("Missing revision")?,
            )?,
            "create_deadline"
            | "get_deadline"
            | "update_deadline"
            | "list_deadlines"
            | "save_project"
            | "list_reminders"
            | "list_work_sessions"
            | "schedule_work_session"
            | "delete_work_session" => schedule::handle(&tx, action, &args, actor)?,
            "update_document_info"
            | "read_project"
            | "get_connections"
            | "list_items"
            | "link_items"
            | "unlink_items"
            | "add_project_item"
            | "remove_project_item"
            | "save_position"
            | "set_focus" => projects::handle(&tx, action, &args, actor)?,
            "create_issue" | "update_issue" | "delete_issue" | "list_issues"
            | "get_issue_context" | "reply_to_issue" => issues::handle(&tx, action, &args, actor)?,
            "list_sources"
            | "read_source"
            | "read_source_chunk"
            | "read_source_image"
            | "export_source"
            | "search_sources"
            | "index_source"
            | "create_source"
            | "begin_source_upload"
            | "append_source_chunk"
            | "cancel_source_upload"
            | "finish_source_upload"
            | "import_source"
            | "save_source_image" => sources::handle(&self.dir, &tx, action, &args, actor)?,
            "create_document"
            | "get_document"
            | "save_document"
            | "save_research_note"
            | "propose_document_edit"
            | "review_suggestion"
            | "list_notes"
            | "search_research"
            | "read_document"
            | "list_revisions"
            | "list_suggestions"
            | "get_evidence"
            | "get_research_trail" => writing::handle(&tx, action, &args, actor)?,
            "load_file" => files::attach(&self.dir, &tx, &args)?,
            "read_file" => files::read(&self.dir, &args)?,
            "list_backups" => files::list(&self.dir)?,
            _ => bail!("Unknown action {action}"),
        };
        if write {
            if let Some(project_id) = args["project_id"].as_str() {
                let kind = match action {
                    "create_sheet" => Some("sheet"),
                    "create_document" => Some("document"),
                    "save_research_note" => Some("note"),
                    "finish_source_upload" | "import_source" | "create_source" => Some("source"),
                    _ => None,
                };
                if let Some(k) = kind {
                    projects::add(&tx, project_id, k, text(&result, "id")?)?;
                }
            }
            // Cache refreshes and idempotent assistant retries must not
            // invalidate the UI or recursively start another recalculation.
            let notify = !matches!(
                action,
                "cache_sheet_values"
                    | "begin_source_upload"
                    | "append_source_chunk"
                    | "cancel_source_upload"
                    | "save_source_image"
                    | "save_position"
            ) && (action != "index_source"
                || args["done"] == true
                || args["error"].is_string())
                && !(receipt.is_some()
                    && matches!(
                        action,
                        "create_sheet"
                            | "propose_sheet_edit"
                            | "propose_document_edit"
                            | "link_items"
                            | "create_issue"
                            | "reply_to_issue"
                    )
                    && tx.total_changes() == changes_before);
            let sheet = match action {
                "create_sheet" => result["id"].as_str(),
                _ if action.ends_with("_issue") && result["kind"] == "sheet" => {
                    result["file_id"].as_str()
                }
                "save_sheet"
                | "delete_sheet"
                | "review_sheet_suggestion"
                | "propose_sheet_edit" => args["id"].as_str(),
                _ => None,
            };
            let deadline = args["deadline_id"]
                .as_str()
                .or_else(|| {
                    if result["kind"] == "document" {
                        result["file_id"].as_str()
                    } else {
                        None
                    }
                })
                .or_else(|| args["document_id"].as_str())
                .or_else(|| result["document_id"].as_str())
                .or_else(|| sheet.and_then(|_| result["deadline_id"].as_str()));
            if notify {
                tx.execute(
                    "INSERT INTO activity_log(deadline_id,action,actor,created_at) VALUES(?,?,?,?)",
                    params![deadline, action, actor, now],
                )?;
            }
            if let Some((id, fingerprint)) = receipt {
                tx.execute(
                    "INSERT INTO operation_receipts VALUES(?,?,?,?)",
                    params![id, fingerprint, result.to_string(), now],
                )?;
            }
            tx.commit()?;
            if action == "set_preferences" {
                if let Some(enabled) = args["assistant"].as_bool() {
                    self.assistant_enabled.store(enabled, SeqCst);
                }
            }
            if notify {
                let mut event = json!({"actor":actor,"action":action,"deadline_id":deadline});
                event["id"] = result["id"].clone();
                event["project_id"] = args["project_id"].clone();
                if let Some(id) = sheet {
                    event["sheet_id"] = json!(id);
                }
                let _ = self.changes.send(event);
            }
        }
        Ok(result)
    }
}
