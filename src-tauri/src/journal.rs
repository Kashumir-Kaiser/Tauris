//! Transactional point-in-time recovery. One writer captures *effects* (also
//! FK cascades and trigger writes) into the same transaction as the edit.
//! A separate worker exports ordered segments and immutable attachment bytes.
use super::{files, recovery::sync_dir, schema_version};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use rusqlite::{
    backup::NO_PROGRESS,
    config::DbConfig,
    params, params_from_iter,
    types::{Value as Sql, ValueRef},
    Connection, OpenFlags, OptionalExtension, Row, MAIN_DB,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const DAY: i64 = 86_400_000;
const QUEUE: &str = "CREATE TABLE IF NOT EXISTS journal_head(
    id INTEGER PRIMARY KEY CHECK(id=1),branch TEXT NOT NULL,seq INTEGER NOT NULL,
    at_ms INTEGER NOT NULL,digest TEXT NOT NULL,schema_version INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS journal_outbox(
    seq INTEGER PRIMARY KEY,at_ms INTEGER NOT NULL,actor TEXT NOT NULL,action TEXT NOT NULL,
    previous TEXT NOT NULL,digest TEXT NOT NULL,refs TEXT NOT NULL,payload BLOB NOT NULL
);";

#[derive(Debug)]
struct Head {
    branch: String,
    seq: i64,
    at: i64,
    digest: String,
    schema: i64,
}
fn state(db: &Connection) -> Result<Head> {
    Ok(db
        .prepare_cached(
            "SELECT branch,seq,at_ms,digest,schema_version FROM journal_head WHERE id=1",
        )?
        .query_row([], |r| {
            Ok(Head {
                branch: r.get(0)?,
                seq: r.get(1)?,
                at: r.get(2)?,
                digest: r.get(3)?,
                schema: r.get(4)?,
            })
        })?)
}

pub fn head(db: &Connection) -> Result<i64> {
    Ok(db
        .prepare_cached("SELECT seq FROM journal_head WHERE id=1")?
        .query_row([], |r| r.get(0))?)
}

// New timeline for an activated restore. The previous timeline lives on disk.
pub fn reset(db: &Connection) -> Result<()> {
    db.execute_batch(QUEUE)?;
    let branch = Uuid::new_v4().to_string();
    let digest = format!("{:x}", Sha256::digest(branch.as_bytes()));
    db.execute("DELETE FROM journal_outbox", [])?;
    db.execute(
        "INSERT OR REPLACE INTO journal_head VALUES(1,?,0,?,?,?)",
        params![
            branch,
            Utc::now().timestamp_millis(),
            digest,
            schema_version(db)?
        ],
    )?;
    Ok(())
}

fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
struct Shape {
    columns: Vec<String>,
    key: Vec<String>,
}
impl Shape {
    fn filter(&self) -> String {
        self.key
            .iter()
            .map(|k| format!("{} IS ?", ident(k)))
            .collect::<Vec<_>>()
            .join(" AND ")
    }
    fn fields(&self) -> String {
        self.columns
            .iter()
            .map(|k| ident(k))
            .collect::<Vec<_>>()
            .join(",")
    }
}
fn tables(db: &Connection) -> Result<HashMap<String, Shape>> {
    let mut result = HashMap::new();
    let mut list = db.prepare(
        "SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'
        AND name NOT GLOB 'sqlite_*' AND name NOT GLOB 'journal_*' AND name!='sheet_values'",
    )?;
    let mut info = db.prepare("SELECT name,pk FROM pragma_table_info(?) ORDER BY cid")?;
    for name in list.query_map([], |r| r.get::<_, String>(0))? {
        let name = name?;
        let mut cols = Vec::new();
        let mut keys = Vec::new();
        for pair in info.query_map([&name], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })? {
            let (col, order) = pair?;
            if order > 0 {
                keys.push((order, col.clone()));
            }
            cols.push(col);
        }
        ensure!(
            !keys.is_empty(),
            "Recovery requires a primary key on {name}"
        );
        keys.sort_by_key(|p| p.0);
        result.insert(
            name,
            Shape {
                columns: cols,
                key: keys.into_iter().map(|p| p.1).collect(),
            },
        );
    }
    Ok(result)
}

