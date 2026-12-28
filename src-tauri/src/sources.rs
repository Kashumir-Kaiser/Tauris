//! Offline library. Files are immutable, content-addressed blobs. Searchable
//! pages arrive in bounded batches from the app's local extraction worker.
pub(crate) mod anchors;
use crate::{files, text};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{SecondsFormat, Utc};
use reqwest::Url;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    net::{IpAddr, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const MIB: usize = 1024 * 1024;
const MAX_BYTES: u64 = (256 * MIB) as u64;
const CHUNK: usize = MIB;
const MAX_PAGE: u64 = 25_000;

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("
        CREATE TABLE sources(
            id TEXT PRIMARY KEY, title TEXT NOT NULL, name TEXT NOT NULL,
            format TEXT NOT NULL, size INTEGER NOT NULL,
            attachment_id TEXT UNIQUE REFERENCES attachments(id),
            url TEXT UNIQUE, status TEXT NOT NULL, error TEXT NOT NULL DEFAULT '',
            page_count INTEGER NOT NULL DEFAULT 0, updated_at TEXT NOT NULL,
            text_bytes INTEGER NOT NULL DEFAULT 0 CHECK(text_bytes BETWEEN 0 AND 134217728),
            CHECK((attachment_id IS NULL) != (url IS NULL))
        );
        CREATE INDEX sources_recent ON sources(updated_at DESC,id);
        CREATE INDEX sources_status ON sources(status,updated_at DESC,id);
        CREATE TABLE source_pages(
            seq INTEGER PRIMARY KEY,id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
            page INTEGER NOT NULL,locator TEXT NOT NULL,text TEXT NOT NULL,UNIQUE(id,page)
        );
        CREATE VIRTUAL TABLE source_fts USING fts5(text,content='source_pages',content_rowid='seq');
        CREATE TRIGGER source_page_added AFTER INSERT ON source_pages BEGIN
            INSERT INTO source_fts(rowid,text) VALUES(new.seq,new.text);
            UPDATE sources SET page_count=page_count+1,text_bytes=text_bytes+length(cast(new.text AS BLOB)) WHERE id=new.id;
        END;
        CREATE TRIGGER source_page_removed AFTER DELETE ON source_pages BEGIN
            INSERT INTO source_fts(source_fts,rowid,text) VALUES('delete',old.seq,old.text);
            UPDATE sources SET page_count=page_count-1,text_bytes=text_bytes-length(cast(old.text AS BLOB)) WHERE id=old.id;
        END;
        CREATE TRIGGER source_page_changed AFTER UPDATE ON source_pages BEGIN
            INSERT INTO source_fts(source_fts,rowid,text) VALUES('delete',old.seq,old.text);
            INSERT INTO source_fts(rowid,text) VALUES(new.seq,new.text);
            UPDATE sources SET text_bytes=text_bytes+length(cast(new.text AS BLOB))-length(cast(old.text AS BLOB)) WHERE id=new.id;
        END;
    ")?;
    migrate(db)
}
pub fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS source_cues (
       id TEXT NOT NULL, page INTEGER NOT NULL, start_ms INTEGER, end_ms INTEGER, speaker TEXT,
       PRIMARY KEY(id,page), FOREIGN KEY(id,page) REFERENCES source_pages(id,page) ON DELETE CASCADE
    );
    CREATE INDEX IF NOT EXISTS cue_time ON source_cues(id,start_ms,page);
    CREATE INDEX IF NOT EXISTS evidence_by_source ON evidence_revisions(json_extract(snapshot,'$.source_id'),id);
    CREATE INDEX IF NOT EXISTS active_evidence ON research_notes(evidence_id);
    UPDATE sources SET format=CASE WHEN lower(name) LIKE '%.srt' THEN 'srt' ELSE 'vtt' END,status='pending'
      WHERE format='file' AND (lower(name) LIKE '%.srt' OR lower(name) LIKE '%.vtt');")?;
    Ok(())
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

const FIELDS: &str = "s.id,s.title,s.name,s.format,s.size,s.attachment_id,s.url,s.status,s.error,s.page_count,s.updated_at";

fn source(row: &Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id":row.get::<_,String>(0)?,"title":row.get::<_,String>(1)?,
        "name":row.get::<_,String>(2)?,"format":row.get::<_,String>(3)?,
        "size":row.get::<_,u64>(4)?,"attachment_id":row.get::<_,Option<String>>(5)?,
        "url":row.get::<_,Option<String>>(6)?,"status":row.get::<_,String>(7)?,
        "error":row.get::<_,String>(8)?,"page_count":row.get::<_,u64>(9)?,
        "updated_at":row.get::<_,String>(10)?
    }))
}

fn get(db: &Connection, id: &str) -> Result<Value> {
    db.prepare_cached(&format!("SELECT {FIELDS} FROM sources s WHERE id=?"))?
        .query_row([id], source)
        .optional()?
        .context("Source not found")
}

fn number(args: &Value, key: &str, default: u64, max: u64) -> Result<u64> {
    let value = args
        .get(key)
        .map_or(Some(default), Value::as_u64)
        .with_context(|| format!("Invalid {key}"))?;
    ensure!(value <= max, "Invalid {key}");
    Ok(value)
}

fn page(args: &Value) -> Result<u64> {
    let n = number(args, "page", 1, MAX_PAGE)?;
    ensure!(n > 0, "Page numbers start at 1");
    Ok(n)
}

fn title<'a>(args: &'a Value, default: &'a str) -> Result<&'a str> {
    let title = args
        .get("title")
        .map_or(Some(default), Value::as_str)
        .context("Invalid title")?
        .trim();
    ensure!(
        !title.is_empty() && title.chars().count() <= 500,
        "Use a title of 1 to 500 characters"
    );
    Ok(title)
}

