//! Workspace recovery is a local, user-only operation. Reconstruct everything
//! in a disposable directory before acquiring the live writer for activation.
use super::*;
use rusqlite::{backup::NO_PROGRESS, MAIN_DB};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use uuid::Uuid;

pub fn sync_file(path: &Path) -> Result<()> {
    File::options().write(true).open(path)?.sync_all()?;
    Ok(())
}
pub fn sync_dir(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(_path)?.sync_all()?;
    Ok(())
}

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE operation_groups(
        id TEXT PRIMARY KEY REFERENCES operation_receipts(id) ON DELETE CASCADE,
        group_id TEXT, action TEXT NOT NULL, branch TEXT NOT NULL, sequence INTEGER NOT NULL
    );
    CREATE INDEX operation_steps ON operation_groups(group_id,branch,sequence);",
    )?;
    for key in ["workspace_id", "workspace_epoch"] {
        db.execute(
            "INSERT OR IGNORE INTO settings VALUES(?,?)",
            params![key, json!(Uuid::new_v4().to_string()).to_string()],
        )?;
    }
    Ok(())
}

pub fn check_epoch(db: &Connection, args: &Value) -> Result<()> {
    if let Some(epoch) = args.get("workspace_epoch") {
        ensure!(
            epoch.is_string() && epoch == &setting(db, "workspace_epoch")?,
            "Workspace changed. Reload Tauris before saving."
        );
    }
    Ok(())
}

pub fn log_operation(db: &Connection, id: &str, action: &str, group: Option<&Value>) -> Result<()> {
    let group_id = match group {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 128)
                .context("Invalid group ID")?,
        ),
    };
    db.execute(
        "INSERT INTO operation_groups SELECT ?,?,?,branch,seq+1 FROM journal_head WHERE id=1",
        params![id, group_id, action],
    )?;
    Ok(())
}

// Return a bounded summary for groups. An individual retry can retrieve its
// exact receipt without re-running any work or resending an attachment.
pub fn operations(db: &Connection, args: &Value, actor: &str, cloud: bool) -> Result<Value> {
    let cloud_key;
    let group = args["group_id"].as_str();
    let recent = actor == "user" && args["recent"] == true;
    let offset = args["offset"].as_i64().unwrap_or(0).max(0);
    // Group pages follow commit order across the whole run. Keep the
    // individual and group lookups on their respective primary indexes.
    let (query, key) = match group {
        Some(g) => {
            ensure!(!g.trim().is_empty() && g.len() <= 128, "Invalid group ID");
            (
                "JOIN operation_groups g ON g.id=r.id WHERE g.group_id=?1 ORDER BY r.rowid ASC",
                Some(g),
            )
        }
        None if recent => (
            "LEFT JOIN operation_groups g ON g.id=r.id WHERE ?1 IS NULL ORDER BY r.rowid DESC",
            None,
        ),
        None => {
            let id = text(args, "operation_id")?;
            // Before Cloud, local MCP clients could use plain UUIDs too.
            // Resolve collisions under this same read transaction.
            let origin = args["origin"].as_str();
            let key = if origin == Some("cloud") {
                cloud_key = format!(
                    "cloud:{}",
                    uuid::Uuid::parse_str(id.strip_prefix("cloud:").unwrap_or(id))?
                );
                &cloud_key
            } else if cloud && origin.is_none() && uuid::Uuid::parse_str(id).is_ok() {
                cloud_key = format!("cloud:{}", uuid::Uuid::parse_str(id)?);
                if db
                    .prepare_cached("SELECT 1 FROM operation_receipts WHERE id=?")?
                    .exists([&cloud_key])?
                {
                    &cloud_key
                } else {
                    id
                }
            } else {
                id
            };
            (
                "LEFT JOIN operation_groups g ON g.id=r.id WHERE r.id=?1",
                Some(key),
            )
        }
    };
    let mut q=db.prepare_cached(&format!("SELECT r.id,g.group_id,g.action,g.branch,g.sequence,r.created_at,
        CASE WHEN ?3 THEN r.response ELSE json_object('id',json_extract(r.response,'$.id'),'revision',json_extract(r.response,'$.revision'),'title',substr(json_extract(r.response,'$.title'),1,160)) END
        FROM operation_receipts r {query} LIMIT 51 OFFSET ?2"))?;
    let mut ops = Vec::new();
    let mut rows = q.query(params![key, offset, !recent && group.is_none()])?;
    while let Some(row) = rows.next()? {
        ops.push(json!({"operation_id":row.get::<_,String>(0)?,"group_id":row.get::<_,Option<String>>(1)?,
            "action":row.get::<_,Option<String>>(2)?,"branch":row.get::<_,Option<String>>(3)?,
            "sequence":row.get::<_,Option<i64>>(4)?,"created_at":row.get::<_,String>(5)?,
            "result":serde_json::from_str::<Value>(row.get_ref(6)?.as_str()?)?}));
    }
    let next = (ops.len() > 50).then_some(offset + 50);
    ops.truncate(50);
    Ok(json!({"operations":ops,"next_offset":next,"retention_days":30}))
}

pub fn check_startup(dir: &Path) -> Result<()> {
    ensure!(
        !dir.join("recovery-in-progress").exists(),
        "Interrupted recovery. Reopen a verified copy."
    );
    let path = dir.join("tauris.db");
    if path.metadata().map_or(true, |meta| meta.len() == 0) {
        ensure!(
            !dir.join("history").is_dir()
                && !dir.join("tauris.db-wal").is_file()
                && !(path.is_file() && dir.join("backups").is_dir()),
            "The workspace database is missing. Choose a recovery point."
        );
    }
    Ok(())
}
pub fn validate_sqlite(db: &Connection) -> Result<()> {
    ensure!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "Corrupted database"
    );
    ensure!(
        !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "Broken database references"
    );
    Ok(())
}

fn schema_matches(reference: &Connection, source: &Connection) -> Result<()> {
    fn schema(db: &Connection) -> Result<Vec<(String, String, String)>> {
        let mut stmt=db.prepare("SELECT type,name,sql FROM sqlite_master WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY type,name")?;
        let all = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(all)
    }
    ensure!(
        schema_version(source)? == SCHEMA_VERSION && schema(reference)? == schema(source)?,
        "Backup has an incompatible table or index"
    );
    Ok(())
}

fn folder_bytes(path: &Path) -> Result<u64> {
    let mut total: u64 = 0;
    if path.is_dir() && !path.is_symlink() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                total = total.saturating_add(folder_bytes(&entry.path())?)
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata()?.len())
            }
        }
    }
    Ok(total)
}

