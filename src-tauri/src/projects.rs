//! Workspace item identities survive project renames and UI reorganization.
//! Keep membership, per-project layout, and user-authored links independent.
use super::{setting, text};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use std::collections::HashSet;

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("projects.sql"))?;
    for (kind, table) in [
        ("document", "documents"),
        ("deadline", "deadlines"),
        ("sheet", "sheets"),
        ("note", "research_notes"),
        ("source", "sources"),
        ("issue", "issues"),
    ] {
        db.execute_batch(&format!("CREATE TRIGGER clean_{kind}_links AFTER DELETE ON {table} BEGIN
          DELETE FROM project_items WHERE kind='{kind}' AND item_id=old.id;
          DELETE FROM item_links WHERE (from_kind='{kind}' AND from_id=old.id) OR (to_kind='{kind}' AND to_id=old.id);
          END;"))?;
        if matches!(kind, "deadline" | "document" | "note") {
            db.execute_batch(&format!("INSERT INTO project_items(project_id,kind,item_id,inherited)
                SELECT project_id,'{kind}',id,1 FROM {table} WHERE project_id IS NOT NULL;
            CREATE TRIGGER register_{kind} AFTER INSERT ON {table} WHEN new.project_id IS NOT NULL BEGIN
                INSERT OR IGNORE INTO project_items(project_id,kind,item_id,inherited) VALUES(new.project_id,'{kind}',new.id,1);
            END;
            CREATE TRIGGER move_{kind} AFTER UPDATE OF project_id ON {table} WHEN new.project_id IS NOT old.project_id BEGIN
                DELETE FROM project_items WHERE project_id=old.project_id AND kind='{kind}' AND item_id=old.id AND inherited;
                INSERT INTO project_items(project_id,kind,item_id,inherited)
                    SELECT new.project_id,'{kind}',new.id,1 WHERE new.project_id IS NOT NULL
                    ON CONFLICT(project_id,kind,item_id) DO UPDATE SET inherited=1;
            END;"))?;
        }
    }
    db.execute_batch("INSERT INTO project_items(project_id,kind,item_id,inherited) SELECT d.project_id,'sheet',s.id,1 FROM sheets s JOIN deadlines d ON d.id=s.deadline_id;")?;
    Ok(())
}

fn project(db: &Connection, id: &str) -> Result<Value> {
    db.prepare_cached("SELECT id,name,color FROM projects WHERE id=?")?
        .query_row([id], |r| {
            Ok(json!({"id":id,"name":r.get::<_,String>(1)?,"color":r.get::<_,String>(2)?}))
        })
        .context("Project not found")
}
const FIELDS: &str =
    "c.kind,c.id,c.title,c.updated_at,c.revision,c.status,c.deadline_id,c.due_local,c.format";
fn item(r: &Row<'_>) -> rusqlite::Result<Value> {
    let text = |i| r.get::<_, String>(i);
    let mut obj = json!({"kind":text(0)?,"id":text(1)?,"title":text(2)?,"updated_at":text(3)?});
    if let Some(revision) = r.get::<_, Option<i64>>(4)? {
        obj["revision"] = json!(revision);
    }
    for (i, key) in ["status", "deadline_id", "due_local", "format", "project_id"]
        .iter()
        .enumerate()
    {
        if let Some(value) = r.get::<_, Option<String>>(i + 5)? {
            obj[*key] = json!(value);
        }
    }
    if r.as_ref().column_count() > 10 {
        if let (Some(x), Some(y)) = (r.get::<_, Option<f64>>(10)?, r.get::<_, Option<f64>>(11)?) {
            obj["x"] = json!(x);
            obj["y"] = json!(y);
        }
        obj["pinned"] = json!(r.get::<_, bool>(12)?);
        obj["inherited"] = json!(r.get::<_, bool>(15)?);
        for (i, key) in [(13, "label"), (14, "group")] {
            if let Some(value) = r.get::<_, Option<String>>(i)? {
                obj[key] = json!(value);
            }
        }
    }
    Ok(obj)
}
const HOME:&str="(SELECT project_id FROM project_items WHERE kind=c.kind AND item_id=c.id ORDER BY inherited DESC,project_id LIMIT 1)";
pub fn get(db: &Connection, kind: &str, id: &str) -> Result<Value> {
    if kind == "project" {
        let mut x = project(db, id)?;
        x["kind"] = json!("project");
        x["title"] = x["name"].clone();
        return Ok(x);
    }
    db.prepare_cached(&format!(
        "SELECT {FIELDS},{HOME} FROM catalog c WHERE c.kind=? AND c.id=?"
    ))?
    .query_row([kind, id], item)
    .context("Item not found or in trash")
}
pub fn exists(db: &Connection, kind: &str, id: &str) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM catalog WHERE kind=? AND id=?")?
        .exists([kind, id])?)
}
pub fn add(db: &Connection, project_id: &str, kind: &str, id: &str) -> Result<()> {
    ensure!(exists(db, kind, id)?, "Item not found or in trash");
    db.prepare_cached(
        "INSERT OR IGNORE INTO project_items(project_id,kind,item_id) VALUES(?,?,?)",
    )?
    .execute([project_id, kind, id])?;
    Ok(())
}
pub fn link(
    db: &Connection,
    from_kind: &str,
    from_id: &str,
    to_kind: &str,
    to_id: &str,
    label: &str,
    locator: &str,
) -> Result<()> {
    ensure!(
        (from_kind, from_id) != (to_kind, to_id),
        "Choose two different items"
    );
    ensure!(
        exists(db, from_kind, from_id)? && exists(db, to_kind, to_id)?,
        "Missing link target"
    );
    ensure!(
        label.len() <= 500 && locator.len() <= 2000,
        "Shorten the label or location"
    );
    db.prepare_cached("INSERT OR IGNORE INTO item_links VALUES(?,?,?,?,?,?)")?
        .execute([from_kind, from_id, to_kind, to_id, label, locator])?;
    Ok(())
}

#[derive(serde::Serialize)]
struct Edge {
    from_kind: String,
    from_id: String,
    to_kind: String,
    to_id: String,
    label: String,
    locator: String,
    manual: bool,
}
fn edge(row: &Row<'_>) -> rusqlite::Result<Edge> {
    Ok(Edge {
        from_kind: row.get(0)?,
        from_id: row.get(1)?,
        to_kind: row.get(2)?,
        to_id: row.get(3)?,
        label: row.get(4)?,
        locator: row.get(5)?,
        manual: row.get(6)?,
    })
}
fn neighbors(db: &Connection, kind: &str, id: &str, cap: usize) -> Result<Value> {
    let current = get(db, kind, id)?;
    let mut items = vec![];
    let mut links = vec![];
    let mut seen = HashSet::new();
    let mut q = db.prepare_cached(
        "SELECT DISTINCT * FROM (
        SELECT * FROM graph WHERE from_kind=?1 AND from_id=?2
        UNION ALL SELECT * FROM graph WHERE to_kind=?1 AND to_id=?2
    ) LIMIT ?3",
    )?;
    let mut more = false;
    for row in q.query_map(params![kind, id, cap + 1], edge)? {
        let e = row?;
        if links.len() == cap {
            more = true;
            break;
        }
        let (k, i) = if e.from_kind == kind && e.from_id == id {
            (&e.to_kind, &e.to_id)
        } else {
            (&e.from_kind, &e.from_id)
        };
        if !seen.contains(&(k.clone(), i.clone())) {
            if !exists(db, k, i)? {
                continue;
            }
            items.push(get(db, k, i)?);
            seen.insert((k.clone(), i.clone()));
        }
        links.push(e)
    }
    let projects=db.prepare_cached("SELECT p.id,p.name,p.color FROM projects p JOIN project_items i ON p.id=i.project_id WHERE i.kind=? AND i.item_id=? ORDER BY p.name")?
        .query_map([kind,id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"color":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"item":current,"items":items,"links":links,"projects":projects,"more":more}))
}
pub fn connections(db: &Connection, kind: &str, id: &str) -> Result<Value> {
    neighbors(db, kind, id, 100)
}
pub fn focus(db: &Connection) -> Result<Value> {
    let key = setting(db, "focus")?;
    let (Some(kind), Some(id)) = (key["kind"].as_str(), key["id"].as_str()) else {
        return Ok(Value::Null);
    };
    if kind == "project" || exists(db, kind, id)? {
        return get(db, kind, id);
    }
    Ok(Value::Null)
}