fn format(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => "pdf",
        "vtt" => "vtt",
        "srt" => "srt",
        "transcript" => "transcript",
        "pptx" => "pptx",
        "epub" => "epub",
        "txt" => "txt",
        "md" | "markdown" => "md",
        "png" => "png",
        "jpeg" | "jpg" => "jpg",
        _ => "file",
    }
}

fn bookmark(db: &Connection, args: &Value) -> Result<Value> {
    let url = text(args, "url")?.trim();
    ensure!(
        url.len() <= 8192 && !url.contains(char::is_control),
        "Invalid source URL"
    );
    let parsed = Url::parse(url).map_err(|_| anyhow::anyhow!("Enter a valid source URL"))?;
    ensure!(
        matches!(parsed.scheme(), "https" | "http")
            && parsed.host_str().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none(),
        "Use a public HTTP or HTTPS URL without credentials"
    );
    let id:String=db.query_row(
        "INSERT INTO sources(id,title,name,format,size,url,status,updated_at)
         VALUES(?,?,'','url',0,?,'unindexed',?) ON CONFLICT(url) DO UPDATE SET url=excluded.url RETURNING id",
        params![Uuid::new_v4().to_string(),title(args,url)?,parsed.as_str(),now()],|r|r.get(0)
    )?;
    get(db, &id)
}

// Stage incremental uploads with an opaque, per-workspace identifier.
// The hash is updated during each chunk, so publishing the final file never
// needs to reread hundreds of megabytes while holding the writer lock.
struct Upload {
    dir: PathBuf,
    name: String,
    size: u64,
    received: u64,
    file: tempfile::NamedTempFile,
    hash: Sha256,
    last: Instant,
}
static UPLOADS: LazyLock<Mutex<HashMap<String, Upload>>> = LazyLock::new(Default::default);

fn upload(dir: &Path, db: &Connection, action: &str, args: &Value) -> Result<Value> {
    let mut active = UPLOADS
        .lock()
        .map_err(|_| anyhow::anyhow!("Upload service unavailable"))?;
    active.retain(|_, u| u.last.elapsed() < Duration::from_secs(3600));
    if action == "begin_source_upload" {
        let name = files::name(args)?;
        ensure!(name.len() <= 250, "Filename exceeds 250 bytes");
        let size = number(args, "size", 0, MAX_BYTES)?;
        ensure!(size > 0, "Choose a non-empty source file up to 256 MiB");
        ensure!(
            active.values().filter(|u| u.dir == dir).count() < 16,
            "Finish other uploads first"
        );
        let id = Uuid::new_v4().to_string();
        let file = tempfile::Builder::new()
            .prefix(".upload-")
            .tempfile_in(dir)?;
        active.insert(
            id.clone(),
            Upload {
                dir: dir.into(),
                size,
                name: name.to_owned(),
                file,
                received: 0,
                hash: Sha256::new(),
                last: Instant::now(),
            },
        );
        return Ok(json!({"upload_id":id}));
    }
    let upload_id = text(args, "upload_id")?;
    let current = active
        .get_mut(upload_id)
        .filter(|u| u.dir == dir)
        .context("No active upload. Select the file again.")?;
    if action == "append_source_chunk" {
        ensure!(
            args["offset"].as_u64() == Some(current.received),
            "Unexpected chunk offset"
        );
        let data = text(args, "data")?;
        ensure!(data.len() <= CHUNK.div_ceil(3) * 4, "Chunk exceeds 1 MiB");
        let bytes = STANDARD.decode(data).context("Invalid file chunk")?;
        ensure!(
            !bytes.is_empty()
                && bytes.len() <= CHUNK
                && current.received + bytes.len() as u64 <= current.size,
            "Invalid chunk size"
        );
        current.file.seek(SeekFrom::Start(current.received))?;
        current.file.write_all(&bytes)?;
        current.hash.update(&bytes);
        current.received += bytes.len() as u64;
        current.last = Instant::now();
        return Ok(json!({"offset":current.received}));
    }
    if action == "cancel_source_upload" {
        active.remove(upload_id);
        return Ok(json!({}));
    }
    ensure!(current.received == current.size, "Upload is incomplete");
    title(args, &current.name)?;
    let item = active.remove(upload_id).context("Missing source upload")?;
    drop(active);
    item.file.as_file().sync_all()?;
    let hash = format!("{:x}", item.hash.finalize());
    register(dir, db, args, &item.name, item.file.path(), &hash)
}