/// Install only on the live writer. TEMP triggers never travel with a backup.
pub fn init(db: &Connection) -> Result<()> {
    let old=db.prepare("SELECT name FROM sqlite_temp_master WHERE type='trigger' AND name GLOB 'journal_touch_*'")?
        .query_map([],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for name in old {
        db.execute_batch(&format!("DROP TRIGGER temp.{}", ident(&name)))?;
    }
    db.execute_batch(QUEUE)?;
    if !db.prepare("SELECT 1 FROM journal_head")?.exists([])?
        || state(db)?.schema != schema_version(db)?
    {
        reset(db)?;
    }
    db.execute_batch("DROP TABLE IF EXISTS temp.journal_touched;
        DROP TABLE IF EXISTS temp.journal_shapes;
        CREATE TEMP TABLE journal_touched(tbl TEXT,pk TEXT,old_cells TEXT,PRIMARY KEY(tbl,pk)) WITHOUT ROWID;
        CREATE TEMP TABLE journal_shapes(tbl TEXT PRIMARY KEY,lookup TEXT,cell_index INTEGER) WITHOUT ROWID;")?;
    for (table, shape) in tables(db)? {
        let t = ident(&table);
        let literal = table.replace('\'', "''");
        let lookup = format!(
            "SELECT {} FROM main.{t} WHERE {}",
            shape.fields(),
            shape.filter()
        );
        let cell = if table == "sheets" {
            shape.columns.iter().position(|c| c == "cells")
        } else {
            None
        };
        db.execute(
            "INSERT INTO journal_shapes VALUES(?,?,?)",
            params![table, lookup, cell],
        )?;
        let key = |row: &str| {
            format!(
                "json_array({})",
                shape
                    .key
                    .iter()
                    .map(|col| format!("{row}.{}", ident(col)))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        let new = key("NEW");
        let old = key("OLD");
        for (event, pk, row) in [
            ("INSERT", &new, "NEW"),
            ("UPDATE", &old, "OLD"),
            ("DELETE", &old, "OLD"),
        ] {
            let guard = if table == "settings" {
                format!(
                    "WHEN {row}.key NOT IN ('last_maintenance','backup_error','pending_backup')"
                )
            } else {
                String::new()
            };
            let previous = if cell.is_some() && row == "OLD" {
                "OLD.cells"
            } else {
                "NULL"
            };
            let moved = if event == "UPDATE" {
                format!(
                    "INSERT INTO journal_touched(tbl,pk) SELECT '{literal}',{new}
                    WHERE {new}!={old} ON CONFLICT DO NOTHING;"
                )
            } else {
                String::new()
            };
            let trigger = ident(&format!("journal_touch_{event}_{table}"));
            db.execute_batch(&format!("CREATE TEMP TRIGGER {trigger} AFTER {event} ON main.{t} {guard} BEGIN
                INSERT INTO journal_touched VALUES('{literal}',{pk},{previous}) ON CONFLICT DO NOTHING;
                {moved} END;"))?;
        }
    }
    Ok(())
}

fn atom(value: ValueRef<'_>) -> rusqlite::Result<Value> {
    Ok(match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!({"real":f.to_bits()}),
        ValueRef::Text(s) => json!(std::str::from_utf8(s)?),
        ValueRef::Blob(b) => json!({"bytes":STANDARD.encode(b)}),
    })
}
fn sql(values: &[Value]) -> Result<Vec<Sql>> {
    values
        .iter()
        .map(|v| {
            Ok(match v {
                Value::Null => Sql::Null,
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        Sql::Integer(i)
                    } else {
                        Sql::Real(n.as_f64().context("Bad number")?)
                    }
                }
                Value::String(s) => Sql::Text(s.clone()),
                Value::Object(_) if v.get("real").is_some() => Sql::Real(f64::from_bits(
                    v["real"].as_u64().context("Invalid real value")?,
                )),
                Value::Object(_) => {
                    Sql::Blob(STANDARD.decode(v["bytes"].as_str().context("Invalid blob")?)?)
                }
                _ => bail!("Bad recovery value"),
            })
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Change(String, Vec<Value>, Option<Vec<Value>>);
#[derive(Debug)]
struct Entry {
    seq: i64,
    at: i64,
    actor: String,
    action: String,
    prev: String,
    digest: String,
    refs: String,
    data: Vec<u8>,
}
impl Entry {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            seq: row.get(0)?,
            at: row.get(1)?,
            actor: row.get(2)?,
            action: row.get(3)?,
            prev: row.get(4)?,
            digest: row.get(5)?,
            refs: row.get(6)?,
            data: row.get(7)?,
        })
    }
    fn checksum(&self, branch: &str, schema: i64) -> Result<String> {
        let mut hash = Sha256::new();
        serde_json::to_writer(
            &mut hash,
            &(
                branch,
                schema,
                self.seq,
                self.at,
                &self.actor,
                &self.action,
                &self.prev,
                &self.refs,
            ),
        )?;
        hash.update(&self.data);
        Ok(format!("{:x}", hash.finalize()))
    }
    fn verify(&self, state: &mut Head) -> Result<()> {
        ensure!(
            self.seq == state.seq + 1
                && self.prev == state.digest
                && self.at >= state.at
                && self.digest == self.checksum(&state.branch, state.schema)?,
            "Missing or corrupted recovery segment at commit {}",
            state.seq + 1
        );
        state.seq = self.seq;
        state.at = self.at;
        state.digest = self.digest.clone();
        Ok(())
    }
    fn insert(&self, db: &Connection, table: &str) -> Result<()> {
        db.prepare_cached(&format!("INSERT INTO {table} VALUES(?,?,?,?,?,?,?,?)"))?
            .execute(params![
                self.seq,
                self.at,
                self.actor,
                self.action,
                self.prev,
                self.digest,
                self.refs,
                self.data
            ])?;
        Ok(())
    }
}

// Full images on insert. Sheet edits only pay history storage for cells
// actually changed or removed. JSON null is a tombstone, never a valid cell.
fn cell_changes(old: &str, new: &str) -> Result<Value> {
    if old == new {
        return Ok(json!({}));
    }
    let old: serde_json::Map<String, Value> = serde_json::from_str(old)?;
    let mut updates: serde_json::Map<String, Value> = serde_json::from_str(new)?;
    for (id, cell) in old {
        match updates.get(&id) {
            None => {
                updates.insert(id, Value::Null);
            }
            Some(v) if v == &cell => {
                updates.remove(&id);
            }
            _ => (),
        }
    }
    Ok(Value::Object(updates))
}

pub fn record(db: &Connection, action: &str, actor: &str) -> Result<()> {
    record_at(db, action, actor, Utc::now().timestamp_millis())
}

fn record_at(db: &Connection, action: &str, actor: &str, now: i64) -> Result<()> {
    ensure!(
        !db.is_autocommit(),
        "Capture changes within the write transaction"
    );
    let mut touched = db.prepare_cached(
        "SELECT tbl,pk,old_cells,lookup,cell_index
        FROM temp.journal_touched JOIN temp.journal_shapes USING(tbl) ORDER BY tbl,pk",
    )?;
    let mut rows = touched.query([])?;
    let mut changes = Vec::new();
    let mut refs = Vec::new();
    while let Some(r) = rows.next()? {
        let table: String = r.get(0)?;
        let pk: Vec<Value> = serde_json::from_str(r.get_ref(1)?.as_str()?)?;
        let mut find = db.prepare_cached(r.get_ref(3)?.as_str()?)?;
        let mut image = find
            .query_row(params_from_iter(sql(&pk)?), |row| {
                (0..row.as_ref().column_count())
                    .map(|i| atom(row.get_ref(i)?))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .optional()?;
        if let (Some(values), Some(old), Some(index)) = (
            &mut image,
            r.get_ref(2)?.as_str_or_null()?,
            r.get::<_, Option<usize>>(4)?,
        ) {
            values[index] =
                cell_changes(old, values[index].as_str().context("Missing sheet data")?)?;
        }
        if table == "attachments" {
            refs.push((pk[0].clone(), image.is_some()));
        }
        changes.push(Change(table, pk, image));
    }
    drop(rows);
    if changes.is_empty() {
        return Ok(());
    }
    let s = state(db)?;
    let mut data = ZlibEncoder::new(Vec::new(), Compression::fast());
    {
        let mut writer = BufWriter::new(&mut data);
        serde_json::to_writer(&mut writer, &changes)?;
        writer.flush()?;
    }
    let mut entry = Entry {
        seq: s.seq + 1,
        at: now.max(s.at),
        actor: actor.into(),
        action: action.into(),
        prev: s.digest,
        digest: String::new(),
        refs: serde_json::to_string(&refs)?,
        data: data.finish()?,
    };
    entry.digest = entry.checksum(&s.branch, s.schema)?;
    entry.insert(db, "journal_outbox")?;
    db.prepare_cached("UPDATE journal_head SET seq=?,at_ms=?,digest=? WHERE id=1")?
        .execute(params![entry.seq, entry.at, entry.digest])?;
    db.execute("DELETE FROM temp.journal_touched", [])?;
    Ok(())
}

const ARCHIVE:&str="CREATE TABLE IF NOT EXISTS mirror_status(id INTEGER PRIMARY KEY,seq INTEGER);
CREATE TABLE IF NOT EXISTS bases(seq INTEGER PRIMARY KEY,at_ms INTEGER NOT NULL,
    digest TEXT NOT NULL,checksum TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS objects(id TEXT PRIMARY KEY,removed INTEGER);
CREATE INDEX IF NOT EXISTS prunable_objects ON objects(removed) WHERE removed IS NOT NULL;
CREATE TABLE IF NOT EXISTS segments(seq INTEGER PRIMARY KEY,at_ms INTEGER NOT NULL,actor TEXT NOT NULL,
    action TEXT NOT NULL,previous TEXT NOT NULL,digest TEXT NOT NULL,refs TEXT NOT NULL,payload BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS segment_time ON segments(at_ms,seq);";
const WINDOW: i64 = 7 * DAY;
fn ro(path: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}
fn path(dir: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        Uuid::parse_str(id)?.to_string() == id,
        "Invalid recovery branch"
    );
    let p = dir.join("history").join(id);
    ensure!(!p.is_symlink(), "Unsafe recovery directory");
    Ok(p)
}
fn catalog(p: &Path) -> Result<Connection> {
    let file = p.join("history.db");
    ensure!(!file.is_symlink(), "Unsafe recovery catalog");
    // A power failure during a DELETE-mode SQLite commit can leave a hot
    // rollback journal. SQLite needs write access to roll it back on read.
    if p.join("history.db-journal").is_file() {
        return Ok(Connection::open_with_flags(
            file,
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?);
    }
    ro(&file).context("Recovery catalog unavailable")
}
fn archive(p: &Path) -> Result<Connection> {
    let file = p.join("history.db");
    ensure!(!file.is_symlink(), "Unsafe recovery catalog");
    let db = Connection::open(file)?;
    db.execute_batch("PRAGMA synchronous=EXTRA; PRAGMA busy_timeout=3000;")?;
    Ok(db)
}
fn set_state(db: &Connection, s: &Head) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO journal_head VALUES(1,?,?,?,?,?)",
        params![s.branch, s.seq, s.at, s.digest, s.schema],
    )?;
    Ok(())
}
fn hash(path: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}
fn copy_verified(src: &Path, dst: &Path, checksum: &str) -> Result<()> {
    let parent = dst.parent().context("Invalid history path")?;
    if !parent.exists() {
        fs::create_dir_all(parent)?;
        if let Some(grandparent) = parent.parent() {
            sync_dir(grandparent)?;
        }
    }
    ensure!(
        !src.is_symlink() && !dst.is_symlink(),
        "Unsafe history file"
    );
    let mut file = tempfile::Builder::new().prefix(TEMP).tempfile_in(parent)?;
    std::io::copy(&mut File::open(src)?, &mut file)?;
    file.as_file().sync_all()?;
    ensure!(hash(file.path())? == checksum, "Damaged recovery file");
    file.persist(dst)?;
    sync_dir(parent)
}
fn publish_object(src: &Path, dst: &Path, id: &str) -> Result<()> {
    let target = files::file_path(dst, id)?;
    if !target.is_file() {
        copy_verified(&files::file_path(src, id)?, &target, id)?;
    }
    Ok(())
}
fn dbfile(dir: &Path, seq: i64) -> PathBuf {
    dir.join(format!("base-{seq}.db"))
}

const TEMP: &str = ".tauris-journal-";
fn scratch(dir: &Path) -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new().prefix(TEMP).tempdir_in(dir)?)
}
// Run only under exclusive workspace ownership or the archive gate. Never
// sweep user-named files or staging areas in a shared mirror directory.
fn cleanup(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        if !e.file_name().to_string_lossy().starts_with(TEMP) {
            continue;
        }
        let kind = e.file_type()?;
        if kind.is_dir() {
            fs::remove_dir_all(e.path())?
        } else if kind.is_file() {
            fs::remove_file(e.path())?
        }
    }
    Ok(())
}

// The base and its sequence number are taken under the same read snapshot.
// Remove the transactional outbox from the disposable copy only.
fn baseline(dir: &Path, live: &Connection, s: &Head, p: &Path, history: &Connection) -> Result<()> {
    let stage = scratch(p)?;
    let target = stage.path().join("base.db");
    live.backup(MAIN_DB, &target, NO_PROGRESS)?;
    let base = Connection::open(&target)?;
    ensure!(
        state(&base)?.digest == s.digest,
        "Recovery baseline changed during capture"
    );
    base.execute_batch(
        "PRAGMA journal_mode=DELETE; DELETE FROM journal_outbox; DELETE FROM sheet_values;",
    )?;
    let tx = history.unchecked_transaction()?;
    for row in base
        .prepare("SELECT id FROM attachments")?
        .query_map([], |r| r.get::<_, String>(0))?
    {
        let id = row?;
        publish_object(dir, p, &id)?;
        tx.prepare_cached("INSERT OR IGNORE INTO objects VALUES(?,NULL)")?
            .execute([id])?;
    }
    drop(base);
    File::options().write(true).open(&target)?.sync_all()?;
    let checksum = hash(&target)?;
    let final_path = dbfile(p, s.seq);
    if final_path.try_exists()? {
        ensure!(
            !tx.prepare("SELECT 1 FROM bases WHERE seq=?")?
                .exists([s.seq])?,
            "Duplicate recovery baseline"
        );
        // A crash after the rename, before the catalog transaction. The
        // unindexed file is never trusted, even if it looks complete.
        fs::remove_file(&final_path)?;
    }
    fs::rename(target, final_path)?;
    sync_dir(p)?;
    tx.execute(
        "INSERT INTO bases VALUES(?,?,?,?)",
        params![s.seq, s.at, s.digest, checksum],
    )?;
    set_state(&tx, s)?;
    tx.commit()?;
    Ok(())
}

pub fn ensure_base(dir: &Path, db: &Connection) -> Result<()> {
    let s = state(db)?;
    let p = path(dir, &s.branch)?;
    let root = dir.join("history");
    cleanup(&root)?;
    if p.exists() {
        cleanup(&p)?;
        let history = catalog(&p)?;
        let cut = state(&history)?;
        ensure!(
            cut.branch == s.branch && cut.seq <= s.seq && cut.schema == s.schema,
            "Recovery history belongs to a different workspace generation"
        );
        return Ok(());
    }
    fs::create_dir_all(&root)?;
    sync_dir(dir)?;
    let temp = scratch(&root)?;
    let history = archive(temp.path())?;
    history.execute_batch(QUEUE)?;
    history.execute_batch(ARCHIVE)?;
    let tx = db.unchecked_transaction()?;
    ensure!(
        head(&tx)? == s.seq,
        "Workspace changed while seeding recovery"
    );
    baseline(dir, &tx, &s, temp.path(), &history)?;
    tx.commit()?;
    drop(history);
    sync_dir(temp.path())?;
    fs::rename(temp.path(), p)?;
    sync_dir(&root)
}

// A schema change starts a fresh timeline. Preserve the final committed tail
// of the previous branch locally even when the mirror drive is unavailable.
pub fn archive_before_upgrade(dir: &Path, db: &Connection) -> Result<()> {
    if !db
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='journal_head'")?
        .exists([])?
    {
        return Ok(());
    }
    ensure_base(dir, db)?;
    let tip = state(db)?;
    let folder = path(dir, &tip.branch)?;
    let history = archive(&folder)?;
    drain(db, "journal_outbox", dir, &history, &folder, &tip)
}

fn drain(
    src: &Connection,
    table: &str,
    from: &Path,
    history: &Connection,
    p: &Path,
    tip: &Head,
) -> Result<()> {
    let mut cut = state(history)?;
    ensure!(
        cut.branch == tip.branch && cut.seq <= tip.seq && cut.schema == tip.schema,
        "Unexpected history generation"
    );
    let mut q = src.prepare(&format!(
        "SELECT * FROM {table} WHERE seq>? AND seq<=? ORDER BY seq LIMIT 128"
    ))?;
    while cut.seq < tip.seq {
        let before = cut.seq;
        let tx = history.unchecked_transaction()?;
        for row in q.query_map(params![before, tip.seq], Entry::read)? {
            let e = row?;
            e.verify(&mut cut)?;
            if e.refs != "[]" {
                for (id, added) in serde_json::from_str::<Vec<(String, bool)>>(&e.refs)? {
                    if added {
                        publish_object(from, p, &id)?;
                    }
                    tx.execute(
                        "INSERT OR REPLACE INTO objects VALUES(?,?)",
                        params![id, (!added).then_some(e.seq)],
                    )?;
                }
            }
            e.insert(&tx, "segments")?;
        }
        ensure!(
            before < cut.seq,
            "Missing recovery changes after commit {before}"
        );
        if cut.seq == tip.seq {
            ensure!(cut.digest == tip.digest, "Recovery head mismatch");
        }
        set_state(&tx, &cut)?;
        tx.commit()?;
    }
    ensure!(cut.digest == tip.digest, "Recovery head mismatch");
    Ok(())
}

fn floor(history: &Connection) -> Result<(i64, i64)> {
    Ok(history.query_row(
        "SELECT seq,at_ms FROM bases ORDER BY seq LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}
fn rotate(history: &Connection, p: &Path) -> Result<()> {
    let cutoff = Utc::now().timestamp_millis() - WINDOW;
    let Some(keep) = history
        .query_row(
            "SELECT seq FROM bases WHERE at_ms<=? ORDER BY seq DESC LIMIT 1",
            [cutoff],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(());
    };
    if floor(history)?.0 >= keep {
        return Ok(());
    }
    let checksum: String =
        history.query_row("SELECT checksum FROM bases WHERE seq=?", [keep], |r| {
            r.get(0)
        })?;
    ensure!(
        hash(&dbfile(p, keep))? == checksum,
        "Cannot expire history with a damaged recovery baseline"
    );
    let tx = history.unchecked_transaction()?;
    let obsolete = tx
        .prepare("SELECT seq FROM bases WHERE seq<?")?
        .query_map([keep], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let unlinked = tx
        .prepare("SELECT id FROM objects WHERE removed<=?")?
        .query_map([keep], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    tx.execute("DELETE FROM segments WHERE seq<=?", [keep])?;
    tx.execute("DELETE FROM bases WHERE seq<?", [keep])?;
    tx.execute("DELETE FROM objects WHERE removed<=?", [keep])?;
    tx.commit()?;
    for seq in obsolete {
        fs::remove_file(dbfile(p, seq))?;
    }
    for id in unlinked {
        fs::remove_file(files::file_path(p, &id)?)?;
    }
    Ok(())
}
fn mirror_dir() -> Option<PathBuf> {
    std::env::var_os("TAURIS_BACKUP_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}
// Do not attribute a previously configured destination's successful flush
// to a different drive. Reading status never touches the removable drive.
fn mirror_key(root: &Path) -> i64 {
    let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
    i64::from_le_bytes(digest[..8].try_into().expect("SHA-256 digest length"))
}
fn copy_bases(src: &Connection, from: &Path, dst: &Connection, to: &Path) -> Result<()> {
    let last = dst.query_row("SELECT coalesce(max(seq),-1) FROM bases", [], |r| {
        r.get::<_, i64>(0)
    })?;
    let mut q =
        src.prepare("SELECT seq,at_ms,digest,checksum FROM bases WHERE seq>? ORDER BY seq")?;
    let mut rows = q.query([last])?;
    while let Some(r) = rows.next()? {
        let seq = r.get::<_, i64>(0)?;
        let sum = r.get_ref(3)?.as_str()?;
        copy_verified(&dbfile(from, seq), &dbfile(to, seq), sum)?;
        dst.execute(
            "INSERT INTO bases VALUES(?,?,?,?)",
            params![seq, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, sum],
        )?;
    }
    Ok(())
}
fn mirror(root: &Path, src: &Connection, from: &Path, tip: &Head) -> Result<()> {
    ensure!(
        root.is_absolute() && root.is_dir(),
        "Secondary recovery directory is unavailable"
    );
    let to = path(root, &tip.branch)?;
    if !to.exists() {
        fs::create_dir_all(root.join("history"))?;
        sync_dir(root)?;
        let staged = scratch(&root.join("history"))?;
        let p = staged.path();
        let dst = archive(p)?;
        dst.execute_batch(QUEUE)?;
        dst.execute_batch(ARCHIVE)?;
        copy_bases(src, from, &dst, p)?;
        let tx = dst.unchecked_transaction()?;
        let mut q = src.prepare("SELECT id,removed FROM objects")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let id = r.get_ref(0)?.as_str()?;
            publish_object(from, p, id)?;
            tx.execute(
                "INSERT INTO objects VALUES(?,?)",
                params![id, r.get::<_, Option<i64>>(1)?],
            )?;
        }
        let mut base = state(src)?;
        (base.seq, base.at, base.digest) = src.query_row(
            "SELECT seq,at_ms,digest FROM bases ORDER BY seq LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        set_state(&tx, &base)?;
        tx.commit()?;
        drain(src, "segments", from, &dst, p, tip)?;
        drop(dst);
        sync_dir(p)?;
        fs::rename(p, to)?;
        sync_dir(&root.join("history"))?;
    } else {
        ensure!(
            to.canonicalize()? != from.canonicalize()?,
            "Choose a separate recovery location"
        );
        let dst = archive(&to)?;
        drain(src, "segments", from, &dst, &to, tip)?;
        copy_bases(src, from, &dst, &to)?;
        rotate(&dst, &to)?;
    }
    Ok(())
}

/// Call under the archive gate, using a separate read connection. Only a
/// short, explicit trim on the writer is needed after this succeeds.
pub fn flush(dir: &Path, db: &Connection) -> Result<()> {
    let tip = state(db)?;
    let p = path(dir, &tip.branch)?;
    let history = archive(&p)?;
    drain(db, "journal_outbox", dir, &history, &p, &tip)?;
    let (seq, at): (i64, i64) = history.query_row(
        "SELECT seq,at_ms FROM bases ORDER BY seq DESC LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if tip.seq > seq && Utc::now().timestamp_millis() - at >= DAY {
        let tx = db.unchecked_transaction()?;
        let pinned = state(&tx)?;
        if pinned.seq == tip.seq {
            baseline(dir, &tx, &pinned, &p, &history)?;
        }
        tx.commit()?;
    }
    if let Some(root) = mirror_dir() {
        mirror(&root, &history, &p, &tip).context("Failed to mirror local recovery history")?;
        history.execute("INSERT INTO mirror_status VALUES(?,?) ON CONFLICT(id) DO UPDATE SET seq=excluded.seq WHERE seq!=excluded.seq",[mirror_key(&root),tip.seq])?;
    }
    rotate(&history, &p)?;
    Ok(())
}

pub fn trim(db: &Connection, dir: &Path) -> Result<()> {
    let live = state(db)?;
    let archived = state(&catalog(&path(dir, &live.branch)?)?)?;
    ensure!(
        archived.branch == live.branch && archived.seq <= live.seq,
        "Invalid archive watermark"
    );
    if let Some(digest) = db
        .query_row(
            "SELECT digest FROM journal_outbox WHERE seq=?",
            [archived.seq],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        ensure!(digest == archived.digest, "Archive failed validation");
    }
    db.execute(
        "DELETE FROM journal_outbox WHERE seq IN
        (SELECT seq FROM journal_outbox WHERE seq<=? ORDER BY seq LIMIT 256)",
        [archived.seq],
    )?;
    Ok(())
}

fn branches(dir: &Path) -> Result<Vec<Value>> {
    let mut list = Vec::new();
    let root = dir.join("history");
    if !root.is_dir() {
        return Ok(list);
    }
    let mirror = mirror_dir().as_deref().map(mirror_key);
    for item in fs::read_dir(&root)? {
        let item = item?;
        if !item.file_type()?.is_dir() {
            continue;
        }
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        let Ok(p) = path(dir, &name) else { continue };
        let Ok(h) = catalog(&p) else { continue };
        if let Ok(summary) = h.query_row(
            "SELECT j.seq, j.at_ms, b.seq, b.at_ms, m.seq
             FROM journal_head j CROSS JOIN bases b LEFT JOIN mirror_status m ON m.id=?
             WHERE j.id=1 AND j.branch=? ORDER BY b.seq LIMIT 1",
            params![mirror, name],
            |row| {
                Ok(json!({
                    "branch":name,"sequence":row.get::<_,i64>(0)?,"latest_ms":row.get::<_,i64>(1)?,
                    "oldest_sequence":row.get::<_,i64>(2)?,"oldest_ms":row.get::<_,i64>(3)?,
                    "mirrored_sequence":row.get::<_,Option<i64>>(4)?
                }))
            },
        ) {
            list.push(summary);
        }
    }
    list.sort_by_key(|v| std::cmp::Reverse(v["latest_ms"].as_i64()));
    Ok(list)
}
fn summary(dir: &Path, live: Option<&Connection>) -> Result<Value> {
    let mut list = branches(dir)?;
    let current = live.map(state).transpose()?;
    let mut top = if let Some(s) = &current {
        list.iter()
            .find(|v| v["branch"] == s.branch)
            .cloned()
            .context("The current recovery branch is unavailable")?
    } else if let Some(item) = list.first() {
        item.clone()
    } else {
        return Ok(
            json!({"branch":null,"branches":[],"pending":0,"sequence":0,"archived_sequence":0,"archived_ms":null,"mirrored_sequence":null}),
        );
    };
    let archived = top["sequence"].as_i64().unwrap_or_default();
    top["archived_ms"] = top["latest_ms"].clone();
    if let Some(s) = current {
        top["latest_ms"] = json!(s.at);
        top["sequence"] = json!(s.seq);
        if let Some(v) = list.iter_mut().find(|v| v["branch"] == s.branch) {
            *v = top.clone();
        }
    }
    top["archived_sequence"] = json!(archived);
    top["pending"] = json!((top["sequence"].as_i64().unwrap_or_default() - archived).max(0));
    top["branches"] = Value::Array(list);
    Ok(top)
}
pub fn status(dir: &Path, db: &Connection) -> Result<Value> {
    summary(dir, Some(db))
}
pub fn offline_status(dir: &Path) -> Result<Value> {
    summary(dir, None)
}

struct Timeline<'a> {
    folder: PathBuf,
    archive: Connection,
    tail: Option<&'a Connection>,
    cut: Head,
    tip: Head,
    oldest: i64,
    since: i64,
}
impl<'a> Timeline<'a> {
    fn open(dir: &Path, db: Option<&'a Connection>, args: &Value) -> Result<Self> {
        let live = db.map(state).transpose()?;
        let branch = if !args["branch"].is_null() {
            args["branch"]
                .as_str()
                .context("Invalid recovery branch")?
                .to_owned()
        } else if let Some(s) = &live {
            s.branch.clone()
        } else {
            branches(dir)?
                .first()
                .and_then(|b| b["branch"].as_str())
                .context("No recovery history available")?
                .to_owned()
        };
        let folder = path(dir, &branch)?;
        let archive = catalog(&folder)?;
        archive.execute_batch("BEGIN")?;
        let cut = state(&archive)?;
        ensure!(cut.branch == branch, "Recovery branch mismatch");
        let (oldest, since) = floor(&archive)?;
        let tail = db.filter(|_| live.as_ref().is_some_and(|s| s.branch == branch));
        let tip = if tail.is_some() {
            live.context("Missing live history")?
        } else {
            state(&archive)?
        };
        ensure!(
            tip.seq >= cut.seq && tip.schema == cut.schema,
            "Recovery state changed; retry."
        );
        Ok(Self {
            folder,
            archive,
            tail,
            cut,
            tip,
            oldest,
            since,
        })
    }

    fn items(&self, args: &Value) -> Result<Value> {
        let at = args["at_ms"].as_i64().unwrap_or(i64::MAX);
        let limit = args["limit"].as_i64().unwrap_or(50).clamp(1, 200);
        let offset = args["offset"].as_i64().unwrap_or(0).max(0);
        let mut skip = offset;
        let mut items = Vec::new();
        for (db, table, start, end) in [
            (self.tail, "journal_outbox", self.cut.seq, self.tip.seq),
            (Some(&self.archive), "segments", self.oldest, self.cut.seq),
        ] {
            let Some(db) = db else { continue };
            if items.len() > limit as usize || end <= start {
                continue;
            }
            if skip > 0 {
                let count: i64 = db.query_row(
                    &format!("SELECT count(*) FROM {table} WHERE seq>? AND seq<=? AND at_ms<=?"),
                    params![start, end, at],
                    |r| r.get(0),
                )?;
                if count <= skip {
                    skip -= count;
                    continue;
                }
            }
            let mut stmt = db.prepare(&format!(
                "SELECT seq,at_ms,action,actor FROM {table} WHERE seq>? AND seq<=? AND at_ms<=?
                ORDER BY at_ms DESC,seq DESC LIMIT ? OFFSET ?"
            ))?;
            let mut rows = stmt.query(params![
                start,
                end,
                at,
                limit + 1 - items.len() as i64,
                skip
            ])?;
            skip = 0;
            while let Some(r) = rows.next()? {
                items.push(
                    json!({"sequence":r.get::<_,i64>(0)?,"at_ms":r.get::<_,i64>(1)?,
                    "action":r.get::<_,String>(2)?,"actor":r.get::<_,String>(3)?}),
                );
            }
        }
        if skip == 0 && items.len() <= limit as usize && self.since <= at {
            items.push(json!({"sequence":self.oldest,"at_ms":self.since,"action":"baseline","actor":"system"}));
        }
        let next = (items.len() > limit as usize).then_some(offset.saturating_add(limit));
        items.truncate(limit as usize);
        Ok(json!({"branch":self.tip.branch,"items":items,"next_offset":next}))
    }

    fn target(&self, args: &Value) -> Result<i64> {
        for (db, table, start, end) in [
            (Some(&self.archive), "segments", self.oldest, self.cut.seq),
            (self.tail, "journal_outbox", self.cut.seq, self.tip.seq),
        ] {
            if let Some(db) = db {
                let count: i64 = db.query_row(
                    &format!("SELECT count(*) FROM {table} WHERE seq>? AND seq<=?"),
                    [start, end],
                    |r| r.get(0),
                )?;
                ensure!(count == end - start, "Gap in recovery history");
            }
        }
        let seq = if !args["sequence"].is_null() {
            args["sequence"]
                .as_i64()
                .context("Invalid recovery sequence")?
        } else if let Some(at) = args["at_ms"].as_i64() {
            self.items(&json!({"at_ms":at,"limit":1}))?["items"][0]["sequence"]
                .as_i64()
                .context("The selected time precedes available history")?
        } else {
            bail!("Choose a recovery sequence or time")
        };
        ensure!(
            (self.oldest..=self.tip.seq).contains(&seq),
            "Requested recovery point is outside the retained history"
        );
        Ok(seq)
    }

    fn stage(&self, args: &Value, destination: &Path) -> Result<Value> {
        let target = self.target(args)?;
        let (seq, at, digest, checksum): (i64, i64, String, String) = self.archive.query_row(
            "SELECT seq,at_ms,digest,checksum FROM bases WHERE seq<=? ORDER BY seq DESC LIMIT 1",
            [target],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let mut head = Head {
            branch: self.tip.branch.clone(),
            seq,
            at,
            digest,
            schema: self.tip.schema,
        };
        fs::create_dir_all(destination)?;
        let file = destination.join("tauris.db");
        ensure!(!file.exists(), "Use an empty recovery staging directory");
        copy_verified(&dbfile(&self.folder, seq), &file, &checksum)?;
        let staged = Connection::open(&file)?;
        let start = state(&staged)?;
        ensure!(
            start.seq == seq
                && start.branch == head.branch
                && start.at == head.at
                && start.digest == head.digest
                && start.schema == schema_version(&staged)?
                && start.schema == head.schema,
            "Recovery baseline metadata mismatch"
        );
        let shapes = tables(&staged)?;
        // Triggers and cascades have already been captured as row effects.
        // Disable them only on this disposable connection during replay.
        staged.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
        staged.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, false)?;
        let tx = staged.unchecked_transaction()?;
        let mut action = "baseline".to_owned();
        let mut actor = "system".to_owned();
        if seq == target && seq > self.oldest {
            (action, actor) = self.archive.query_row(
                "SELECT action,actor FROM segments WHERE seq=? AND digest=? AND at_ms=?",
                params![seq, head.digest, at],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
        }
        for (source, table) in [
            (Some(&self.archive), "segments"),
            (self.tail, "journal_outbox"),
        ] {
            let Some(source) = source else { continue };
            if head.seq == target {
                break;
            }
            let mut q = source.prepare(&format!(
                "SELECT * FROM {table} WHERE seq>? AND seq<=? ORDER BY seq"
            ))?;
            for entry in q.query_map([head.seq, target], Entry::read)? {
                let e = entry?;
                e.verify(&mut head)?;
                apply(&tx, &shapes, &e.data)?;
                action = e.action;
                actor = e.actor;
            }
        }
        ensure!(head.seq == target, "Incomplete recovery history");
        if target == self.tip.seq {
            ensure!(
                head.digest == self.tip.digest && head.at == self.tip.at,
                "Recovery digest mismatch"
            );
        } else {
            let (source, table) = if target < self.cut.seq {
                (&self.archive, "segments")
            } else {
                (self.tail.context("Missing live history")?, "journal_outbox")
            };
            ensure!(
                source
                    .prepare(&format!(
                        "SELECT 1 FROM {table} WHERE seq=? AND previous=? AND at_ms>=?"
                    ))?
                    .exists(params![target + 1, head.digest, head.at])?,
                "Broken recovery chain"
            );
        }
        set_state(&tx, &head)?;
        rebuild(&tx)?;
        ensure!(
            !tx.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "Recovered references are broken"
        );
        tx.commit()?;
        fs::create_dir_all(destination.join("attachments"))?;
        for row in staged
            .prepare("SELECT id FROM attachments")?
            .query_map([], |r| r.get::<_, String>(0))?
        {
            let id = row?;
            let mut src = files::file_path(&self.folder, &id)?;
            if !src.exists() && self.tail.is_some() && target > self.cut.seq {
                let root = self
                    .folder
                    .parent()
                    .and_then(Path::parent)
                    .context("Invalid recovery folder")?;
                src = files::file_path(root, &id)?;
            }
            copy_verified(&src, &files::file_path(destination, &id)?, &id)?;
        }
        Ok(
            json!({"branch":head.branch,"sequence":target,"at_ms":head.at,"actor":actor,"action":action}),
        )
    }
}
pub fn points(dir: &Path, db: &Connection, args: &Value) -> Result<Value> {
    Timeline::open(dir, Some(db), args)?.items(args)
}
pub fn offline_points(dir: &Path, args: &Value) -> Result<Value> {
    Timeline::open(dir, None, args)?.items(args)
}
pub fn stage(dir: &Path, db: &Connection, args: &Value, destination: &Path) -> Result<Value> {
    Timeline::open(dir, Some(db), args)?.stage(args, destination)
}
pub fn stage_offline(dir: &Path, args: &Value, destination: &Path) -> Result<Value> {
    Timeline::open(dir, None, args)?.stage(args, destination)
}

fn apply(db: &Connection, shapes: &HashMap<String, Shape>, data: &[u8]) -> Result<()> {
    let mut changes: Vec<Change> = serde_json::from_reader(BufReader::new(ZlibDecoder::new(data)))?;
    // Remove all touched keys before inserts to tolerate unique-key swaps.
    for Change(table, key, values) in &mut changes {
        let shape = shapes.get(table).context("Unknown recovery table")?;
        ensure!(key.len() == shape.key.len(), "Invalid recovery key");
        let filter = shape.filter();
        let q = ident(table);
        if let Some(cols) = values {
            ensure!(
                cols.len() == shape.columns.len(),
                "Recovery row schema changed"
            );
            if table == "sheets" {
                let i = shape
                    .columns
                    .iter()
                    .position(|s| s == "cells")
                    .context("Unknown sheet schema")?;
                if let Value::Object(patch) = &cols[i] {
                    let raw: String = db
                        .query_row(
                            &format!("SELECT cells FROM {q} WHERE {filter}"),
                            params_from_iter(sql(key)?),
                            |r| r.get(0),
                        )
                        .context("Missing sheet patch base")?;
                    let mut cells: serde_json::Map<String, Value> = serde_json::from_str(&raw)?;
                    for (address, value) in patch {
                        if value.is_null() {
                            cells.remove(address);
                        } else {
                            cells.insert(address.clone(), value.clone());
                        }
                    }
                    cols[i] = Value::String(serde_json::to_string(&cells)?);
                }
            }
        }
        db.prepare_cached(&format!("DELETE FROM {q} WHERE {filter}"))?
            .execute(params_from_iter(sql(key)?))?;
    }
    for Change(table, _, values) in changes {
        if let Some(cols) = values {
            let fields = shapes[&table].fields();
            let params = vec!["?"; cols.len()].join(",");
            db.prepare_cached(&format!(
                "INSERT INTO {}({fields}) VALUES({params})",
                ident(&table)
            ))?
            .execute(params_from_iter(sql(&cols)?))?;
        }
    }
    Ok(())
}

fn rebuild(db: &Connection) -> Result<()> {
    db.execute_batch(
        "DELETE FROM sheet_values;
        INSERT INTO deadline_search(deadline_search) VALUES('rebuild');
        INSERT INTO source_fts(source_fts) VALUES('rebuild');
        DELETE FROM draft_fts;
        INSERT INTO draft_fts(rowid,plain)
            SELECT b.version,b.plain FROM documents d
            JOIN document_revisions r ON r.document_id=d.id AND r.revision=d.revision
            JOIN json_each(r.block_keys) k JOIN document_blocks b ON b.version=k.value;
        DELETE FROM research_fts;
        INSERT INTO research_fts(rowid,title,details)
            SELECT n.seq,json_extract(e.snapshot,'$.title'),
              coalesce(json_extract(e.snapshot,'$.author'),'')||char(10)||
              coalesce(json_extract(e.snapshot,'$.url'),'')||char(10)||
              coalesce(json_extract(e.snapshot,'$.published'),'')||char(10)||
              coalesce(json_extract(e.snapshot,'$.locator'),'')||char(10)||
              coalesce(json_extract(e.snapshot,'$.quote'),'')||char(10)||
              coalesce(json_extract(e.snapshot,'$.body'),'')||char(10)||
              coalesce(json_extract(e.snapshot,'$.summary'),'')||char(10)||
              coalesce((SELECT group_concat(' '||value,'') FROM json_each(e.snapshot,'$.tags')),'')
              FROM research_notes n JOIN evidence_revisions e ON e.id=n.evidence_id;",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{text, Store};
    use tempfile::{tempdir, TempDir};

    fn db() -> Result<(TempDir, Connection)> {
        let dir = tempdir()?;
        drop(Store::open(dir.path())?);
        let db = Connection::open(dir.path().join("tauris.db"))?;
        crate::configure(&db)?;
        init(&db)?;
        Ok((dir, db))
    }
    fn write(db: &Connection, query: &str) -> Result<i64> {
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(query)?;
        record(&tx, "edit", "user")?;
        tx.commit()?;
        head(db)
    }
    fn read_at(dir: &Path, db: Option<&Connection>, args: Value) -> Result<(TempDir, Connection)> {
        let dest = tempdir()?;
        let t = Timeline::open(dir, db, &args)?;
        t.stage(&args, dest.path())?;
        let staged = ro(&dest.path().join("tauris.db"))?;
        crate::recovery::validate_sqlite(&staged)?;
        Ok((dest, staged))
    }

    #[test]
    fn captures_committed_effects_and_replays_tails_without_running_triggers_twice() -> Result<()> {
        let (d, db) = db()?;
        init(&db)?;
        let dir = d.path();
        let original = state(&db)?;
        let tx = db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO projects VALUES('x','Never committed','#111111')",
            [],
        )?;
        record(&tx, "discard", "user")?;
        assert_eq!(head(&tx)?, 1);
        tx.rollback()?;
        assert_eq!(head(&db)?, 0);
        let first=write(&db,"
            INSERT INTO projects VALUES('test','Day 1','#112233');
            INSERT INTO sheets VALUES('s','Sheet',NULL,1,'now','{}','{}');
            INSERT INTO project_items(project_id,kind,item_id) VALUES('test','sheet','s');
            INSERT INTO sources(id,title,name,format,size,url,status,updated_at)
                VALUES('src','Survey','survey','url',0,'https://example.org','ready','now');
            INSERT INTO source_pages(id,page,locator,text) VALUES('src',1,'Page 1','Otters live here.');
        ")?;
        flush(dir, &db)?;
        trim(&db, dir)?;
        let second = write(
            &db,
            "
            UPDATE project_items SET x=3.25 WHERE item_id='s';
            UPDATE source_pages SET text='Dolphins' WHERE id='src';
            UPDATE projects SET name='Temporary' WHERE id='test';
            UPDATE projects SET name='Final' WHERE id='test';
        ",
        )?;
        let third = write(&db, "DELETE FROM sheets; DELETE FROM sources;")?;
        let summary = status(dir, &db)?;
        assert_eq!(summary["pending"], 2);
        assert_eq!(
            summary["archived_ms"],
            state(&catalog(&path(dir, &original.branch)?)?)?.at
        );
        let (_one, s1) = read_at(dir, Some(&db), json!({"sequence":first}))?;
        assert!(s1
            .prepare("SELECT 1 FROM source_fts WHERE source_fts MATCH 'otters'")?
            .exists([])?);
        assert_eq!(
            s1.query_row("SELECT page_count FROM sources", [], |r| r.get::<_, i64>(0))?,
            1
        );
        let (_two, s2) = read_at(dir, Some(&db), json!({"sequence":second}))?;
        assert!(s2
            .prepare("SELECT 1 FROM source_fts WHERE source_fts MATCH 'dolphins'")?
            .exists([])?);
        assert!(s2
            .prepare("SELECT 1 FROM project_items WHERE item_id='s' AND x=3.25")?
            .exists([])?);
        assert!(s2
            .prepare("SELECT 1 FROM projects WHERE name='Final'")?
            .exists([])?);
        assert!(!s2
            .prepare("SELECT 1 FROM projects WHERE id='x'")?
            .exists([])?);
        let p = points(dir, &db, &json!({"limit":2}))?;
        assert_eq!(p["items"][0]["sequence"], third);
        assert_eq!(p["next_offset"], 2);
        let p = points(dir, &db, &json!({"limit":2,"offset":2}))?;
        assert_eq!(p["items"][0]["sequence"], first);
        assert_eq!(p["items"][1]["sequence"], 0);
        assert!(p["next_offset"].is_null());
        flush(dir, &db)?;
        trim(&db, dir)?;
        drop(db);
        let (_three, s3) = read_at(
            dir,
            None,
            json!({"sequence":third,"branch":original.branch}),
        )?;
        assert!(!s3.prepare("SELECT 1 FROM source_pages")?.exists([])?);
        assert!(!s3
            .prepare("SELECT 1 FROM project_items WHERE item_id='s'")?
            .exists([])?);
        Ok(())
    }

    #[test]
    fn sheet_deltas_rebuild_formula_changes_and_deleted_cells() -> Result<()> {
        let dir = tempdir()?;
        let app = Store::open(dir.path())?;
        let mut cells = json!({});
        for i in 1..=1000 {
            cells[format!("A{i}")] = json!({"raw":format!("Line {i}")});
        }
        let mut sheet = app.call(
            "create_sheet",
            json!({"title":"Budget","cells":cells}),
            "user",
        )?;
        let first = head(&app.backup_reader()?)?;
        sheet["cells"].as_object_mut().unwrap().remove("A10");
        sheet["cells"]["A9"] = json!({"raw":"=SUM(B1:B10)","bold":true});
        app.call("save_sheet", sheet.clone(), "user")?;
        let db = app.backup_reader()?;
        let tip = state(&db)?;
        let bytes = db.query_row(
            "SELECT length(payload) FROM journal_outbox WHERE seq=?",
            [tip.seq],
            |r| r.get::<_, usize>(0),
        )?;
        assert!(
            bytes < 1200,
            "A single edit repeated the entire sheet ({bytes} bytes)"
        );
        let (_d, s) = read_at(dir.path(), Some(&db), json!({"sequence":tip.seq}))?;
        let restored: Value =
            serde_json::from_str(
                &s.query_row("SELECT cells FROM sheets", [], |r| r.get::<_, String>(0))?,
            )?;
        assert_eq!(restored, sheet["cells"]);
        let (_d, s) = read_at(dir.path(), Some(&db), json!({"sequence":first}))?;
        assert_eq!(
            s.query_row(
                "SELECT json_extract(cells,'$.A10.raw') FROM sheets",
                [],
                |r| r.get::<_, String>(0)
            )?,
            "Line 10"
        );
        Ok(())
    }

    #[test]
    fn mirrored_history_survives_deleted_original_and_rejects_corruption() -> Result<()> {
        let d = tempdir()?;
        let mirror_dir = tempdir()?;
        let app = Store::open(d.path())?;
        let attachment = app.call(
            "load_file",
            json!({"name":"file.pdf","data":"YWJj"}),
            "user",
        )?;
        let db = app.backup_reader()?;
        flush(d.path(), &db)?;
        let cut = state(&db)?;
        let local = path(d.path(), &cut.branch)?;
        let archived = catalog(&local)?;
        mirror(mirror_dir.path(), &archived, &local, &cut)?;
        app.call("create_sheet", json!({"title":"Next"}), "user")?;
        flush(d.path(), &db)?;
        let tip = state(&db)?;
        mirror(mirror_dir.path(), &archived, &local, &tip)?;
        drop((db, archived, app, d));
        let (stage, s) = read_at(mirror_dir.path(), None, json!({"sequence":tip.seq}))?;
        assert_eq!(
            fs::read(files::file_path(stage.path(), text(&attachment, "id")?)?)?,
            b"abc"
        );
        assert!(s.prepare("SELECT 1 FROM sheets")?.exists([])?);
        let damaged = archive(&path(mirror_dir.path(), &tip.branch)?)?;
        damaged.execute("UPDATE segments SET payload=X'AB' WHERE seq=?", [tip.seq])?;
        assert!(read_at(mirror_dir.path(), None, json!({"sequence":tip.seq})).is_err());
        damaged.execute("DELETE FROM segments WHERE seq=?", [cut.seq])?;
        assert!(read_at(mirror_dir.path(), None, json!({"at_ms":tip.at})).is_err());
        Ok(())
    }

    #[test]
    fn clock_rollbacks_keep_commit_order_and_times_are_inclusive() -> Result<()> {
        let (dir, db) = db()?;
        let start = state(&db)?.at;
        for (offset, id) in [(500, "new"), (-100_000, "back"), (800, "last")] {
            let tx = db.unchecked_transaction()?;
            tx.execute("INSERT INTO projects VALUES(?1,?1,'#121212')", [id])?;
            record_at(&tx, "save_project", "user", start + offset)?;
            tx.commit()?;
        }
        flush(dir.path(), &db)?;
        for (offset, expected) in [(0, 0), (499, 0), (500, 2), (799, 2), (800, 3)] {
            let (_d, staged) = read_at(dir.path(), None, json!({"at_ms":start+offset}))?;
            assert_eq!(head(&staged)?, expected);
        }
        assert!(read_at(dir.path(), None, json!({"at_ms":start-1})).is_err());
        assert!(read_at(dir.path(), None, json!({"sequence":4})).is_err());
        let (_d, staged) = read_at(dir.path(), None, json!({"sequence":1}))?;
        assert!(staged
            .prepare("SELECT 1 FROM projects WHERE id='new'")?
            .exists([])?);
        assert!(!staged
            .prepare("SELECT 1 FROM projects WHERE id='back'")?
            .exists([])?);
        Ok(())
    }

    #[test]
    fn disk_failure_and_interrupted_publication_are_retriable() -> Result<()> {
        let d = tempdir()?;
        let app = Store::open(d.path())?;
        let db = app.backup_reader()?;
        let cut = state(&db)?;
        let p = path(d.path(), &cut.branch)?;
        fs::write(p.join("attachments"), b"destination is not a directory")?;
        app.call(
            "load_file",
            json!({"name":"draft.txt","data":"YWJj"}),
            "user",
        )?;
        assert!(flush(d.path(), &db).is_err());
        assert_eq!(status(d.path(), &db)?["pending"], 1);
        assert_eq!(state(&catalog(&p)?)?.seq, 0);
        fs::remove_file(p.join("attachments"))?;
        flush(d.path(), &db)?;
        let archive = archive(&p)?;
        let tip = state(&db)?;
        let orphan = dbfile(&p, tip.seq);
        fs::write(&orphan, b"unfinished baseline")?;
        baseline(d.path(), &db, &tip, &p, &archive)?;
        assert!(read_at(d.path(), None, json!({"sequence":tip.seq})).is_ok());
        let partial = scratch(&p)?.keep();
        fs::write(partial.join("base.db"), b"not ready")?;
        ensure_base(d.path(), &db)?;
        assert!(!partial.exists());
        assert!(orphan.exists());
        assert!(mirror(&d.path().join("absent"), &archive, &p, &tip).is_err());
        assert_eq!(state(&archive)?.seq, tip.seq);
        Ok(())
    }

    #[test]
    fn retention_keeps_a_complete_anchor_at_the_seven_day_boundary() -> Result<()> {
        let (d, db) = db()?;
        reset(&db)?;
        let now = Utc::now().timestamp_millis();
        db.execute("UPDATE journal_head SET at_ms=?", [now - 12 * DAY])?;
        ensure_base(d.path(), &db)?;
        let p = path(d.path(), &state(&db)?.branch)?;
        for age in [10, 8, 6, 4, 2, 0] {
            let tx = db.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO projects VALUES(?1,?1,'#991212')",
                [format!("p{age}")],
            )?;
            record_at(&tx, "save_project", "user", now - age * DAY)?;
            tx.commit()?;
            flush(d.path(), &db)?;
            trim(&db, d.path())?;
        }
        let archive = catalog(&p)?;
        assert_eq!(floor(&archive)?.0, 2);
        assert!(!dbfile(&p, 1).exists());
        assert!(dbfile(&p, 2).exists());
        let (_stage, boundary) = read_at(d.path(), Some(&db), json!({"at_ms":now-WINDOW}))?;
        assert_eq!(head(&boundary)?, 2);
        assert!(read_at(d.path(), Some(&db), json!({"sequence":1})).is_err());
        let (_stage, latest) = read_at(d.path(), Some(&db), json!({"sequence":6}))?;
        assert_eq!(
            latest.query_row("SELECT count(*) FROM projects", [], |r| r
                .get::<_, usize>(0))?,
            7
        );
        Ok(())
    }

    #[test]
    fn restores_alias_links_and_only_current_research_and_draft_indexes() -> Result<()> {
        let dir = tempdir()?;
        let app = Store::open(dir.path())?;
        let call = |action: &str, args: Value| app.call(action, args, "user");
        let entity = call(
            "create_entity",
            json!({"kind":"topic","name":"Marine biology","aliases":["Acme"]}),
        )?;
        let mut note = call(
            "save_research_note",
            json!({"project_id":"personal","title":"Observations","body":"Fieldwork @Acme","tags":["seaweed"]}),
        )?;
        call(
            "tag_entity",
            json!({"kind":"note","id":note["id"],"entity_id":entity["id"]}),
        )?;
        let doc = call(
            "create_deadline",
            json!({"title":"Case study","due_local":"2099-03-18","timezone":"UTC"}),
        )?;
        let update = |revision: i64, text: &str| {
            call(
                "save_document",
                json!({"document_id":doc["id"],"revision":revision,"content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"entry"},"content":[{"type":"text","text":text}]}]}}),
            )
        };
        update(1, "Otters")?;
        let db = app.backup_reader()?;
        let before = head(&db)?;
        flush(dir.path(), &db)?;
        call(
            "update_entity",
            json!({"id":entity["id"],"revision":1,"aliases":["Other"]}),
        )?;
        note["tags"] = json!(["coral"]);
        call("save_research_note", note.clone())?;
        update(2, "Dolphins")?;
        for (sequence, old) in [(before, true), (head(&db)?, false)] {
            let (_stage, staged) = read_at(dir.path(), Some(&db), json!({"sequence":sequence}))?;
            let tags = crate::entities::handle(
                &staged,
                "list_entity_tags",
                &json!({"kind":"note","id":note["id"]}),
                "user",
            )?;
            assert_eq!(tags[0]["automatic"], old);
            assert_eq!(tags[0]["manual"], true);
            for (table, term, expected) in [
                ("research_fts", "seaweed", old),
                ("research_fts", "coral", !old),
                ("draft_fts", "otters", old),
                ("draft_fts", "dolphins", !old),
                ("deadline_search", "study", true),
            ] {
                assert_eq!(
                    staged
                        .prepare(&format!("SELECT 1 FROM {table} WHERE {table} MATCH ?"))?
                        .exists([term])?,
                    expected,
                    "{table} {term}"
                );
            }
        }
        Ok(())
    }
}
