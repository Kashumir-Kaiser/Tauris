use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Datelike;
use rusqlite::{backup::Progress, MAIN_DB};
use std::io::{Read, Write};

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
        return Ok(());
    }
    fs::create_dir_all(dir.join("attachments"))?;
    let mut staged = tempfile::NamedTempFile::new_in(dir.join("attachments"))?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(target)?;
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
fn ids(db: &Connection) -> Result<Vec<String>> {
    let mut q = db.prepare("SELECT id FROM attachments ORDER BY id")?;
    let ids = q
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}
pub fn prune_unreferenced(dir: &Path, db: &Connection) -> Result<Vec<PathBuf>> {
    if !db.prepare_cached("SELECT 1 FROM attachments")?.exists([])? {
        return Ok(vec![]);
    }
    // Scan immutable blocks, not just the current document: restoring an
    // older revision must also restore the pictures that appeared in it.
    let mut q = db.prepare(
        r#"SELECT id FROM attachments
           EXCEPT SELECT json_extract(snapshot,'$.attachment.id') FROM evidence_revisions
           EXCEPT SELECT attachment_id FROM sources
           EXCEPT SELECT json_extract(c.value,'$.image.id')
              FROM sheets s, json_each(s.cells) c WHERE instr(s.cells,'"image"')>0
           EXCEPT SELECT json_extract(body,'$.attrs.image.id')
              FROM document_blocks WHERE json_extract(body,'$.type')='figure'"#,
    )?;
    let unused = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut paths = Vec::new();
    for id in unused {
        let path = file_path(dir, &id)?;
        let elapsed = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|date| date.elapsed().ok());
        if elapsed.is_some_and(|age| age.as_secs() > 30 * 86400) {
            db.execute("DELETE FROM attachments WHERE id=?", [&id])?;
            paths.push(path);
        }
    }
    Ok(paths)
}