fn register(
    dir: &Path,
    db: &Connection,
    args: &Value,
    name: &str,
    staged: &Path,
    hash: &str,
) -> Result<Value> {
    let metadata = fs::symlink_metadata(staged)?;
    ensure!(
        metadata.file_type().is_file() && (1..=MAX_BYTES).contains(&metadata.len()),
        "Invalid source file"
    );
    let target = files::file_path(dir, hash)?;
    fs::create_dir_all(dir.join("attachments"))?;
    if !target.exists() {
        fs::rename(staged, &target)?;
        crate::recovery::sync_dir(&dir.join("attachments"))?;
    }
    ensure!(
        fs::metadata(&target)?.len() == metadata.len(),
        "Attachment size mismatch"
    );
    db.execute(
        "INSERT OR IGNORE INTO attachments(id,size) VALUES(?,?)",
        params![hash, metadata.len()],
    )?;
    let mut format = format(name);
    // ChatGPT may omit both filename and MIME metadata. Identify common
    // formats from bounded samples; the worker still validates the file.
    if format == "file" && Path::new(name).extension().is_none() {
        let mut file = File::open(&target)?;
        let mut sample = Vec::new();
        (&mut file).take(4096).read_to_end(&mut sample)?;
        format = if sample.starts_with(b"%PDF-") {
            "pdf"
        } else if sample.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if sample.starts_with(b"\xff\xd8\xff") {
            "jpg"
        } else if sample.starts_with(b"PK\x03\x04") {
            file.seek(SeekFrom::Start(metadata.len().saturating_sub(65536)))?;
            file.take(65536).read_to_end(&mut sample)?;
            let names = String::from_utf8_lossy(&sample);
            if names.contains("ppt/presentation.xml") {
                "pptx"
            } else if names.contains("application/epub+zip") {
                "epub"
            } else {
                "file"
            }
        } else if !sample.contains(&0) && std::str::from_utf8(&sample).is_ok() {
            "txt"
        } else {
            "file"
        };
    }
    let status = if format == "file" {
        "unindexed"
    } else {
        "pending"
    };
    let id:String=db.query_row(
        "INSERT INTO sources(id,title,name,format,size,attachment_id,status,updated_at)
         VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(attachment_id) DO UPDATE SET attachment_id=excluded.attachment_id RETURNING id",
        params![Uuid::new_v4().to_string(),title(args,name)?,name,format,metadata.len(),hash,status,now()],|r|r.get(0)
    )?;
    get(db, &id)
}

fn open_file(dir: &Path, record: &Value) -> Result<File> {
    let hash = record["attachment_id"]
        .as_str()
        .context("This source has no file")?;
    let file = File::open(files::file_path(dir, hash)?)?;
    ensure!(
        record["size"] == file.metadata()?.len(),
        "Damaged source file"
    );
    Ok(file)
}

fn chunk(dir: &Path, db: &Connection, args: &Value) -> Result<Value> {
    let record = get(db, text(args, "id")?)?;
    let mut file = open_file(dir, &record)?;
    let offset = number(args, "offset", 0, file.metadata()?.len())?;
    let length = number(args, "length", CHUNK as u64, CHUNK as u64)?;
    ensure!(length > 0, "Empty read range");
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes)?;
    Ok(json!({"offset":offset+bytes.len() as u64,"data":STANDARD.encode(bytes)}))
}

fn pagination(args: &Value) -> (i64, i64) {
    (
        args["limit"].as_i64().unwrap_or(100).clamp(1, 500),
        args["offset"].as_i64().unwrap_or(0).max(0),
    )
}

fn list(db: &Connection, args: &Value) -> Result<Value> {
    let (limit, offset) = pagination(args);
    let query = args["query"].as_str().unwrap_or("").trim();
    let project = args["project_id"].as_str();
    let filter = if project.is_some() {
        "s.id IN (SELECT item_id FROM project_items WHERE kind='source' AND project_id=?1)"
    } else {
        "?1 IS NULL"
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT {FIELDS} FROM sources s WHERE {filter} AND (?2 IS NULL OR s.status=?2)
         AND (?3='' OR instr(lower(s.title||' '||s.name||' '||coalesce(s.url,'')),lower(?3))>0)
         ORDER BY s.updated_at DESC,s.id LIMIT ?4 OFFSET ?5"
    ))?;
    let rows = stmt
        .query_map(
            params![project, args["status"].as_str(), query, limit, offset],
            source,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Value::Array(rows))
}

fn read(db: &Connection, args: &Value) -> Result<Value> {
    let id = text(args, "id")?;
    let mut result = get(db, id)?;
    let first = page(args)?;
    let limit = number(args, "limit", 1, 100)?.max(1);
    let mut stmt = db.prepare_cached(
        "SELECT p.page,p.locator,p.text,c.start_ms,c.end_ms,c.speaker FROM source_pages p
        LEFT JOIN source_cues c ON c.id=p.id AND c.page=p.page
        WHERE p.id=? AND p.page>=? AND p.page<? ORDER BY p.page",
    )?;
    let mut rows = stmt.query(params![id, first, first + limit])?;
    let mut pages = Vec::new();
    let mut bytes = 0;
    while let Some(row) = rows.next()? {
        let body = row.get_ref(2)?.as_str()?;
        bytes += body.len();
        if bytes > 2 * MIB {
            break;
        }
        let mut item = json!({"page":row.get::<_,u64>(0)?,"locator":row.get_ref(1)?.as_str()?,"text":body,"paragraphs":anchors::paragraphs(body)});
        cue_fields(row, 3, &mut item)?;
        pages.push(item);
    }
    result["pages"] = Value::Array(pages);
    Ok(result)
}

fn cue_fields(row: &Row, offset: usize, item: &mut Value) -> rusqlite::Result<()> {
    if let Some(n) = row.get::<_, Option<i64>>(offset)? {
        item["start_ms"] = json!(n)
    }
    if let Some(n) = row.get::<_, Option<i64>>(offset + 1)? {
        item["end_ms"] = json!(n)
    }
    if let Some(s) = row.get::<_, Option<String>>(offset + 2)? {
        item["speaker"] = json!(s)
    }
    Ok(())
}