struct Stage {
    db: Connection,
    files: PathBuf,
    point: Value,
    temp: tempfile::TempDir,
}
impl Stage {
    fn open(dir: &Path, live: Option<&Connection>, args: &Value) -> Result<Self> {
        let temp = tempfile::tempdir_in(dir)?;
        let (files, point) = if let Some(name) = args["name"].as_str() {
            (
                files::stage_backup(dir, name, temp.path())?,
                json!({"name":name}),
            )
        } else {
            let point = if let Some(conn) = live {
                journal::stage(dir, conn, args, temp.path())?
            } else {
                journal::stage_offline(dir, args, temp.path())?
            };
            (temp.path().to_owned(), point)
        };
        let db = Connection::open(temp.path().join("tauris.db"))?;
        db.pragma_update(None, "foreign_keys", true)?;
        // Replay old point-in-time histories with their original schema first,
        // then upgrade the disposable copy before matching the live schema.
        migrate(&db, schema_version(&db)?)?;
        validate_sqlite(&db)?;
        if let Some(reference) = live {
            schema_matches(reference, &db)?;
        } else {
            let expected = Connection::open_in_memory()?;
            migrate(&expected, 0)?;
            journal::init(&expected)?;
            schema_matches(&expected, &db)?;
        }
        Ok(Self {
            db,
            files,
            point,
            temp,
        })
    }

