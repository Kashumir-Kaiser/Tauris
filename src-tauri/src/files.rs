use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Datelike;
use rusqlite::{backup::NO_PROGRESS, MAIN_DB};
use std::io::{Read, Write};
use std::time::{Duration, SystemTime};

fn decode(args: &Value) -> Result<Vec<u8>> {
    // An empty draft can legitimately export to a zero-byte text file.
    let bytes = STANDARD.decode(args["data"].as_str().context("Missing data")?)?;
    ensure!(
        bytes.len() <= 32 * 1024 * 1024,
        "Files must be 32 MB or smaller"
    );
    Ok(bytes)
}
pub(crate) fn name(args: &Value) -> Result<&str> {
    let filename = text(args, "name")?;
    ensure!(
        !filename.contains(['/', '\\', ':', '\0']) && !filename.starts_with('.'),
        "Unsafe file name"
    );
    Ok(filename)
}
pub(crate) fn file_path(dir: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid attachment ID"
    );
    let path = dir.join("attachments").join(id);
    ensure!(!path.is_symlink(), "Invalid attachment path");
    Ok(path)
}
pub fn validate_image(db: &Connection, image: &Value) -> Result<()> {
    let id = text(image, "id")?;
    ensure!(
        image.as_object().is_some_and(|obj| obj.len() == 2) && name(image)?.len() <= 250,
        "Invalid image attachment"
    );
    ensure!(
        db.prepare_cached("SELECT 1 FROM attachments WHERE id=?")?
            .exists([id])?,
        "Image attachment not found"
    );
    let dir = db
        .path()
        .and_then(|path| Path::new(path).parent())
        .context("Missing image attachment directory")?;
    let mut header = [0; 8];
    File::open(file_path(dir, id)?)
        .context("Image attachment not found")?
        .read_exact(&mut header)
        .context("Image is too short")?;
    ensure!(
        header == *b"\x89PNG\r\n\x1a\n" || header.starts_with(b"\xff\xd8\xff"),
        "Pictures must be PNG or JPEG files"
    );
    Ok(())
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn put(dir: &Path, id: &str, bytes: &[u8]) -> Result<()> {
    let target = file_path(dir, id)?;
    if target.exists() && file_hash(&target)? == id {
        // Choosing an old, detached file again renews its editing grace period.
        File::options()
            .write(true)
            .open(target)?
            .set_modified(SystemTime::now())?;
        return Ok(());
    }
    fs::create_dir_all(dir.join("attachments"))?;
    let mut staged = tempfile::NamedTempFile::new_in(dir.join("attachments"))?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(target)?;
    recovery::sync_dir(&dir.join("attachments"))?;
    Ok(())
}
pub fn attach(dir: &Path, db: &Connection, args: &Value) -> Result<Value> {
    let name = name(args)?;
    ensure!(name.len() <= 250, "Attachment name is too long");
    let bytes = decode(args)?;
    let id = hash(&bytes);
    put(dir, &id, &bytes)?;
    db.execute(
        "INSERT OR IGNORE INTO attachments(id,size) VALUES(?,?)",
        params![id, bytes.len()],
    )?;
    Ok(json!({"name":name,"id":id}))
}
pub fn read(dir: &Path, args: &Value) -> Result<Value> {
    let id = text(args, "id")?;
    let file = file_path(dir, id)?;
    ensure!(
        fs::metadata(&file)?.len() <= 32 * 1024 * 1024,
        "Open large files from the source library"
    );
    let bytes = fs::read(file)?;
    ensure!(hash(&bytes) == id, "Attachment is damaged");
    Ok(json!({"data":STANDARD.encode(bytes)}))
}
pub fn export(dir: &Path, args: &Value) -> Result<Value> {
    export_data(dir, name(args)?, &decode(args)?[..])
}

pub(crate) fn export_data(dir: &Path, filename: &str, mut input: impl Read) -> Result<Value> {
    let path = dir.join("exports");
    fs::create_dir_all(&path)?;
    // Leave room for the timestamp and uniqueness suffix on filesystems
    // with 255-byte components, preserving the requested file extension.
    let (stem, ext) = match filename.rfind('.') {
        Some(i) if filename.len() - i <= 24 => filename.split_at(i),
        _ => (filename, ""),
    };
    let filename = format!(
        "{}{}",
        &stem[..stem.floor_char_boundary(220 - ext.len())],
        ext
    );
    let file = path.join(format!(
        "{}-{}-{}",
        Utc::now().format("%Y%m%d-%H%M%S-%3f"),
        &uuid::Uuid::new_v4().simple().to_string()[..8],
        filename
    ));
    let mut f = tempfile::NamedTempFile::new_in(&path)?;
    std::io::copy(&mut input, &mut f)?;
    f.as_file().sync_all()?;
    f.persist_noclobber(&file)?;
    Ok(json!({"path":file}))
}
pub(super) fn ids(db: &Connection) -> Result<Vec<String>> {
    let mut q = db.prepare("SELECT id FROM attachments ORDER BY id")?;
    let ids = q
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}
fn unreferenced(
    dir: &Path,
    db: &Connection,
    backed_up: &[String],
) -> Result<Vec<(String, PathBuf)>> {
    let mut candidates = std::collections::HashMap::new();
    for id in backed_up {
        let path = file_path(dir, id)?;
        let elapsed = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|date| date.elapsed().ok());
        if elapsed.is_some_and(|age| age.as_secs() > 30 * 86400) {
            candidates.insert(id.as_str(), path);
        }
    }
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    // Scan immutable blocks, not just the current document: restoring an
    // older revision must also restore the pictures that appeared in it.
    let mut q = db.prepare(
        r#"SELECT id FROM attachments
           EXCEPT SELECT json_extract(snapshot,'$.attachment.id') FROM evidence_revisions
           EXCEPT SELECT attachment_id FROM sources
           EXCEPT SELECT json_extract(c.value,'$.image.id')
              FROM sheets s, json_each(s.cells) c WHERE instr(s.cells,'"image"')>0
           EXCEPT SELECT json_extract(c.value,'$.image.id')
              FROM issues i, json_each(i.original,'$.cells') c
              WHERE i.kind='sheet' AND instr(i.original,'"image"')>0
           EXCEPT SELECT json_extract(body,'$.attrs.image.id')
              FROM document_blocks WHERE json_extract(body,'$.type')='figure'"#,
    )?;
    let mut unused = Vec::new();
    for item in q.query_map([], |r| r.get::<_, String>(0))? {
        let id = item?;
        if let Some(path) = candidates.remove(id.as_str()) {
            unused.push((id, path));
        }
    }
    Ok(unused)
}