fn index(db: &Connection, args: &Value) -> Result<Value> {
    let id = text(args, "id")?;
    let previous = get(db, id)?;
    ensure!(
        previous["attachment_id"].is_string(),
        "Only local files can be indexed"
    );
    let reset = args["reset"] == true;
    let done = args["done"] == true;
    let error = args["error"].as_str().unwrap_or("").trim();
    ensure!(
        error.chars().count() <= 2048,
        "Indexing error message is too long"
    );
    let pages = match args.get("pages") {
        None => &[][..],
        Some(v) => v.as_array().context("Expected pages")?.as_slice(),
    };
    ensure!(pages.len() <= 100, "Send at most 100 pages per batch");
    if reset {
        db.execute("DELETE FROM source_pages WHERE id=?", [id])?;
    }
    let mut bytes = 0;
    let mut put = db.prepare_cached(
        "INSERT INTO source_pages(id,page,locator,text) VALUES(?,?,?,?)
         ON CONFLICT(id,page) DO UPDATE SET locator=excluded.locator,text=excluded.text
         WHERE locator!=excluded.locator OR text!=excluded.text",
    )?;
    for p in pages {
        ensure!(p.get("page").is_some(), "Missing page number");
        let n = page(p)?;
        let locator = text(p, "locator")?;
        ensure!(locator.chars().count() <= 500, "Location is too long");
        let body = p["text"].as_str().context("Expected page text")?;
        // OCR can take seconds. A second window may have indexed another
        // picture on this slide while the first window was recognizing text.
        if let Some(original) = p["previous_text"].as_str() {
            ensure!(
                db.prepare_cached("SELECT 1 FROM source_pages WHERE id=? AND page=? AND text=?")?
                    .exists(params![id, n, original])?,
                "Page changed while OCR was running. Reopen the page and try again."
            );
        }
        ensure!(
            body.len() <= 256 * 1024,
            "A page can contain at most 256 KiB of text"
        );
        bytes += body.len();
        ensure!(
            bytes <= 2 * MIB,
            "An indexing batch can contain at most 2 MiB of text"
        );
        put.execute(params![id, n, locator, body])
            .context("Could not index source. The text limit is 128 MiB per source")?;
        let stamp = |key: &str| -> Result<Option<i64>> {
            if p[key].is_null() {
                return Ok(None);
            }
            Ok(Some(
                p[key]
                    .as_i64()
                    .filter(|n| (0..=9_007_199_254_740_991).contains(n))
                    .context("Invalid millisecond timestamp")?,
            ))
        };
        let start = stamp("start_ms")?;
        let end = stamp("end_ms")?;
        ensure!(
            end.is_none() || start.is_some_and(|n| Some(n) < end),
            "Invalid transcript time range"
        );
        let speaker = p["speaker"].as_str();
        ensure!(
            speaker.is_none_or(|s| s.chars().count() <= 200 && !s.chars().any(char::is_control)),
            "Invalid speaker name"
        );
        if start.is_some() || speaker.is_some() {
            ensure!(
                matches!(
                    previous["format"].as_str(),
                    Some("srt" | "vtt" | "transcript" | "txt")
                ),
                "Cue metadata requires a transcript"
            );
            db.prepare_cached("INSERT INTO source_cues(id,page,start_ms,end_ms,speaker) VALUES(?,?,?,?,?)
            ON CONFLICT(id,page) DO UPDATE SET start_ms=excluded.start_ms,end_ms=excluded.end_ms,speaker=excluded.speaker")?.execute(params![id,n,start,end,speaker])?;
        } else if !reset {
            db.prepare_cached("DELETE FROM source_cues WHERE id=? AND page=?")?
                .execute(params![id, n])?;
        }
    }
    let status = if !error.is_empty() {
        "failed"
    } else if done {
        "ready"
    } else {
        "pending"
    };
    db.execute(
        "UPDATE sources SET status=?,error=?,updated_at=?,
           format=CASE WHEN format='txt' AND EXISTS(SELECT 1 FROM source_cues c WHERE c.id=sources.id)
           THEN 'transcript' ELSE format END WHERE id=?",
        params![status, error, now(), id],
    )?;
    get(db, id)
}

fn search(db: &Connection, args: &Value) -> Result<Value> {
    let (limit, offset) = pagination(args);
    let query = text(args, "query")?;
    ensure!(query.chars().count() <= 2000, "Use a shorter search");
    let tokens = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .take(20)
        .map(|s| format!("\"{s}\"*"))
        .collect::<Vec<_>>()
        .join(" AND ");
    if tokens.is_empty() {
        return Ok(json!([]));
    }
    let project = args["project_id"].as_str();
    let filter = if project.is_some() {
        "p.id IN (SELECT item_id FROM project_items WHERE kind='source' AND project_id=?2)"
    } else {
        "?2 IS NULL"
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT s.id,s.title,p.page,p.locator,substr(snippet(source_fts,0,'','','…',28),1,1000),c.start_ms,c.end_ms,c.speaker
         FROM source_fts JOIN source_pages p ON p.seq=source_fts.rowid JOIN sources s ON s.id=p.id
         LEFT JOIN source_cues c ON c.id=p.id AND c.page=p.page
         WHERE source_fts MATCH ?1 AND {filter} AND (?3 IS NULL OR p.id=?3)
         ORDER BY rank LIMIT ?4 OFFSET ?5"
    ))?;
    let matches=stmt.query_map(params![tokens,project,args["id"].as_str(),limit,offset],|row|{let mut v=json!({
        "id":row.get::<_,String>(0)?,"title":row.get::<_,String>(1)?,"page":row.get::<_,u64>(2)?,
        "locator":row.get::<_,String>(3)?,"snippet":row.get::<_,String>(4)?
    }); cue_fields(row,5,&mut v)?;Ok(v)})?.collect::<rusqlite::Result<_>>()?;
    Ok(Value::Array(matches))
}

// On-demand renderings are temporary, bounded, and never copied into backups.
// A live app can render a PDF page or a picture on a slide when the MCP bridge requests it.
struct Preview {
    key: (PathBuf, String, u64, u64),
    time: Instant,
    bytes: usize,
    result: Value,
}
static PREVIEWS: LazyLock<Mutex<VecDeque<Preview>>> = LazyLock::new(Default::default);

fn picture(bytes: &[u8]) -> Result<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("image/png");
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Ok("image/jpeg");
    }
    bail!("The source image must be a PNG or JPEG file")
}