    fn preview(&self, live: Option<&Connection>, args: &Value) -> Result<Value> {
        let counts:Value=self.db.query_row("SELECT (SELECT count(*) FROM deadlines),(SELECT count(*) FROM documents),(SELECT count(*) FROM research_notes),(SELECT count(*) FROM sheets),(SELECT count(*) FROM attachments)",[],|r|Ok(json!({
            "deadlines":r.get::<_,i64>(0)?, "documents":r.get::<_,i64>(1)?, "notes":r.get::<_,i64>(2)?,
            "sheets":r.get::<_,i64>(3)?,"attachments":r.get::<_,i64>(4)?
        })))?;
        let mut items = Vec::new();
        let mut next = None;
        if let Some(live) = live {
            let filter = args["query"].as_str().unwrap_or("").trim();
            let offset = args["offset"].as_i64().unwrap_or(0).max(0);
            let mut q=self.db.prepare("SELECT kind,id,title,revision FROM catalog WHERE kind IN ('document','note','sheet')
                AND instr(lower(title),lower(?1))>0 ORDER BY updated_at DESC,kind,id LIMIT 31 OFFSET ?2")?;
            let mut rows = q.query(params![filter, offset])?;
            let mut current = live.prepare("SELECT revision FROM catalog WHERE kind=? AND id=?")?;
            while let Some(row) = rows.next()? {
                if items.len() == 30 {
                    next = Some(offset + 30);
                    break;
                }
                let kind = row.get_ref(0)?.as_str()?;
                let id = row.get_ref(1)?.as_str()?;
                let revision = current
                    .query_row(params![kind, id], |r| r.get::<_, i64>(0))
                    .optional()?;
                items.push(json!({"kind":kind,"id":id,"title":row.get::<_,String>(2)?,"revision":row.get::<_,i64>(3)?,"current_revision":revision}));
            }
        }
        Ok(
            json!({"point":self.point,"counts":counts,"items":items,"next_offset":next,"expected_sequence":live.map(journal::head).transpose()?}),
        )
    }

    fn prepare(&self, dir: &Path, live: Option<&Connection>) -> Result<()> {
        for id in files::ids(&self.db)? {
            files::publish_attachment(&self.files, dir, &id)?
        }
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM settings WHERE key IN ('assistant','cloud_sync','last_maintenance','pending_backup','backup_error')",[])?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES('workspace_epoch',?)",
            [json!(Uuid::new_v4().to_string()).to_string()],
        )?;
        // Restoring a database must never emit a flood of historical notifications.
        tx.execute(
            "UPDATE reminder_occurrences SET status='skipped' WHERE status='pending' AND at_ms<=?",
            [Utc::now().timestamp_millis()],
        )?;
        if let Some(live) = live {
            let mut stmt = live.prepare(
                "SELECT deadline_id,at_ms FROM reminder_occurrences WHERE status='delivered'",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                tx.execute("UPDATE reminder_occurrences SET status='delivered' WHERE deadline_id=? AND at_ms=?",params![r.get::<_,String>(0)?,r.get::<_,i64>(1)?])?;
            }
        }
        journal::reset(&tx)?;
        tx.commit()?;
        validate_sqlite(&self.db)?;
        self.db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE;")?;
        sync_file(&self.temp.path().join("tauris.db"))?;
        journal::ensure_base(dir, &self.db)?;
        Ok(())
    }
}

impl Store {
    pub fn in_recovery(&self) -> bool {
        self.recovery_only.is_some()
    }

    /// Hosts can present local recovery even if SQLite cannot read its header.
    /// Never turn a lock conflict or a downgrade into permission to replace data.
    pub fn open_for_host(dir: &Path) -> Result<Self> {
        let reason = if std::env::var_os("TAURIS_RECOVERY").is_some_and(|v| v == "1") {
            "Recovery was requested at startup".to_owned()
        } else {
            match Self::open(dir) {
                Ok(store) => return Ok(store),
                Err(error)
                    if error.is::<std::fs::TryLockError>()
                        || error.to_string().contains("newer version") =>
                {
                    return Err(error)
                }
                Err(error) => format!("{error:#}"),
            }
        };
        let lock = Self::own(dir)?;
        Ok(Self {
            db: Mutex::new(Connection::open_in_memory()?),
            reader: Mutex::new(Connection::open_in_memory()?),
            archives: Mutex::new(()),
            dir: dir.into(),
            changes: broadcast::channel(8).0,
            _lock: lock,
            assistant_enabled: false.into(),
            cloud_enabled: false.into(),
            pending_bridge: Mutex::default(),
            last_call: 0.into(),
            cloud: Mutex::default(),
            recovery_only: Some(reason),
            recovery_error: Mutex::new(None),
        })
    }