fn list(db: &Connection, args: &Value, full: bool, assistant: bool) -> Result<Value> {
    let pid = args["project_id"].as_str();
    let p = if full {
        project(db, pid.context("Choose a project")?)?
    } else {
        Value::Null
    };
    let (default, max) = match (full, assistant) {
        (true, false) => (20000, 20000),
        (_, true) => (40, 100),
        _ => (100, 500),
    };
    let limit = args["limit"].as_i64().unwrap_or(default).clamp(1, max);
    let offset = args["offset"].as_i64().unwrap_or(0).max(0);
    let kind = args["kind"].as_str();
    let query = args["query"].as_str().unwrap_or("").trim();
    let (layout, join) = if pid.is_some() {
        (
            "c.project_id,c.x,c.y,c.pinned,c.label,c.group_name,c.inherited",
            "project_catalog c WHERE c.project_id=?1 AND",
        )
    } else {
        (HOME, "catalog c WHERE")
    };
    let aliases = if !query.is_empty() && kind.is_none_or(|k| k == "entity") {
        " OR (c.kind='entity' AND c.id IN (
          SELECT entity_id FROM entity_aliases WHERE alias>=lower(ltrim(?3,'@$'))
          AND alias<lower(ltrim(?3,'@$'))||char(1114111)))"
    } else {
        ""
    };
    let mut filter = format!(
        "FROM {join} (?2 IS NULL OR c.kind=?2) AND (?3='' OR instr(lower(c.title),lower(?3)){aliases})"
    );
    if args["standalone"] == true {
        filter.push_str(" AND c.deadline_id IS NULL");
    }
    let mut q=db.prepare_cached(&format!("SELECT {FIELDS},{layout} {filter} ORDER BY c.updated_at DESC,c.kind,c.id LIMIT ?4 OFFSET ?5"))?;
    let rows = q
        .query_map(params![pid, kind, query, limit, offset], item)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !full {
        return Ok(Value::Array(rows));
    }
    let total: i64 = db
        .prepare_cached(&format!("SELECT count(*) {filter}"))?
        .query_row(params![pid, kind, query], |r| r.get(0))?;
    let next = offset + rows.len() as i64;
    let nodes = rows
        .iter()
        .map(|x| (x["kind"].as_str().unwrap(), x["id"].as_str().unwrap()))
        .collect::<HashSet<_>>();
    let mut edges = vec![];
    let mut truncated = false;
    if !nodes.is_empty() {
        let mut q=db.prepare_cached("SELECT g.from_kind,g.from_id,g.to_kind,g.to_id,g.label,g.locator,1
            FROM project_items a CROSS JOIN active_item_links g ON g.from_kind=a.kind AND g.from_id=a.item_id
            WHERE a.project_id=?1 AND EXISTS(SELECT 1 FROM project_items b WHERE b.project_id=?1 AND b.kind=g.to_kind AND b.item_id=g.to_id)
            UNION ALL SELECT DISTINCT m.kind,m.item_id,'entity',m.entity_id,'Mentions','',0
            FROM project_items p CROSS JOIN entity_mentions m ON m.entity_id=p.item_id
            WHERE p.project_id=?1 AND p.kind='entity'
            AND NOT EXISTS(SELECT 1 FROM entity_trash x WHERE x.entity_id=p.item_id) AND m.entity_id IS NOT NULL
            AND EXISTS(SELECT 1 FROM project_items a WHERE a.project_id=?1 AND a.kind=m.kind AND a.item_id=m.item_id)
            UNION ALL SELECT t.kind,t.item_id,'entity',t.entity_id,'Tagged','',0
            FROM project_items p CROSS JOIN entity_tags t ON t.entity_id=p.item_id
            WHERE p.project_id=?1 AND p.kind='entity'
            AND NOT EXISTS(SELECT 1 FROM entity_trash x WHERE x.entity_id=p.item_id)
            AND EXISTS(SELECT 1 FROM project_items a WHERE a.project_id=?1 AND a.kind=t.kind AND a.item_id=t.item_id)
            UNION ALL SELECT DISTINCT g.* FROM file_links g
            WHERE EXISTS(SELECT 1 FROM project_items a WHERE a.project_id=?1 AND a.kind=g.from_kind AND a.item_id=g.from_id)
            AND EXISTS(SELECT 1 FROM project_items b WHERE b.project_id=?1 AND b.kind=g.to_kind AND b.item_id=g.to_id)")?;
        for row in q.query_map([pid], edge)? {
            let e = row?;
            let left = nodes.contains(&(e.from_kind.as_str(), e.from_id.as_str()));
            let right = nodes.contains(&(e.to_kind.as_str(), e.to_id.as_str()));
            if left && right || (assistant && (left || right)) {
                if assistant && edges.len() >= 300 {
                    truncated = true;
                    break;
                }
                edges.push(e)
            }
        }
    }
    Ok(
        json!({"project":p,"total":total,"items":rows,"links":edges,"more_links":truncated,"next_offset":(next<total).then_some(next)}),
    )
}