fn image(dir: &Path, db: &Connection, args: &Value, save: bool) -> Result<Value> {
    let id = text(args, "id")?;
    let record = get(db, id)?;
    let page = page(args)?;
    let image = number(args, "image", 1, 1000)?;
    ensure!(image > 0, "Image numbers start at 1");
    let mut result = json!({"id":id,"page":page,"image":image,"ready":false});
    match record["format"].as_str() {
        Some("png" | "jpg")
            if record["size"]
                .as_u64()
                .is_some_and(|size| size <= (8 * MIB) as u64) =>
        {
            ensure!(!save && page == 1 && image == 1, "Choose the first image");
            let mut bytes = Vec::new();
            open_file(dir, &record)?
                .take((8 * MIB + 1) as u64)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= 8 * MIB,
                "Images for MCP must be 8 MiB or smaller"
            );
            ensure!(
                record["attachment_id"] == format!("{:x}", Sha256::digest(&bytes)),
                "Damaged source image"
            );
            result["data"] = json!(STANDARD.encode(&bytes));
            result["mime_type"] = json!(picture(&bytes)?);
            result["ready"] = json!(true);
            return Ok(result);
        }
        Some("png" | "jpg") => ensure!(page == 1 && image == 1, "Choose the first image"),
        Some("pdf") => ensure!(image == 1, "PDF requests return the entire page"),
        Some("pptx") => (),
        _ => bail!("Choose a PDF page, PPTX picture, PNG or JPEG"),
    }
    let key = (dir.into(), id.to_owned(), page, image);
    let mut previews = PREVIEWS
        .lock()
        .map_err(|_| anyhow::anyhow!("Image service unavailable"))?;
    previews.retain(|v| v.time.elapsed() < Duration::from_secs(60));
    if !save {
        return Ok(previews
            .iter()
            .find(|v| v.key == key)
            .map_or(result, |v| v.result.clone()));
    }
    let mut size = 0;
    if let Some(error) = args["error"].as_str().filter(|s| !s.is_empty()) {
        result["error"] = json!(error.chars().take(512).collect::<String>());
    } else {
        let data = text(args, "data")?;
        ensure!(
            data.len() <= (4 * MIB).div_ceil(3) * 4,
            "Rendered image exceeds 4 MiB"
        );
        let bytes = STANDARD.decode(data)?;
        ensure!(bytes.len() <= 4 * MIB, "Rendered image exceeds 4 MiB");
        result["mime_type"] = json!(picture(&bytes)?);
        result["data"] = json!(data);
        result["ready"] = json!(true);
        size = data.len();
    }
    previews.retain(|v| v.key != key);
    while previews.len() >= 64 || previews.iter().map(|v| v.bytes).sum::<usize>() + size > 24 * MIB
    {
        previews.pop_front();
    }
    previews.push_back(Preview {
        key,
        time: Instant::now(),
        bytes: size,
        result,
    });
    Ok(json!({}))
}

// ChatGPT gives its adapter a short-lived URL. Download in the adapter process,
// outside the serial loopback bridge and outside both SQLite connections.
// No client path, download URL, URL-bearing transport error, or HTTP response
// body is passed to the app. Only the explicit source fields enter a receipt.
const NOT_STAGED: &str = "ChatGPT source upload has not been staged";
const BAD_URL: &str = "Use an HTTPS file from ChatGPT";
const DOWNLOAD_ERROR: &str =
    "Could not download this ChatGPT file. Attach it again or import it locally.";