    pub(super) fn emergency(&self, action: &str, args: &Value, reason: &str) -> Result<Value> {
        let _gate = self.archive_lock()?;
        match action {
            "get_settings" => Ok(json!({"theme":null,"assistant":false})),
            "get_bootstrap" => Ok(json!({"recovery_only":true,"theme":null,"projects":[]})),
            "list_recovery_points" => journal::offline_points(&self.dir, args),
            "emergency_status" => Ok(
                json!({"error":reason,"path":self.dir,"backups":files::list(&self.dir)?,
                "history":journal::offline_status(&self.dir).unwrap_or(Value::Null)}),
            ),
            "verify_backup" | "preview_point" => {
                Stage::open(&self.dir, None, args)?.preview(None, args)
            }
            "emergency_restore" => {
                ensure!(args["confirmed"] == true, "Confirm recovery first");
                let stage = Stage::open(&self.dir, None, args)?;
                stage.prepare(&self.dir, None)?;
                drop(stage.db);
                let base = &self.dir;
                let quarantine = base.join(format!("damaged-{}", Uuid::new_v4()));
                fs::create_dir(&quarantine)?;
                // A durable marker keeps a crash between renames from
                // opening a partial workspace or combining incompatible WALs.
                let marker = base.join("recovery-in-progress");
                fs::write(&marker, b"keep original database and sidecars")?;
                sync_file(&marker)?;
                sync_dir(base)?;
                for file in [
                    "tauris.db",
                    "tauris.db-shm",
                    "tauris.db-wal",
                    "tauris.db-journal",
                ] {
                    let old = base.join(file);
                    if old.try_exists()? {
                        fs::rename(old, quarantine.join(file))?
                    }
                }
                sync_dir(&quarantine)?;
                fs::rename(stage.temp.path().join("tauris.db"), base.join("tauris.db"))?;
                sync_dir(base)?;
                fs::remove_file(marker)?;
                sync_dir(base)?;
                Ok(json!({"preserved":quarantine}))
            }
            _ => bail!("Only recovery actions are available until Tauris restarts."),
        }
    }

    fn flush_locked(&self) -> Result<()> {
        let reader = self.backup_reader()?;
        let result = journal::flush(&self.dir, &reader).and_then(|_| {
            let db = self.lock()?;
            journal::trim(&db, &self.dir)
        });
        let mut error = self
            .recovery_error
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let latest = result.as_ref().err().map(|e| format!("{e:#}"));
        if *error != latest {
            *error = latest;
            let _ = self.changes.send(json!({"action":"backup_changed"}));
        }
        result
    }