pub fn handle(db: &Connection, action: &str, a: &Value, actor: &str) -> Result<Value> {
    let assistant = actor == "assistant";
    let txt = |k: &str| text(a, k);
    match action {
        "update_document_info" => {
            let name = txt("title")?.trim();
            let target = a["word_target"].as_i64().context("Enter a word goal")?;
            ensure!(
                name.chars().count() <= 500 && target >= 0,
                "Invalid title or goal"
            );
            ensure!(db.execute("UPDATE documents SET title=?,word_target=? WHERE id=? AND title=? AND word_target=? AND deadline_id IS NULL",params![name,target,txt("id")?,txt("original_title")?,a["original_target"].as_i64()])?==1,"The document details changed. Reopen it before editing.");
            return get(db, "document", txt("id")?);
        }
        "read_project" | "list_items" => return list(db, a, action == "read_project", assistant),
        "get_connections" => {
            return neighbors(
                db,
                txt("kind")?,
                txt("id")?,
                if assistant { 100 } else { 10000 },
            )
        }
        "set_focus" => {
            let key = if a["id"].is_null() {
                Value::Null
            } else {
                let (k, i) = (txt("kind")?, txt("id")?);
                get(db, k, i)?;
                json!({"kind":k,"id":i})
            };
            db.execute(
                "INSERT OR REPLACE INTO settings VALUES('focus',?)",
                [key.to_string()],
            )?;
            return focus(db);
        }
        "link_items" | "unlink_items" => {
            let (fk, fi, tk, ti) = (
                txt("from_kind")?,
                txt("from_id")?,
                txt("to_kind")?,
                txt("to_id")?,
            );
            let loc = a["locator"].as_str().unwrap_or("");
            let label = a["label"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Related to");
            let key = [fk, fi, tk, ti, loc];
            if action == "unlink_items" {
                ensure!(
                    (fk != "entity" || exists(db, fk, fi)?)
                        && (tk != "entity" || exists(db, tk, ti)?),
                    "Entity not found"
                );
                db.execute("DELETE FROM item_links WHERE from_kind=? AND from_id=? AND to_kind=? AND to_id=? AND locator=?",key)?;
            } else {
                link(db, fk, fi, tk, ti, label, loc)?;
                if !assistant {
                    db.execute("UPDATE item_links SET label=?6 WHERE from_kind=?1 AND from_id=?2 AND to_kind=?3 AND to_id=?4 AND locator=?5",[fk,fi,tk,ti,loc,label])?;
                }
            }
            let stored:Option<String>=db.query_row("SELECT label FROM item_links WHERE from_kind=? AND from_id=? AND to_kind=? AND to_id=? AND locator=?",key,|r|r.get(0)).optional()?;
            return Ok(
                json!({"from_kind":fk,"from_id":fi,"to_kind":tk,"to_id":ti,"label":stored.as_deref().unwrap_or(label),"manual":true,"locator":loc}),
            );
        }
        _ => {}
    }
    let (p, k, i) = (txt("project_id")?, txt("kind")?, txt("id")?);
    if k == "entity" && action != "add_project_item" {
        ensure!(exists(db, k, i)?, "Entity not found");
    }
    match action {
        "add_project_item" => add(db, p, k, i)?,
        "remove_project_item" => {
            ensure!(
                k != "source"
                    || db.query_row(
                        "SELECT count(*)>1 FROM project_items WHERE kind='source' AND item_id=?",
                        [i],
                        |r| r.get(0)
                    )?,
                "Add the file to another project before removing this copy."
            );
            ensure!(db.execute("DELETE FROM project_items WHERE project_id=? AND kind=? AND item_id=? AND inherited=0",[p,k,i])?==1,"This item belongs to the project. Move its original first.");
        }
        "save_position" => {
            let coord = |key: &str| -> Result<Option<f64>> {
                let n = a[key].as_f64();
                ensure!(n.is_none_or(|v| v.abs() <= 1e7), "Invalid position");
                Ok(n)
            };
            let (label, group) = (a["label"].as_str(), a["group"].as_str());
            ensure!(
                label.unwrap_or("").len() <= 500 && group.unwrap_or("").len() <= 500,
                "Name too long"
            );
            ensure!(db.execute("UPDATE project_items SET x=coalesce(?,x),y=coalesce(?,y),pinned=coalesce(?,pinned),label=coalesce(?,label),group_name=coalesce(?,group_name) WHERE project_id=? AND kind=? AND item_id=?",params![coord("x")?,coord("y")?,a["pinned"].as_bool(),label,group,p,k,i])?==1,"Item is no longer part of this project");
        }
        _ => bail!("Unknown project action"),
    }
    Ok(json!({"id":i,"kind":k,"project_id":p}))
}

pub fn search(db: &Connection, query: &str) -> Result<Vec<Value>> {
    let mut q=db.prepare_cached("SELECT 'project',id,name,'Project' FROM projects WHERE instr(lower(name),lower(?1))
        UNION ALL SELECT 'source',id,title,coalesce(url,name) FROM sources WHERE instr(lower(title||' '||name||' '||coalesce(url,'')),lower(?1))
        UNION ALL SELECT 'issue',id,title,status FROM catalog WHERE kind='issue' AND instr(lower(title),lower(?1)) LIMIT 30")?;
    let matches=q.query_map([query],|r|Ok(json!({"kind":r.get::<_,String>(0)?,"id":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"snippet":r.get::<_,String>(3)?})))?.collect::<rusqlite::Result<_>>()?;
    Ok(matches)
}