fn trusted_host(url: &Url) -> Result<&str> {
    ensure!(
        url.scheme() == "https"
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        BAD_URL
    );
    let host = url.domain().context(BAD_URL)?;
    ensure!(
        ["oaiusercontent.com", "openai.com", "chatgpt.com"]
            .iter()
            .any(|domain| host == *domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))),
        BAD_URL
    );
    Ok(host)
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(addr) => !matches!(
            addr.octets(),
            [0 | 10 | 127 | 224..=255, _, _, _]
                | [100, 64..=127, _, _]
                | [169, 254, _, _]
                | [172, 16..=31, _, _]
                | [192, 168, _, _]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [198, 18 | 19, _, _]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(addr) => {
            let [a, b, ..] = addr.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

fn fetch(url: Url) -> Result<reqwest::blocking::Response> {
    fetch_with(url, |url, host, timeout| {
        let addresses = (host, 443)
            .to_socket_addrs()
            .map_err(|_| anyhow::anyhow!(DOWNLOAD_ERROR))?
            .filter(|address| public_address(address.ip()))
            .collect::<Vec<_>>();
        ensure!(!addresses.is_empty(), BAD_URL);
        // Pin the validated DNS answers while retaining hostname verification
        // in TLS. Validate each redirect independently, including its DNS.
        let client = reqwest::blocking::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(host, &addresses)
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| anyhow::anyhow!(DOWNLOAD_ERROR))?;
        client
            .get(url.clone())
            .send()
            .map_err(|_| anyhow::anyhow!(DOWNLOAD_ERROR))
    })
}

fn fetch_with(
    mut url: Url,
    mut get: impl FnMut(&Url, &str, Duration) -> Result<reqwest::blocking::Response>,
) -> Result<reqwest::blocking::Response> {
    let start = Instant::now();
    for _ in 0..=3 {
        let host = trusted_host(&url)?;
        let timeout = Duration::from_secs(180)
            .checked_sub(start.elapsed())
            .context(DOWNLOAD_ERROR)?;
        let reply = get(&url, host, timeout)?;
        if matches!(reply.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let location = reply
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .filter(|v| !v.trim().is_empty())
                .context(DOWNLOAD_ERROR)?;
            url = url
                .join(location)
                .map_err(|_| anyhow::anyhow!(DOWNLOAD_ERROR))?;
            continue;
        }
        ensure!(reply.status() == reqwest::StatusCode::OK, DOWNLOAD_ERROR);
        ensure!(
            reply.content_length().is_none_or(|size| size <= MAX_BYTES),
            "This source exceeds 256 MiB"
        );
        return Ok(reply);
    }
    bail!(DOWNLOAD_ERROR)
}

fn stage_key(args: &Value) -> Result<String> {
    let mut hash = Sha256::new();
    for key in ["project_id", "operation_id", "file_id"] {
        let value = text(args, key)?;
        ensure!(
            value.len() <= 512 && !value.contains(['\0', '/', '\\']),
            "Invalid import identifier"
        );
        hash.update(value.as_bytes());
        hash.update([0]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn upload_fields(args: &Value) -> Result<Value> {
    let file = &args["file"];
    let ext = match file["mime_type"]
        .as_str()
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
    {
        "application/pdf" => ".pdf",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => ".pptx",
        "application/epub+zip" => ".epub",
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "text/plain" => ".txt",
        "text/vtt" => ".vtt",
        "application/x-subrip" | "text/srt" => ".srt",
        "text/markdown" => ".md",
        _ => "",
    };
    let name = file["file_name"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or("ChatGPT upload");
    let name = if Path::new(name).extension().is_none() {
        format!("{name}{ext}")
    } else {
        name.to_owned()
    };
    let mut cleaned = json!({
        "operation_id":text(args,"operation_id")?,"project_id":text(args,"project_id")?,
        "file_id":text(file,"file_id")?,"name":name,"title":title(args,&name)?
    });
    ensure!(
        files::name(&cleaned)?.len() <= 250,
        "Filename exceeds 250 bytes"
    );
    if let Some(group) = args.get("group_id") {
        cleaned["group_id"] = group.clone()
    }
    stage_key(&cleaned)?;
    Ok(cleaned)
}

fn stage_stream(mut data: impl Read, dir: &Path) -> Result<String> {
    let path = dir.join("payload");
    let mut file = File::create_new(&path)?;
    let mut digest = Sha256::new();
    let mut bytes = 0_u64;
    let mut buf = vec![0_u8; 128 * 1024];
    loop {
        let n = data
            .read(&mut buf)
            .map_err(|_| anyhow::anyhow!(DOWNLOAD_ERROR))?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        ensure!(bytes <= MAX_BYTES, "This source exceeds 256 MiB");
        digest.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    ensure!(bytes > 0, "Empty ChatGPT file");
    file.sync_all()?;
    drop(file);
    let hash = format!("{:x}", digest.finalize());
    fs::rename(path, dir.join(&hash))?;
    Ok(hash)
}

/// Called from the MCP adapter's blocking worker. The first call checks
/// access and durable receipts before any network request, so a lost response
/// can be replayed even after the original signed URL has expired.
pub fn import_source(args: Value) -> Result<Value> {
    import_with(
        &crate::data_dir(),
        args,
        |input| crate::remote_call("import_source", input),
        fetch,
    )
}

pub(super) fn import_cloud_source(store: &crate::Store, args: Value, epoch: &str) -> Result<Value> {
    import_with(
        &store.dir,
        args,
        |input| crate::bridge::assistant_call(store, "import_source", &input, Some(epoch)),
        fetch,
    )
}

fn import_with<R: Read>(
    workspace: &Path,
    args: Value,
    call: impl Fn(Value) -> Result<Value>,
    download: impl FnOnce(Url) -> Result<R>,
) -> Result<Value> {
    let cleaned = upload_fields(&args)?;
    let url =
        Url::parse(text(&args["file"], "download_url")?).map_err(|_| anyhow::anyhow!(BAD_URL))?;
    trusted_host(&url)?;
    match call(cleaned.clone()) {
        Err(err) if err.to_string() == NOT_STAGED => (),
        result => return result,
    }
    let dir = workspace.join("source-imports");
    fs::create_dir_all(&dir)?;
    let temp = tempfile::tempdir_in(&dir)?;
    let hash = stage_stream(download(url)?, temp.path())?;
    let staging = dir.join(stage_key(&cleaned)?);
    // Publish a fully downloaded file atomically. A simultaneous retry can
    // race to publish the same operation; its receipt is authoritative.
    let owner = match fs::rename(temp.path(), &staging) {
        Ok(()) => true,
        Err(_) if staging.is_dir() => false,
        Err(error) => return Err(error.into()),
    };
    let response = call(cleaned);
    if owner {
        let _ = fs::remove_file(staging.join(hash));
        let _ = fs::remove_dir(staging);
    }
    response
}

fn complete_import(dir: &Path, db: &Connection, args: &Value) -> Result<Value> {
    let name = files::name(args)?;
    ensure!(name.len() <= 250, "Filename exceeds 250 bytes");
    let staging = dir.join("source-imports").join(stage_key(args)?);
    ensure!(staging.is_dir() && !staging.is_symlink(), NOT_STAGED);
    let entry = fs::read_dir(&staging)?.next().context(NOT_STAGED)??;
    let hash = entry
        .file_name()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Bad upload"))?;
    register(dir, db, args, name, &entry.path(), &hash)
}

pub fn handle(
    dir: &Path,
    db: &Connection,
    action: &str,
    args: &Value,
    actor: &str,
) -> Result<Value> {
    if actor == "assistant" {
        ensure!(
            matches!(
                action,
                "list_sources"
                    | "read_source"
                    | "get_source_passage"
                    | "search_sources"
                    | "read_source_image"
                    | "import_source"
            ),
            "This action is only available to the workspace owner"
        );
    }
    if matches!(
        action,
        "finish_source_upload" | "create_source" | "import_source"
    ) {
        ensure!(
            db.prepare_cached("SELECT 1 FROM projects WHERE id=?")?
                .exists([text(args, "project_id")?])?,
            "Project not found"
        );
    }
    match action {
        "begin_source_upload"
        | "append_source_chunk"
        | "finish_source_upload"
        | "cancel_source_upload" => upload(dir, db, action, args),
        "import_source" if actor == "assistant" => complete_import(dir, db, args),
        "create_source" => bookmark(db, args),
        "list_sources" => list(db, args),
        "read_source" => read(db, args),
        "get_source_passage" => anchors::passage(db, args),
        "search_sources" => search(db, args),
        "read_source_chunk" => chunk(dir, db, args),
        "index_source" => index(db, args),
        "save_source_image" | "read_source_image" => {
            image(dir, db, args, action == "save_source_image")
        }
        "export_source" => {
            let record = get(db, text(args, "id")?)?;
            files::export_data(dir, files::name(&record)?, open_file(dir, &record)?)
        }
        _ => bail!("Unknown source action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    #[test]
    fn only_public_https_delivery_hosts_are_eligible() {
        for url in [
            "http://files.oaiusercontent.com/doc?token=SECRET",
            "file:///tmp/doc.pdf",
            "https://127.0.0.1/doc",
            "https://evilopenai.com/doc",
            "https://files.oaiusercontent.com.example.com/doc",
            "https://chatgpt.com@bad.example/doc",
            "https://user:password@openai.com/x",
            "https://openai.com:444/doc",
            "https://openai.com/secret#x",
        ] {
            assert_eq!(
                trusted_host(&Url::parse(url).unwrap())
                    .unwrap_err()
                    .to_string(),
                BAD_URL
            );
        }
        for host in ["files.oaiusercontent.com", "cdn.openai.com", "chatgpt.com"] {
            assert_eq!(
                trusted_host(&Url::parse(&format!("https://{host}/download")).unwrap()).unwrap(),
                host
            );
        }
        for ip in [
            "127.0.0.1",
            "169.254.169.254",
            "10.0.0.1",
            "100.64.0.1",
            "192.168.2.4",
            "172.31.0.4",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fc00::1",
            "2001:db8::2",
        ] {
            assert!(!public_address(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_address("1.1.1.1".parse().unwrap()));
        assert!(public_address("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn every_redirect_rechecks_host_and_limits_and_masks_signed_urls() -> Result<()> {
        let start = Url::parse("https://chatgpt.com/files/1?token=SECRET")?;
        let redirect = |location: &str| {
            axum::http::Response::builder()
                .status(302)
                .header("Location", location)
                .body("")
                .unwrap()
                .into()
        };
        for location in [
            "//evil.example/doc?token=SECRET",
            "https://127.0.0.1/SECRET",
            "http://chatgpt.com/SECRET",
            "https://chatgpt.com:8080/private",
            "https://files.oaiusercontent.com.example.org/SECRET",
            "https://user:SECRET@openai.com/file",
            "file:///etc/passwd",
            "https://[malformed?token=SECRET",
            "",
        ] {
            let mut requests = 0;
            let error = fetch_with(start.clone(), |_, _, _| {
                requests += 1;
                Ok(redirect(location))
            })
            .unwrap_err();
            assert!(!format!("{error:#}").contains("SECRET"));
            assert_eq!(requests, 1, "{location}");
        }
        let mut requests = 0;
        let error = fetch_with(start.clone(), |_, _, _| {
            requests += 1;
            Ok(redirect("/loop?token=SECRET"))
        })
        .unwrap_err();
        assert_eq!(error.to_string(), DOWNLOAD_ERROR);
        assert_eq!(requests, 4);
        for status in [204, 206, 300, 302, 304, 400, 401, 404, 500] {
            let error = fetch_with(start.clone(), |_, _, _| {
                Ok(axum::http::Response::builder()
                    .status(status)
                    .body("SECRET")?
                    .into())
            })
            .unwrap_err();
            assert_eq!(error.to_string(), DOWNLOAD_ERROR);
        }
        let mut hops = Vec::new();
        let response = fetch_with(start, |url, host, _| {
            hops.push((host.to_string(), url.path().to_string()));
            Ok(match hops.len() {
                1 => redirect("../download"),
                2 => redirect("https://files.oaiusercontent.com/files/2?token=SECRET"),
                3 => redirect("/final"),
                _ => axum::http::Response::builder()
                    .status(200)
                    .body("OK")?
                    .into(),
            })
        })?;
        assert_eq!(response.text()?, "OK");
        assert_eq!(
            hops,
            [
                ("chatgpt.com".into(), "/files/1".into()),
                ("chatgpt.com".into(), "/download".into()),
                ("files.oaiusercontent.com".into(), "/files/2".into()),
                ("files.oaiusercontent.com".into(), "/final".into()),
            ]
        );
        Ok(())
    }

    // Use the desktop TLS dependencies to serve a signed-URL fixture on
    // loopback. Only the test transport substitutes an address and trust root.
    #[cfg(feature = "phone")]
    #[test]
    fn cloud_download_over_tls_redirects_saves_exact_bytes_and_replays_offline() -> Result<()> {
        use std::{net::TcpListener, sync::Arc};
        use tokio_rustls::rustls::{self, pki_types::PrivatePkcs8KeyDer};
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.call("set_preferences", json!({"cloud_sync":true}), "user")?;
        let epoch = crate::setting(&*store.read_lock()?, "workspace_epoch")?;
        let epoch = epoch.as_str().unwrap();
        let args = json!({"operation_id":format!("cloud:{}",Uuid::new_v4()),"project_id":"personal",
            "file":{"download_url":"https://chatgpt.com/file?token=SECRET","file_id":"id","file_name":"schedule.txt"}});
        let call = |fields: Value| {
            assert!(!fields.to_string().contains("SECRET"));
            crate::bridge::assistant_call(&store, "import_source", &fields, Some(epoch))
        };
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let hosts = ["chatgpt.com", "files.oaiusercontent.com"];
        let cert = rcgen::generate_simple_self_signed(hosts.map(String::from).to_vec())?;
        let root = reqwest::Certificate::from_der(cert.cert.der())?;
        #[expect(
            deprecated,
            reason = "Use the same ring provider as the local phone server"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(provider.into())
                .with_safe_default_protocol_versions()?
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.cert.der().clone()],
                    PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()).into(),
                )?,
        );
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .tls_certs_only([root])
            .resolve(hosts[0], addr)
            .resolve(hosts[1], addr)
            .timeout(Duration::from_secs(5))
            .build()?;
        const CONTENT: &str = "Local file\nPrivate schedule\n";
        let server = std::thread::spawn(move || -> Result<()> {
            for (index, host) in [hosts[0], hosts[0], hosts[0], hosts[1]]
                .into_iter()
                .enumerate()
            {
                let (stream, _) = listener.accept()?;
                stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut tls = rustls::StreamOwned::new(
                    rustls::ServerConnection::new(config.clone())?,
                    stream,
                );
                let mut request = [0_u8; 4096];
                let n = tls.read(&mut request)?;
                let request = std::str::from_utf8(&request[..n])?;
                assert!(request.contains(host));
                assert!(request.contains("token=SECRET"));
                if index == 0 {
                    write!(
                        tls,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        MAX_BYTES + 1
                    )?;
                } else if index == 1 {
                    tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\ntruncated")?;
                } else if index == 2 {
                    tls.write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: https://files.oaiusercontent.com/download?token=SECRET2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
                } else {
                    write!(tls,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{CONTENT}", CONTENT.len())?;
                }
                tls.flush()?;
            }
            Ok(())
        });
        let download = |url| fetch_with(url, |url, _, _| Ok(client.get(url.clone()).send()?));
        for expected in ["This source exceeds 256 MiB", DOWNLOAD_ERROR] {
            let error = import_with(dir.path(), args.clone(), call, download).unwrap_err();
            assert_eq!(error.to_string(), expected);
            assert_eq!(fs::read_dir(dir.path().join("source-imports"))?.count(), 0);
            assert_eq!(store.call("list_sources", json!({}), "user")?, json!([]));
        }
        let item = import_with(dir.path(), args.clone(), call, download)?;
        server.join().unwrap()?;
        let chunk = store.call("read_source_chunk", json!({"id":item["id"]}), "user")?;
        assert_eq!(
            STANDARD.decode(chunk["data"].as_str().unwrap())?,
            CONTENT.as_bytes()
        );
        assert_eq!(
            import_with(dir.path(), args, call, |_| -> Result<&[u8]> {
                panic!("Unexpected replay download")
            })?,
            item
        );
        assert_eq!(fs::read_dir(dir.path().join("source-imports"))?.count(), 0);
        assert!(!store.assistant_enabled());
        Ok(())
    }

    #[test]
    fn signed_urls_never_enter_receipts_and_retries_skip_network() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let mut args = json!({"operation_id":"import-test","project_id":"personal",
            "file":{"download_url":"https://files.oaiusercontent.com/file?token=SECRET","file_id":"file-1","mime_type":"application/pdf"}});
        let call = |fields: Value| {
            assert!(!fields.to_string().contains("SECRET"));
            assert!(fields.get("download_url").is_none());
            store.call("import_source", fields, "assistant")
        };
        let unexpected = |_: Url| -> Result<&[u8]> { panic!("unexpected network request") };
        assert!(import_with(dir.path(), args.clone(), call, unexpected).is_err());
        store.call("set_preferences", json!({"assistant":true}), "user")?;
        let saved = import_with(dir.path(), args.clone(), call, |url| {
            assert_eq!(url.query(), Some("token=SECRET"));
            Ok(&b"%PDF-1.7 test content"[..])
        })?;
        assert_eq!(saved["name"], "ChatGPT upload.pdf");
        assert_eq!(saved["format"], "pdf");
        assert_eq!(saved["status"], "pending");
        assert!(saved["url"].is_null());
        assert_eq!(
            store.call(
                "list_sources",
                json!({"project_id":"personal"}),
                "assistant"
            )?,
            json!([saved])
        );
        args["file"]["download_url"] =
            json!("https://files.oaiusercontent.com/file?token=SECRET_RENEWED");
        assert_eq!(
            import_with(dir.path(), args.clone(), call, unexpected)?,
            saved
        );
        args["file"]["file_id"] = json!("file-2");
        assert!(import_with(dir.path(), args.clone(), call, unexpected).is_err());
        args["operation_id"] = json!("next");
        args["file"]["file_name"] = json!("../../private.pdf");
        assert!(import_with(dir.path(), args.clone(), call, unexpected).is_err());
        args["file"]["file_name"] = json!("valid.pdf");
        args["file"]["download_url"] = json!("https://localhost/SECRET");
        let error = import_with(dir.path(), args, call, unexpected).unwrap_err();
        assert_eq!(error.to_string(), BAD_URL);
        let db = Connection::open(dir.path().join("tauris.db"))?;
        let response: String = db.query_row(
            "SELECT response FROM operation_receipts WHERE id='import-test'",
            [],
            |r| r.get(0),
        )?;
        assert!(!response.contains("SECRET"));
        assert_eq!(fs::read_dir(dir.path().join("source-imports"))?.count(), 0);
        Ok(())
    }
}