fn snapshots(dir: &Path) -> Result<Vec<String>> {
    let root = dir.join("backups");
    fs::create_dir_all(&root)?;
    let mut entries = vec![];
    for item in fs::read_dir(root)? {
        let e = item?;
        if e.file_type()?.is_dir() && e.path().join("manifest.json").is_file() {
            entries.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    entries.sort_unstable_by(|a, b| b.cmp(a));
    Ok(entries)
}
pub fn list(dir: &Path) -> Result<Value> {
    Ok(json!(snapshots(dir)?))
}
fn file_hash(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}
pub fn snapshot(dir: &Path, db: &Connection, kind: &str) -> Result<Value> {
    let root = dir.join("backups");
    fs::create_dir_all(&root)?;
    let name = format!("{}-{kind}", Utc::now().format("%Y-%m-%d_%H-%M-%S-%6f"));
    let temp = tempfile::tempdir_in(&root)?;
    let archive = temp.path();
    let path = archive.join("tauris.db");
    db.backup(MAIN_DB, &path, None)?;
    let attachments = ids(db)?;
    fs::create_dir(archive.join("attachments"))?;
    for id in &attachments {
        let src = file_path(dir, id)?;
        let dst = file_path(archive, id)?;
        fs::copy(src, &dst)?;
        ensure!(file_hash(&dst)? == *id, "Damaged attachment {id}");
    }
    let manifest = json!({"schema":schema_version(db)?,"sha256":file_hash(&path)?,"attachments":attachments,"kind":kind});
    fs::write(
        archive.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    let published = root.join(&name);
    fs::rename(archive, &published)?;
    let mut result = json!({"name":name,"path":published});
    // The second directory is explicitly chosen by the owner. External
    // copies are independent and excluded from local retention pruning.
    if matches!(kind, "auto" | "manual") {
        if let Some(secondary) = std::env::var_os("TAURIS_BACKUP_DIR").filter(|v| !v.is_empty()) {
            if let Err(err) = replicate(&published, Path::new(&secondary), &name, &attachments) {
                result["warning"] =
                    json!(format!("Local backup saved, secondary copy failed. {err}"));
            }
        }
    }
    Ok(result)
}

fn replicate(src: &Path, root: &Path, name: &str, ids: &[String]) -> Result<()> {
    ensure!(
        root.is_absolute() && root.is_dir(),
        "Choose an existing absolute directory for TAURIS_BACKUP_DIR."
    );
    let staging = tempfile::tempdir_in(root)?;
    let dst = staging.path();
    fs::create_dir(dst.join("attachments"))?;
    for entry in ["tauris.db", "manifest.json"] {
        fs::copy(src.join(entry), dst.join(entry))?;
        ensure!(
            file_hash(&src.join(entry))? == file_hash(&dst.join(entry))?,
            "Copy failed validation"
        );
    }
    for id in ids {
        let file = file_path(dst, id)?;
        fs::copy(file_path(src, id)?, &file)?;
        ensure!(
            file_hash(&file)? == *id,
            "Attachment copy failed validation"
        );
    }
    fs::rename(dst, root.join(name))?;
    Ok(())
}
pub fn daily(dir: &Path, db: &Connection) -> Result<Option<String>> {
    let result = snapshot(dir, db, "auto")?;
    let mut weeks = std::collections::HashSet::new();
    let mut months = std::collections::HashSet::new();
    for (i, name) in snapshots(dir)?
        .into_iter()
        .filter(|n| n.ends_with("-auto"))
        .enumerate()
    {
        let Some(date) = name
            .get(..10)
            .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        else {
            continue;
        };
        let week = weeks.len() < 4 && weeks.insert(date.iso_week());
        let month = months.len() < 6 && months.insert((date.year(), date.month()));
        if i >= 7 && !week && !month {
            let folder = dir.join("backups").join(name);
            let Some(meta) = fs::read(folder.join("manifest.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            if meta["kind"] == "auto" {
                if let Err(e) = fs::remove_dir_all(folder) {
                    eprintln!("Could not prune old snapshot: {e}");
                }
            }
        }
    }
    Ok(result["warning"].as_str().map(String::from))
}
pub fn restore(dir: &Path, db: &mut Connection, name: &str) -> Result<Value> {
    ensure!(snapshots(dir)?.iter().any(|v| v == name), "Unknown backup");
    let folder = dir.join("backups").join(name);
    let manifest: Value = serde_json::from_slice(&fs::read(folder.join("manifest.json"))?)?;
    let mut path = folder.join("tauris.db");
    ensure!(
        file_hash(&path)? == manifest["sha256"],
        "Backup checksum mismatch"
    );
    let mut src = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    ensure!(
        src.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "Corrupted snapshot"
    );
    ensure!(
        !src.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "Broken database references"
    );
    let version = schema_version(&src)?;
    ensure!(
        (1..=SCHEMA_VERSION).contains(&version) && manifest["schema"] == version,
        "Unsupported backup schema"
    );
    // Upgrade a disposable copy before comparing schema and replacing the
    // live database. Failure leaves the backup and live database unchanged.
    let staging;
    if version < SCHEMA_VERSION {
        staging = tempfile::tempdir_in(dir)?;
        path = staging.path().join("upgraded.db");
        src.backup(MAIN_DB, &path, None)?;
        src = Connection::open(&path)?;
        migrate(&src, version)?;
    }
    // A valid SQLite database could still be a backup of a different app.
    let mut tables=db.prepare("SELECT type,name,sql FROM sqlite_master WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%'")?;
    let mut schema = tables.query([])?;
    while let Some(row) = schema.next()? {
        let expected: String = row.get(2)?;
        let actual: Option<String> = src
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type=? AND name=?",
                params![row.get::<_, String>(0)?, row.get::<_, String>(1)?],
                |r| r.get(0),
            )
            .optional()?;
        ensure!(
            actual.as_ref() == Some(&expected),
            "Backup has an incompatible table or index"
        );
    }
    drop(schema);
    drop(tables);
    let files = ids(&src)?;
    ensure!(
        manifest["attachments"] == json!(files),
        "Attachment manifest mismatch"
    );
    for id in &files {
        ensure!(
            file_hash(&file_path(&folder, id)?)? == *id,
            "Damaged backup file"
        );
    }
    for id in &files {
        let target = file_path(dir, id)?;
        if target.is_file() && file_hash(&target)? == *id {
            continue;
        }
        // A book may be hundreds of MiB. Restore it with bounded memory.
        let attachments = dir.join("attachments");
        fs::create_dir_all(&attachments)?;
        let mut staged = tempfile::NamedTempFile::new_in(attachments)?;
        std::io::copy(&mut File::open(file_path(&folder, id)?)?, &mut staged)?;
        staged.as_file().sync_all()?;
        ensure!(file_hash(staged.path())? == *id, "Damaged backup file");
        staged.persist(target)?;
    }
    let safety = snapshot(dir, db, "before-restore")?;
    drop(src);
    db.restore(MAIN_DB, &path, None::<fn(Progress)>)?;
    Ok(json!({"previous":safety}))
}