fn snapshots(dir: &Path) -> Result<Vec<String>> {
    let root = dir.join("backups");
    fs::create_dir_all(&root)?;
    let mut entries = vec![];
    for item in fs::read_dir(root)? {
        let e = item?;
        if !e.file_name().to_string_lossy().starts_with('.')
            && e.file_type()?.is_dir()
            && e.path().join("manifest.json").is_file()
        {
            entries.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    entries.sort_unstable_by(|a, b| b.cmp(a));
    Ok(entries)
}
pub fn list(dir: &Path) -> Result<Value> {
    Ok(json!(snapshots(dir)?))
}
pub(super) fn file_hash(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}
// All archive operations run under Store::archives. A live connection is
// only pinned until SQLite finishes the copy. Files are content-addressed,
// and neither restore nor cleanup can replace them while the gate is held.
struct Archive {
    name: String,
    path: PathBuf,
    attachments: Vec<String>,
}

impl Archive {
    fn publish(dir: &Path, db: &Connection, kind: &str) -> Result<Self> {
        let root = dir.join("backups");
        fs::create_dir_all(&root)?;
        let name = format!("{}-{kind}", Utc::now().format("%Y-%m-%d_%H-%M-%S-%6f"));
        let temp = tempfile::tempdir_in(&root)?;
        let archive = temp.path();
        let path = archive.join("tauris.db");
        // Pin one WAL snapshot across all backup steps and metadata reads.
        // Without the transaction a busy editor can restart the copy, or a
        // newly uploaded attachment could appear only in the manifest.
        let tx = db.unchecked_transaction()?;
        let schema = schema_version(&tx)?;
        let attachments = ids(&tx)?;
        tx.backup(MAIN_DB, &path, NO_PROGRESS)?;
        tx.commit()?;
        recovery::validate_sqlite(&Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)?;
        recovery::sync_file(&path)?;
        fs::create_dir(archive.join("attachments"))?;
        for id in &attachments {
            let src = file_path(dir, id)?;
            let dst = file_path(archive, id)?;
            fs::copy(src, &dst)?;
            recovery::sync_file(&dst)?;
            ensure!(file_hash(&dst)? == *id, "Damaged attachment {id}");
        }
        let manifest = json!({"schema":schema,"sha256":file_hash(&path)?,"attachments":attachments,"kind":kind});
        fs::write(
            archive.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        let published = root.join(&name);
        recovery::sync_file(&archive.join("manifest.json"))?;
        recovery::sync_dir(&archive.join("attachments"))?;
        recovery::sync_dir(archive)?;
        fs::rename(archive, &published)?;
        recovery::sync_dir(&root)?;
        Ok(Self {
            name,
            path: published,
            attachments,
        })
    }

    fn resume(dir: &Path, name: &str) -> Result<Self> {
        ensure!(
            name.ends_with("-auto") && snapshots(dir)?.iter().any(|item| item == name),
            "Missing pending automatic backup"
        );
        let path = dir.join("backups").join(name);
        let manifest: Value = serde_json::from_slice(&fs::read(path.join("manifest.json"))?)?;
        let database = path.join("tauris.db");
        ensure!(
            manifest["kind"] == "auto" && file_hash(&database)? == manifest["sha256"],
            "Automatic backup checksum mismatch"
        );
        let db =
            Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let attachments = ids(&db)?;
        ensure!(
            manifest["attachments"] == json!(attachments)
                && manifest["schema"] == SCHEMA_VERSION
                && schema_version(&db)? == SCHEMA_VERSION,
            "Automatic backup manifest mismatch"
        );
        for id in &attachments {
            ensure!(
                file_hash(&file_path(&path, id)?)? == *id,
                "Damaged backup attachment {id}"
            );
        }
        Ok(Self {
            name: name.to_owned(),
            path,
            attachments,
        })
    }

    fn secondary(&self) -> Result<()> {
        if let Some(root) = std::env::var_os("TAURIS_BACKUP_DIR").filter(|v| !v.is_empty()) {
            replicate(&self.path, Path::new(&root), &self.name, &self.attachments)?;
        }
        Ok(())
    }
}

pub fn snapshot(dir: &Path, db: &Connection, kind: &str) -> Result<Value> {
    let saved = Archive::publish(dir, db, kind)?;
    let mut result = json!({"name":saved.name,"path":saved.path});
    if kind == "manual" {
        if let Err(err) = saved.secondary() {
            result["warning"] = json!(format!("Local backup saved, secondary copy failed. {err}"));
        }
    }
    Ok(result)
}

fn replicate(src: &Path, root: &Path, name: &str, ids: &[String]) -> Result<()> {
    ensure!(
        root.is_absolute() && root.is_dir(),
        "Choose an existing absolute directory for TAURIS_BACKUP_DIR."
    );
    let published = root.join(name);
    if published.exists() {
        // Retry after a successful replication but interrupted cleanup. Never
        // overwrite a different snapshot or count the local copy twice.
        ensure!(
            published.canonicalize()? != src.canonicalize()?,
            "Use a separate backup directory"
        );
        for entry in ["tauris.db", "manifest.json"] {
            ensure!(
                file_hash(&published.join(entry))? == file_hash(&src.join(entry))?,
                "Secondary backup conflicts with a different snapshot"
            );
        }
        for id in ids {
            ensure!(
                file_hash(&file_path(&published, id)?)? == *id,
                "Invalid secondary attachment"
            );
        }
        return Ok(());
    }
    let staging = tempfile::tempdir_in(root)?;
    let dst = staging.path();
    fs::create_dir(dst.join("attachments"))?;
    for entry in ["tauris.db", "manifest.json"] {
        fs::copy(src.join(entry), dst.join(entry))?;
        recovery::sync_file(&dst.join(entry))?;
        ensure!(
            file_hash(&src.join(entry))? == file_hash(&dst.join(entry))?,
            "Copy failed validation"
        );
    }
    for id in ids {
        let file = file_path(dst, id)?;
        fs::copy(file_path(src, id)?, &file)?;
        recovery::sync_file(&file)?;
        ensure!(
            file_hash(&file)? == *id,
            "Attachment copy failed validation"
        );
    }
    recovery::sync_dir(&dst.join("attachments"))?;
    recovery::sync_dir(dst)?;
    fs::rename(dst, published)?;
    recovery::sync_dir(root)?;
    Ok(())
}
fn retain_automatic(dir: &Path, current: &str) -> Result<()> {
    let mut weeks = std::collections::HashSet::new();
    let mut months = std::collections::HashSet::new();
    let mut retained = 0;
    for name in snapshots(dir)?.into_iter().filter(|n| n.ends_with("-auto")) {
        let Some(date) = name
            .get(..10)
            .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        else {
            continue;
        };
        let folder = dir.join("backups").join(&name);
        let Some(meta) = fs::read(folder.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        if meta["kind"] != "auto" {
            continue;
        }
        retained += 1;
        let week = weeks.len() < 4 && weeks.insert(date.iso_week());
        let month = months.len() < 6 && months.insert((date.year(), date.month()));
        // A clock correction can put the freshly published copy before
        // older snapshots in the date ordering. Always keep this run's copy.
        if retained > 7 && !week && !month && name != current {
            fs::remove_dir_all(folder).context("Could not prune old automatic backup")?;
        }
    }
    Ok(())
}
/// Verify the original before migrating a private, writable copy. Never
/// install a database with a modified schema, even if SQLite can open it.
pub(super) fn stage_backup(dir: &Path, name: &str, temp: &Path) -> Result<PathBuf> {
    ensure!(snapshots(dir)?.iter().any(|v| v == name), "Unknown backup");
    let folder = dir.join("backups").join(name);
    let manifest: Value = serde_json::from_slice(&fs::read(folder.join("manifest.json"))?)?;
    let path = folder.join("tauris.db");
    ensure!(
        file_hash(&path)? == manifest["sha256"],
        "Backup checksum mismatch"
    );
    let src = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    recovery::validate_sqlite(&src)?;
    let version = schema_version(&src)?;
    ensure!(
        (1..=SCHEMA_VERSION).contains(&version) && manifest["schema"] == version,
        "Unsupported backup schema"
    );
    let files = ids(&src)?;
    ensure!(
        manifest["attachments"] == json!(files),
        "Attachment manifest mismatch"
    );
    for id in files {
        ensure!(
            file_hash(&file_path(&folder, &id)?)? == id,
            "Damaged backup file"
        );
    }
    let target = temp.join("tauris.db");
    src.backup(MAIN_DB, &target, NO_PROGRESS)?;
    let staged = Connection::open(target)?;
    staged.pragma_update(None, "foreign_keys", true)?;
    migrate(&staged, version)?;
    journal::init(&staged)?;
    Ok(folder)
}

pub(super) fn publish_attachment(src: &Path, dir: &Path, id: &str) -> Result<()> {
    let target = file_path(dir, id)?;
    if target.is_file() && file_hash(&target)? == id {
        return Ok(());
    }
    let attachments = dir.join("attachments");
    fs::create_dir_all(&attachments)?;
    let mut staged = tempfile::NamedTempFile::new_in(&attachments)?;
    std::io::copy(&mut File::open(file_path(src, id)?)?, &mut staged)?;
    staged.as_file().sync_all()?;
    ensure!(file_hash(staged.path())? == id, "Damaged backup file");
    staged.persist(target)?;
    recovery::sync_dir(&attachments)
}

impl Store {
    pub(super) fn archive_lock(&self) -> Result<MutexGuard<'_, ()>> {
        self.archives
            .lock()
            .map_err(|_| anyhow::anyhow!("Backups unavailable. Restart Tauris."))
    }

    pub(super) fn backup_reader(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(
            self.dir.join("tauris.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        db.busy_timeout(Duration::from_secs(3))?;
        Ok(db)
    }

    /// Both hosts start one independent worker. Never delay the first paint,
    /// keep an abandoned Store alive between checks or depend on reminder traffic.
    pub fn start_maintenance(self: &std::sync::Arc<Self>) -> Result<()> {
        if self.in_recovery() {
            return Ok(());
        }
        self.start_protection()?;
        let owner = std::sync::Arc::downgrade(self);
        std::thread::Builder::new()
            .name("tauris-maintenance".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                while let Some(store) = owner.upgrade() {
                    if let Err(error) = store.run_maintenance() {
                        eprintln!("Scheduled maintenance failed: {error:#}");
                    }
                    drop(store);
                    std::thread::sleep(Duration::from_secs(30 * 60));
                }
            })?;
        Ok(())
    }

    /// Safe to call more than once. The UTC day is only marked complete after
    /// all requested copies have succeeded and the cleanup transaction commits.
    pub fn run_maintenance(&self) -> Result<()> {
        self.maintenance_with(Archive::secondary)
    }

    fn maintenance_with(&self, secondary: impl FnOnce(&Archive) -> Result<()>) -> Result<()> {
        let _archive = self.archive_lock()?;
        if let Err(error) = self.daily(secondary) {
            let db = self.lock()?;
            let tx = db.unchecked_transaction()?;
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES('backup_error',?)",
                [json!(format!("{error:#}")).to_string()],
            )?;
            journal::record(&tx, "backup_error", "system")?;
            tx.commit()?;
            let _ = self.changes.send(json!({"action":"backup_changed"}));
            return Err(error);
        }
        Ok(())
    }

    fn daily(&self, secondary: impl FnOnce(&Archive) -> Result<()>) -> Result<()> {
        let reader = self.backup_reader()?;
        let date = Utc::now().date_naive().to_string();
        if setting(&reader, "last_maintenance")? == date {
            return Ok(());
        }
        let pending = setting(&reader, "pending_backup")?;
        let name = pending.as_str().filter(|name| name.starts_with(&date));
        if name.is_none()
            && !reader.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_items) OR EXISTS(SELECT 1 FROM sheets)
                OR EXISTS(SELECT 1 FROM projects WHERE id!='personal')
                OR EXISTS(SELECT 1 FROM entities) OR EXISTS(SELECT 1 FROM entity_suppressions)
                OR EXISTS(SELECT 1 FROM documents) OR EXISTS(SELECT 1 FROM attachments)",
                [],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(());
        }
        // A disconnected backup drive must not cause a new local copy on
        // every check. Revalidate the saved copy even after a process restart.
        let saved = match name.map(|n| Archive::resume(&self.dir, n)) {
            Some(Ok(saved)) => saved,
            _ => {
                let local = Archive::publish(&self.dir, &reader, "auto")?;
                let db = self.lock()?;
                let tx = db.unchecked_transaction()?;
                tx.execute(
                    "INSERT OR REPLACE INTO settings VALUES('pending_backup',?)",
                    [json!(local.name).to_string()],
                )?;
                journal::record(&tx, "daily_backup", "system")?;
                tx.commit()?;
                local
            }
        };
        secondary(&saved).context("Local backup saved, secondary copy failed")?;
        retain_automatic(&self.dir, &saved.name)?;

        // Reference scans may traverse every historical block. Do them off
        // the writer. If a save raced the scan, defer deleting attachments
        // instead of risking removal of a newly linked file.
        let version = reader.pragma_query_value(None, "data_version", |r| r.get::<_, i64>(0))?;
        let mut unused = unreferenced(&self.dir, &reader, &saved.attachments)?;
        if !unused.is_empty() {
            journal::flush(&self.dir, &reader)?;
        }
        let db = self.lock()?;
        if version != reader.pragma_query_value(None, "data_version", |r| r.get::<_, i64>(0))? {
            unused.clear();
        }
        let tx = db.unchecked_transaction()?;
        let purged = schedule::purge(&tx)? + entities::purge_expired(&tx)?;
        for (id, _) in &unused {
            tx.execute("DELETE FROM attachments WHERE id=?", [id])?;
        }
        tx.execute(
            "DELETE FROM operation_receipts WHERE created_at < datetime('now','-30 days')",
            [],
        )?;
        tx.execute(
            "DELETE FROM settings WHERE key IN ('backup_error','pending_backup')",
            [],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES('last_maintenance',?)",
            [json!(date).to_string()],
        )?;
        journal::record(&tx, "maintenance", "system")?;
        tx.commit()?;
        // Keep the writer until unlinking, so a new upload with the same
        // content ID cannot accidentally lose its file.
        for (_, file) in unused {
            if let Err(e) = fs::remove_file(file) {
                eprintln!("Attachment cleanup: {e}");
            }
        }
        drop(db);
        let _ = self.changes.send(json!({"action":"backup_changed"}));
        if purged > 0 {
            let _ = self.changes.send(json!({"action":"refresh"}));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_waits_for_maintenance_without_blocking_edits_or_reminders() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let app = Store::open(dir.path())?;
        let original = app.call("create_backup", json!({}), "user")?;
        app.call("create_sheet", json!({"title":"First"}), "user")?;
        let safety = std::thread::scope(|scope| -> Result<Value> {
            use std::sync::mpsc::channel;
            let (started, ready) = channel();
            let (resume, paused) = channel();
            let service = &app;
            let worker = scope.spawn(move || {
                service.maintenance_with(|_| {
                    started.send(())?;
                    paused.recv_timeout(Duration::from_secs(10))?;
                    Ok(())
                })
            });
            ready.recv_timeout(Duration::from_secs(10))?;
            let (done, restored) = channel();
            scope.spawn(move || {
                let result =
                    service.call("restore_backup", json!({"name":original["name"]}), "user");
                done.send(result).unwrap();
            });
            assert!(restored.recv_timeout(Duration::from_millis(50)).is_err());
            assert!(app.db.try_lock().is_ok());
            app.call("create_sheet", json!({"title":"While copying"}), "user")?;
            app.dispatch(&|_, _| true)?;
            resume.send(())?;
            worker.join().unwrap()?;
            restored.recv_timeout(Duration::from_secs(10))?
        })?;
        assert_eq!(app.call("list_sheets", json!({}), "user")?, json!([]));
        app.call(
            "restore_backup",
            json!({"name":safety["previous"]["name"]}),
            "user",
        )?;
        assert_eq!(
            app.call("list_sheets", json!({}), "user")?
                .as_array()
                .unwrap()
                .len(),
            2
        );
        Ok(())
    }

    #[test]
    fn entity_only_workspace_expires_trash_after_a_successful_backup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let app = Store::open(dir.path())?;
        let call = |name: &str, args: Value| app.call(name, args, "user");
        for name in ["Expired", "Recent"] {
            let item = call("create_entity", json!({"name":name,"kind":"topic"}))?;
            call("trash_entity", item)?;
        }
        app.lock()?.execute("UPDATE entity_trash SET trashed_at=1 WHERE entity_id=(SELECT id FROM entities WHERE name='Expired')",[])?;
        let trash = || call("list_trashed_entities", json!({}));
        assert!(app.maintenance_with(|_| bail!("Disconnected")).is_err());
        assert_eq!(trash()?.as_array().unwrap().len(), 2);
        app.maintenance_with(|_| Ok(()))?;
        let left = trash()?;
        assert_eq!(left.as_array().unwrap().len(), 1);
        assert_eq!(left[0]["name"], "Recent");
        call(
            "save_research_note",
            json!({"project_id":"personal","title":"@Expired"}),
        )?;
        assert_eq!(call("search_entities", json!({}))?, json!([]));
        let name = &snapshots(dir.path())?[0];
        call("restore_backup", json!({"name":name}))?;
        assert_eq!(trash()?.as_array().unwrap().len(), 2);
        Ok(())
    }

    #[test]
    fn failed_secondary_copy_reuses_the_local_archive_after_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let secondary = dir.path().join("unmounted");
        let task;
        let saved;
        let copy = |archive: &Archive| {
            replicate(
                &archive.path,
                &secondary,
                &archive.name,
                &archive.attachments,
            )
        };
        {
            let app = Store::open(dir.path())?;
            task = app.call(
                "create_deadline",
                json!({"title":"Expired","due_local":"2099-01-01"}),
                "user",
            )?;
            app.call(
                "update_deadline",
                json!({"id":task["id"],"revision":1,"status":"trashed"}),
                "user",
            )?;
            app.lock()?
                .execute("UPDATE deadlines SET trashed_at=1", [])?;
            // Simulate an unavailable secondary volume. Both ordinary queries
            // and writes must be possible even in the middle of replication.
            let err = app
                .maintenance_with(|archive| {
                    assert!(app.archives.try_lock().is_err());
                    assert!(app.reader.try_lock().is_ok());
                    assert!(app.db.try_lock().is_ok());
                    app.call(
                        "create_sheet",
                        json!({"title":"Saved during backup"}),
                        "user",
                    )?;
                    app.dispatch(&|_, _| true)?;
                    copy(archive)
                })
                .unwrap_err();
            assert!(err.to_string().contains("secondary copy failed"));
            assert!(app.call("get_settings", json!({}), "user")?["backup_error"].is_string());
            saved = snapshots(dir.path())?;
            assert_eq!(saved.len(), 1);
        }
        let app = Store::open(dir.path())?;
        assert!(app.maintenance_with(copy).is_err());
        assert_eq!(snapshots(dir.path())?, saved);
        assert!(app
            .lock()?
            .prepare("SELECT id FROM deadlines WHERE id=?")?
            .exists([task["id"].as_str().unwrap()])?);
        fs::create_dir(&secondary)?;
        app.maintenance_with(copy)?;
        app.maintenance_with(|_| bail!("Daily backup ran twice"))?;
        assert_eq!(snapshots(dir.path())?, saved);
        assert!(secondary.join(&saved[0]).join("manifest.json").is_file());
        assert!(app.call("get_settings", json!({}), "user")?["backup_error"].is_null());
        assert!(!app.lock()?.prepare("SELECT 1 FROM deadlines")?.exists([])?);
        let db = Connection::open_with_flags(
            secondary.join(&saved[0]).join("tauris.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        assert!(db.prepare("SELECT 1 FROM deadlines")?.exists([])?);
        assert!(!db.prepare("SELECT 1 FROM sheets")?.exists([])?);
        assert!(app.lock()?.prepare("SELECT 1 FROM sheets")?.exists([])?);
        Ok(())
    }

    #[test]
    fn retention_only_removes_expired_automatic_snapshots() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("backups");
        let save = |name: &str, kind: &str| -> Result<()> {
            let path = root.join(name);
            fs::create_dir_all(&path)?;
            fs::write(path.join("manifest.json"), json!({"kind":kind}).to_string())?;
            Ok(())
        };
        let latest = chrono::NaiveDate::from_ymd_opt(2026, 1, 18).unwrap();
        for days in 0..220 {
            let date = latest - chrono::Duration::days(days);
            save(&format!("{date}_12-00-00-000000-auto"), "auto")?;
        }
        save(".tmp-half-written", "auto")?;
        for kind in ["manual", "before-restore", "before-upgrade"] {
            save(&format!("2020-01-01_12-00-00-000000-{kind}"), kind)?;
        }
        save("2020-01-01_12-00-00-000000-auto", "manual")?;
        let current = "2024-01-01_12-00-00-000000-auto";
        save(current, "auto")?;
        retain_automatic(dir.path(), current)?;
        let retained = snapshots(dir.path())?;
        // Last seven days, one per ISO week (including the year boundary)
        // and one per month, with duplicates counted just once.
        let expected = [
            "2026-01-18",
            "2026-01-17",
            "2026-01-16",
            "2026-01-15",
            "2026-01-14",
            "2026-01-13",
            "2026-01-12",
            "2026-01-11",
            "2026-01-04",
            "2025-12-28",
            "2025-12-31",
            "2025-11-30",
            "2025-10-31",
            "2025-09-30",
            "2025-08-31",
        ];
        for date in expected {
            assert!(retained.contains(&format!("{date}_12-00-00-000000-auto")));
        }
        assert_eq!(retained.len(), expected.len() + 5);
        assert!(retained.iter().any(|name| name == current));
        assert!(retained.iter().all(|name| !name.starts_with('.')));
        Ok(())
    }
}
