//! A phone can see current published content only. Never forward a phone request
//! to Store::call, including read actions (which can include backups and notes).
use super::digest;
use crate::{files, schedule, setting, sheets, writing, Store};
use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub(super) enum Read {
    Manifest,
    Deadlines,
    Document(String),
    Sheet(String),
    Image(String),
}

pub(super) struct Projection {
    reader: Connection,
    cached: Option<(i64, Manifest)>,
}
struct Manifest {
    bytes: Vec<u8>,
    images: BTreeSet<String>,
}

impl Projection {
    pub fn new(store: &Store) -> Result<Self> {
        Ok(Self {
            reader: store.backup_reader()?,
            cached: None,
        })
    }

    pub fn read(
        &mut self,
        store: &Store,
        request: Read,
    ) -> Result<Option<(&'static str, Vec<u8>)>> {
        // Keep restore and attachment cleanup outside this local snapshot.
        // No locks are held while sending the response over Wi-Fi.
        let _gate = store.archive_lock()?;
        let db = self.reader.transaction()?;
        let mut json_type = "application/json";
        let bytes = match request {
            Read::Manifest | Read::Image(_) => {
                // This connection is stable and read-only. data_version also
                // sees late sheet result caches which don't bump revisions.
                let version = db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))?;
                if self.cached.as_ref().is_none_or(|(v, _)| *v != version) {
                    self.cached = Some((version, manifest(&db)?));
                }
                let manifest = &self.cached.as_ref().unwrap().1;
                if let Read::Image(id) = request {
                    if !manifest.images.contains(&id) {
                        return Ok(None);
                    }
                    let path = files::file_path(&store.dir, &id)?;
                    ensure!(
                        path.metadata()?.len() <= 32 * 1024 * 1024,
                        "Oversized picture"
                    );
                    let bytes = std::fs::read(path)?;
                    ensure!(digest(&bytes) == id, "Corrupt picture");
                    json_type = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                        "image/png"
                    } else {
                        ensure!(bytes.starts_with(b"\xff\xd8\xff"), "Invalid picture");
                        "image/jpeg"
                    };
                    bytes
                } else {
                    manifest.bytes.clone()
                }
            }
            Read::Deadlines => deadlines(&db)?,
            Read::Document(id) => {
                if !visible(&db, "documents", &id)? {
                    return Ok(None);
                }
                document(&db, &id, &mut BTreeSet::new())?
            }
            Read::Sheet(id) => {
                if !visible(&db, "sheets", &id)? {
                    return Ok(None);
                }
                sheet(&db, &id, &mut BTreeSet::new())?
            }
        };
        Ok(Some((json_type, bytes)))
    }
}

fn deadlines(db: &Connection) -> Result<Vec<u8>> {
    let mut query = db.prepare_cached(&format!(
        "{} WHERE d.status='open' ORDER BY d.due_local,d.id",
        schedule::SELECT
    ))?;
    let items = query
        .query_map([], schedule::deadline)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(serde_json::to_vec(&items)?)
}

const ACTIVE:&str = "LEFT JOIN deadlines d ON item.deadline_id=d.id WHERE item.deadline_id IS NULL OR d.status='open'";

fn visible(db: &Connection, table: &'static str, id: &str) -> Result<bool> {
    Ok(db.prepare_cached(&format!("SELECT 1 FROM {table} item LEFT JOIN deadlines d ON item.deadline_id=d.id WHERE item.id=? AND (item.deadline_id IS NULL OR d.status='open')"))?.exists([id])?)
}

fn manifest(db: &Connection) -> Result<Manifest> {
    let mut images = BTreeSet::new();
    let mut data = json!({
        "v":1, "workspace_id":setting(db,"workspace_id")?, "workspace_epoch":setting(db,"workspace_epoch")?,
        "deadlines":digest(&deadlines(db)?)
    });
    for table in ["documents", "sheets"] {
        let mut items = Vec::new();
        let mut query = db.prepare_cached(&format!(
            "SELECT item.id,item.title,item.deadline_id,item.revision,item.updated_at FROM {table} item {ACTIVE} ORDER BY item.updated_at DESC,item.id"))?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let id = row.get_ref(0)?.as_str()?;
            let bytes = if table == "sheets" {
                sheet(db, id, &mut images)?
            } else {
                document(db, id, &mut images)?
            };
            items.push(json!({"id":id,"title":row.get_ref(1)?.as_str()?,
                "deadline_id":row.get_ref(2)?.as_str_or_null()?,"revision":row.get::<_,i64>(3)?,
                "updated_at":row.get_ref(4)?.as_str()?,"hash":digest(&bytes)}));
        }
        data[table] = Value::Array(items);
    }
    data["images"] = json!(images);
    Ok(Manifest {
        bytes: serde_json::to_vec(&data)?,
        images,
    })
}

fn sheet(db: &Connection, id: &str, images: &mut BTreeSet<String>) -> Result<Vec<u8>> {
    let mut out = sheets::read(db, id, None)?;
    let widths: String = db
        .prepare_cached("SELECT widths FROM sheets WHERE id=?")?
        .query_row([id], |row| row.get(0))?;
    out["widths"] = serde_json::from_str(&widths)?;
    for cell in out["cells"].as_object().context("Missing cells")?.values() {
        if let Some(id) = cell["image"]["id"].as_str() {
            images.insert(id.to_owned());
        }
    }
    out.as_object_mut().unwrap().retain(|key, _| {
        matches!(
            key.as_str(),
            "id" | "title" | "revision" | "deadline_id" | "widths" | "cells"
        )
    });
    Ok(serde_json::to_vec(&out)?)
}

fn document(db: &Connection, id: &str, images: &mut BTreeSet<String>) -> Result<Vec<u8>> {
    let mut out = writing::read_document(db, id, &Value::Null)?;
    let mut content = out["content"]["content"].take();
    for node in content.as_array_mut().context("Missing draft")? {
        if node["type"] == "figure" && node["attrs"]["kind"] == "image" {
            if let Some(id) = node["attrs"]["image"]["id"].as_str() {
                images.insert(id.to_owned());
            }
        }
        restrict_links(node);
    }
    out["content"] = content;
    out.as_object_mut().unwrap().retain(|key, _| {
        matches!(
            key.as_str(),
            "id" | "title" | "revision" | "deadline_id" | "content"
        )
    });
    Ok(serde_json::to_vec(&out)?)
}

fn restrict_links(node: &mut Value) {
    if node["type"] == "citation"
        || (node["type"] == "internalLink"
            && !matches!(
                node["attrs"]["kind"].as_str(),
                Some("document" | "sheet" | "deadline")
            ))
    {
        node["attrs"] = json!({"label":node["attrs"]["label"]});
    }
    if let Some(nodes) = node.get_mut("content").and_then(Value::as_array_mut) {
        nodes.iter_mut().for_each(restrict_links);
    }
}