    pub(super) fn start_protection(self: &Arc<Self>) -> Result<()> {
        let owner = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("tauris-recovery".into())
            .spawn(move || {
                let mut last = None;
                let mut idle = 0;
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let Some(app) = owner.upgrade() else { break };
                    let result = (|| -> Result<()> {
                        let _gate = app.archive_lock()?;
                        let reader = app.read_lock()?;
                        let current = reader.query_row(
                            "SELECT branch,seq FROM journal_head WHERE id=1",
                            [],
                            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                        )?;
                        drop(reader);
                        idle += 1;
                        if last.as_ref() != Some(&current) || idle >= 30 {
                            app.flush_locked()?;
                            last = Some(current);
                            idle = 0;
                        }
                        Ok(())
                    })();
                    if let Err(err) = result {
                        eprintln!("Recovery history pending: {err:#}");
                        drop(app);
                        std::thread::sleep(Duration::from_secs(15));
                    }
                }
            })?;
        let owner = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("tauris-entity-index".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                let mut active = false;
                loop {
                    let Some(app) = owner.upgrade() else { break };
                    let result = (|| -> Result<usize> {
                        let db = app.lock()?;
                        let tx = db.unchecked_transaction()?;
                        let n = entities::backfill(&tx, 200)?;
                        journal::record(&tx, "entity_index", "system")?;
                        tx.commit()?;
                        Ok(n)
                    })();
                    let more = match result {
                        Ok(n) => n != 0,
                        Err(e) => {
                            eprintln!("Indexing entities: {e:#}");
                            false
                        }
                    };
                    if active && !more {
                        let _ = app.changes.send(json!({"action":"refresh"}));
                    }
                    active = more;
                    drop(app);
                    std::thread::sleep(if more {
                        Duration::from_millis(12)
                    } else {
                        Duration::from_secs(5)
                    });
                }
            })?;
        Ok(())
    }

    pub(super) fn protection(&self, db: &Connection, actor: &str) -> Result<Value> {
        let mut status = journal::status(&self.dir, db)?;
        let error = self
            .recovery_error
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let warning = error.as_ref().cloned().or_else(|| {
            setting(db, "backup_error")
                .ok()?
                .as_str()
                .map(str::to_owned)
        });
        if let Some(msg) = warning {
            status["error"] = if actor == "user" {
                json!(msg)
            } else {
                json!("A recovery copy is pending. Check Settings.")
            };
        }
        Ok(status)
    }

    pub(super) fn manage_history(&self, action: &str, args: &Value) -> Result<Value> {
        let _gate = self.archive_lock()?;
        let reader = self.backup_reader()?;
        check_epoch(&reader, args)?;
        match action {
            "create_backup" => return files::snapshot(&self.dir, &reader, "manual"),
            "recovery_storage" => {
                return Ok(
                    json!({"history":folder_bytes(&self.dir.join("history"))?,"backups":folder_bytes(&self.dir.join("backups"))?}),
                )
            }
            "protect_now" => {
                self.flush_locked()?;
                return self.protection(&reader, "user");
            }
            "list_recovery_points" => return journal::points(&self.dir, &reader, args),
            "verify_backup" | "restore_backup" => {
                text(args, "name")?;
            }
            _ => {}
        }
        let stage = Stage::open(&self.dir, Some(&reader), args)?;
        if matches!(action, "verify_backup" | "preview_point") {
            return stage.preview(Some(&reader), args);
        }
        if action == "restore_item" {
            return self.recover_item(&stage, args);
        }
        ensure!(
            matches!(action, "restore_backup" | "restore_point"),
            "Unexpected recovery action"
        );
        // Hold the writer and reader across the atomic SQLite backup swap.
        // Build the safety snapshot after the last possible concurrent edit.
        let mut db = self.lock()?;
        let _exclusive = self.read_lock()?;
        check_epoch(&db, args)?;
        if let Some(expected) = args["expected_sequence"].as_i64() {
            ensure!(
                journal::head(&db)? == expected,
                "Workspace changed. Preview the recovery point again."
            );
        }
        stage.prepare(&self.dir, Some(&db))?;
        let previous = files::snapshot(&self.dir, &db, "before-restore")?;
        // Recover even when the mirror is unavailable. The complete safety
        // snapshot retains any unexported tail of the old generation.
        let warning = journal::flush(&self.dir, &reader)
            .err()
            .map(|e| format!("{e:#}"));
        drop(reader);
        drop(stage.db);
        db.flush_prepared_statement_cache();
        _exclusive.flush_prepared_statement_cache();
        db.restore(MAIN_DB, stage.temp.path().join("tauris.db"), NO_PROGRESS)?;
        self.assistant_enabled.store(false, Ordering::SeqCst);
        self.cloud_enabled.store(false, Ordering::SeqCst);
        configure(&db)?;
        journal::init(&db)?;
        let _ = self.changes.send(json!({"action":action,"actor":"user"}));
        Ok(json!({"previous":previous,"point":stage.point,"warning":warning}))
    }
}

// Restore content through the same revision checks and indexing paths as
// ordinary edits. Never roll back an unrelated project's membership or dates.
impl Store {
    fn recover_item(&self, stage: &Stage, args: &Value) -> Result<Value> {
        let kind = text(args, "kind")?;
        let id = text(args, "id")?;
        ensure!(
            matches!(kind, "document" | "note" | "sheet"),
            "Choose a document, note or sheet"
        );
        let db = self.lock()?;
        check_epoch(&db, args)?;
        let tx = db.unchecked_transaction()?;
        let current: Option<i64> = tx
            .query_row(
                "SELECT revision FROM catalog WHERE kind=? AND id=?",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()?;
        ensure!(
            args.get("current_revision") == Some(&json!(current)),
            "Revision conflict. Preview the item again."
        );
        let creating = current.is_none();
        let old = &stage.db;
        let take_file = |hash: &str| -> Result<()> {
            let size: i64 =
                old.query_row("SELECT size FROM attachments WHERE id=?", [hash], |r| {
                    r.get(0)
                })?;
            files::publish_attachment(&stage.files, &self.dir, hash)?;
            tx.execute(
                "INSERT OR IGNORE INTO attachments VALUES(?,?)",
                params![hash, size],
            )?;
            Ok(())
        };
        let (action, input, result) = match kind {
            "sheet" => {
                let mut item = sheets::handle(old, "get_sheet", &json!({"id":id}), "user")?;
                if let Some(cells) = item["cells"].as_object() {
                    for cell in cells.values() {
                        if let Some(hash) = cell["image"]["id"].as_str() {
                            take_file(hash)?
                        }
                    }
                }
                let action = if creating {
                    "create_sheet"
                } else {
                    "save_sheet"
                };
                if creating {
                    item["deadline_id"] = Value::Null;
                } else {
                    let live = sheets::handle(&tx, "get_sheet", &json!({"id":id}), "user")?;
                    item["deadline_id"] = live["deadline_id"].clone();
                    item["revision"] = json!(current);
                }
                let result = sheets::handle(&tx, action, &item, "user")?;
                (action, item, result)
            }
            "note" => {
                let snapshot:String=old.query_row("SELECT e.snapshot FROM research_notes n JOIN evidence_revisions e ON e.id=n.evidence_id WHERE n.id=?",[id],|r|r.get(0))?;
                let mut item: Value = serde_json::from_str(&snapshot)?;
                if let Some(hash) = item["attachment"]["id"].as_str() {
                    take_file(hash)?
                }
                item["document_id"] = Value::Null;
                item["deadline_id"] = Value::Null;
                item["revision"] = json!(current);
                if creating {
                    item["id"] = Value::Null;
                    item["project_id"] = json!("personal");
                }
                let result = writing::handle(&tx, "save_research_note", &item, "user")?;
                ("save_research_note", item, result)
            }
            _ => {
                let mut doc =
                    writing::handle(old, "read_document", &json!({"document_id":id}), "user")?;
                for block in doc["content"]["content"]
                    .as_array()
                    .context("Invalid document")?
                {
                    if let Some(hash) = block["attrs"]["image"]["id"].as_str() {
                        take_file(hash)?;
                    }
                }
                let mut refs=old.prepare("SELECT DISTINCT e.id,e.note_id,e.snapshot FROM document_revisions d, json_each(d.block_keys) k JOIN citations c ON c.block_version=k.value JOIN evidence_revisions e ON e.id=c.evidence_id WHERE d.document_id=? AND d.revision=?")?;
                let mut rows = refs.query(params![id, doc["revision"].as_i64()])?;
                while let Some(row) = rows.next()? {
                    let snapshot = row.get_ref(2)?.as_str()?;
                    if let Some(hash) =
                        serde_json::from_str::<Value>(snapshot)?["attachment"]["id"].as_str()
                    {
                        take_file(hash)?;
                    }
                    tx.execute(
                        "INSERT OR IGNORE INTO evidence_revisions VALUES(?,?,?)",
                        params![
                            row.get_ref(0)?.as_str()?,
                            row.get_ref(1)?.as_str()?,
                            snapshot
                        ],
                    )?;
                }
                if creating {
                    let new = writing::handle(
                        &tx,
                        "create_document",
                        &json!({"title":doc["title"],"project_id":"personal","word_target":doc["word_target"]}),
                        "user",
                    )?;
                    doc["document_id"] = new["id"].clone();
                    doc["revision"] = new["revision"].clone();
                    entities::after_write(&tx, "create_document", &Value::Null, &new, "user")?;
                } else {
                    doc["revision"] = json!(current);
                }
                doc["deadline_id"] = Value::Null;
                let mut result = writing::handle(&tx, "save_document", &doc, "user")?;
                result["id"] = doc["document_id"].clone();
                ("save_document", doc, result)
            }
        };
        if creating {
            projects::add(&tx, "personal", kind, text(&result, "id")?)?;
        }
        entities::after_write(&tx, action, &input, &result, "user")?;
        tx.execute(
            "INSERT INTO activity_log(action,actor,created_at) VALUES('restore_item','user',?)",
            [Utc::now().to_rfc3339()],
        )?;
        journal::record(&tx, "restore_item", "user")?;
        tx.commit()?;
        let _ = self
            .changes
            .send(json!({"action":"refresh","actor":"user","id":result["id"]}));
        Ok(result)
    }
}
