//! Workspace-wide financial references. An explicit tag, a plain-text marker,
//! a typed internal link and a manual connection can coexist independently.
use crate::{projects, text};
use anyhow::{bail, ensure, Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

const COLLECTIONS: &[(&str, &str)] = &[
    ("deadline", "deadlines"),
    ("note", "research_notes"),
    ("document", "documents"),
    ("block", "document_blocks"),
    ("sheet", "sheets"),
    ("source", "sources"),
    ("page", "source_pages"),
];

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("entities.sql"))?;
    for (kind, table) in COLLECTIONS.iter().copied().chain([("issue", "issues")]) {
        if !matches!(kind, "page" | "block") {
            db.execute_batch(&format!(
                "CREATE TRIGGER clean_{kind}_entities AFTER DELETE ON {table} BEGIN
                DELETE FROM entity_tags WHERE kind='{kind}' AND item_id=old.id;
                DELETE FROM entity_mentions WHERE kind='{kind}' AND item_id=old.id;
            END;"
            ))?;
        }
    }
    start_backfill(db)
}

pub fn migrate_v5(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("entity_trash.sql"))?;
    db.execute_batch(include_str!("catalog.sql"))?;
    Ok(())
}

fn start_backfill(db: &Connection) -> Result<()> {
    for (kind, table) in COLLECTIONS {
        db.execute(&format!("INSERT OR REPLACE INTO entity_backfill SELECT ?, -1, max(rowid) FROM {table} HAVING max(rowid) IS NOT NULL"),[kind])?;
    }
    Ok(())
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn head(alias: &str) -> &str {
    alias.split_whitespace().next().unwrap_or_default()
}

const FIELDS: &str =
    "e.id,e.kind,e.name,e.symbol,e.exchange,e.aliases,e.revision,e.updated_at,e.inferred";
fn entity(r: &Row<'_>) -> rusqlite::Result<Value> {
    let name: String = r.get(2)?;
    let symbol: Option<String> = r.get(3)?;
    let exchange: Option<String> = r.get(4)?;
    let token = match (&symbol, &exchange) {
        (Some(s), Some(x)) => format!("${x}:{s}"),
        (Some(s), None) => format!("${s}"),
        _ => format!("@{{{name}}}"),
    };
    let aliases: Value = serde_json::from_str(r.get_ref(5)?.as_str()?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(
        json!({"id":r.get::<_,String>(0)?, "kind":r.get::<_,String>(1)?,"name":name,"title":name,
        "aliases":aliases,"symbol":symbol,"exchange":exchange,"token":token,
        "revision":r.get::<_,i64>(6)?,"updated_at":r.get::<_,String>(7)?,"inferred":r.get::<_,bool>(8)?}),
    )
}

fn get(db: &Connection, id: &str) -> Result<Value> {
    db.prepare_cached(&format!(
        "SELECT {FIELDS} FROM active_entities e WHERE e.id=?"
    ))?
    .query_row([id], entity)
    .context("Entity not found")
}

fn page(a: &Value) -> (i64, i64) {
    (
        a["limit"].as_i64().unwrap_or(40).clamp(1, 100),
        a["offset"].as_i64().unwrap_or(0).max(0),
    )
}

fn find(db: &Connection, a: &Value, trash: bool) -> Result<Vec<Value>> {
    let (limit, offset) = page(a);
    let query = norm(
        a["query"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .trim_start_matches(['@', '$', '{'])
            .trim_end_matches('}'),
    );
    ensure!(query.len() <= 2000, "Shorten the search");
    let columns = if trash { ",t.trashed_at" } else { "" };
    let (join, order) = if !query.is_empty() {
        // Drive both searches from the alias B-tree, even with a large Trash.
        let entities = if trash {
            "entity_trash t ON t.entity_id=a.entity_id CROSS JOIN entities e ON e.id=t.entity_id"
        } else {
            "active_entities e ON e.id=a.entity_id"
        };
        (format!("(SELECT entity_id,max(alias=?1) exact FROM entity_aliases WHERE alias>=?1 AND alias<?2
            GROUP BY entity_id) a CROSS JOIN {entities}"), "a.exact DESC,e.name COLLATE NOCASE,e.id")
    } else if trash {
        (
            "entity_trash t CROSS JOIN entities e ON e.id=t.entity_id".into(),
            "t.trashed_at DESC,t.entity_id",
        )
    } else {
        ("active_entities e".into(), "e.updated_at DESC,e.id")
    };
    let mut q = db.prepare_cached(&format!(
        "SELECT {FIELDS}{columns} FROM {join} WHERE (?3 IS NULL OR e.kind=?3)
        ORDER BY {order} LIMIT ?4 OFFSET ?5"
    ))?;
    let rows = q
        .query_map(
            params![
                query,
                format!("{query}{}", char::MAX),
                a["kind"].as_str(),
                limit,
                offset
            ],
            |r| {
                let mut item = entity(r)?;
                if trash {
                    item["trashed_at"] = json!(r.get::<_, i64>(9)?);
                }
                Ok(item)
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}
pub fn search(db: &Connection, q: &str) -> Result<Vec<Value>> {
    let mut hits = find(db, &json!({"query":q,"limit":15}), false)?;
    for h in &mut hits {
        h["snippet"] = json!(format!(
            "{} · {}",
            h["token"].as_str().unwrap(),
            h["kind"].as_str().unwrap().replace('_', " ")
        ));
        h["kind"] = json!("entity");
    }
    Ok(hits)
}

fn reserved(db: &Connection, alias: &str) -> Result<bool> {
    Ok(db.prepare_cached("SELECT 1 FROM entity_aliases a JOIN entity_trash t ON t.entity_id=a.entity_id WHERE a.alias=?1
        UNION ALL SELECT 1 FROM entity_suppressions WHERE alias=?1")?.exists([alias])?)
}

#[derive(PartialEq)]
enum Save {
    Create,
    Update,
    Assistant,
    Infer,
}

fn save(db: &Connection, a: &Value, mode: Save) -> Result<Value> {
    let create = mode != Save::Update;
    let id = if create {
        Uuid::new_v4().to_string()
    } else {
        text(a, "id")?.to_owned()
    };
    let mut fields = if create { json!({}) } else { get(db, &id)? };
    let revision = fields["revision"].as_i64().unwrap_or_default();
    let previous_topic = if fields["inferred"] == true && fields["kind"] == "topic" {
        fields["name"].as_str().map(str::to_owned)
    } else {
        None
    };
    ensure!(
        create || a["revision"].as_i64() == Some(revision),
        "Entity changed. Reload before saving."
    );
    for k in ["kind", "name", "symbol", "exchange", "aliases"] {
        if let Some(v) = a.get(k) {
            fields[k] = v.clone();
        }
    }
    let kind = text(&fields, "kind")?;
    ensure!(
        matches!(
            kind,
            "ticker" | "sector" | "macro_indicator" | "counterparty" | "topic"
        ),
        "Unknown financial category"
    );
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars().count() <= 120
            && !s.contains(['{', '}'])
            && !s.contains(char::is_control)
    };
    let name = text(&fields, "name")?.trim();
    ensure!(valid(name), "Use a name of 1–120 characters without braces");
    let code = |k: &str| -> Result<Option<String>> {
        if fields[k].is_null() {
            return Ok(None);
        }
        let v = fields[k]
            .as_str()
            .context("Invalid symbol or exchange")?
            .trim()
            .to_ascii_uppercase();
        if v.is_empty() {
            return Ok(None);
        }
        ensure!(
            v.len() <= 32
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                && v.as_bytes()[0].is_ascii_alphanumeric()
                && v.as_bytes()[v.len() - 1].is_ascii_alphanumeric(),
            "Invalid symbol or exchange"
        );
        Ok(Some(v))
    };
    let symbol = code("symbol")?;
    let exchange = code("exchange")?;
    ensure!(
        kind != "ticker" || symbol.is_some(),
        "Enter a ticker symbol"
    );
    ensure!(
        kind == "ticker" || (exchange.is_none() && symbol.is_none()),
        "Only tickers have symbols and exchanges"
    );
    let mut keys = BTreeSet::from([norm(name)]);
    if let Some(s) = symbol.as_ref() {
        keys.insert(norm(s));
        if let Some(x) = exchange.as_ref() {
            keys.insert(norm(&format!("{x}:{s}")));
        }
    }
    let identity = match symbol.as_ref() {
        Some(s) => format!("ticker:{}:{s}", exchange.as_deref().unwrap_or_default()),
        None => format!("{kind}:{}", norm(name)),
    };
    let mut aliases = vec![];
    if !fields["aliases"].is_null() {
        let list = fields["aliases"]
            .as_array()
            .context("Expected a list of aliases")?;
        ensure!(list.len() <= 50, "Use at most 50 aliases");
        for val in list {
            let alias = val.as_str().context("Expected a name")?.trim();
            ensure!(valid(alias), "Use short nonempty aliases without braces");
            if keys.insert(norm(alias)) {
                aliases.push(alias);
            }
        }
    }
    // Refining an automatically registered @FedRate into "Federal funds
    // rate" should preserve the original marker without rewriting any prose.
    if let Some(old) = previous_topic.as_deref() {
        if keys.insert(norm(old)) {
            ensure!(
                aliases.len() < 50,
                "Leave room for the previous marker in aliases"
            );
            aliases.push(old);
        }
    }
    let mut heads = db
        .prepare_cached("SELECT DISTINCT head FROM entity_aliases WHERE entity_id=?")?
        .query_map([&id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<BTreeSet<_>>>()?;
    let ts = Utc::now().to_rfc3339();
    if let Some(trashed) = db
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM entity_trash t WHERE t.entity_id=e.id)
            FROM entities e WHERE identity_key=? AND id<>?",
        )?
        .query_row(params![identity, id], |r| r.get::<_, bool>(0))
        .optional()?
    {
        ensure!(
            !trashed,
            "This entity is in Trash. Restore it in Archive first."
        );
        bail!("An entity with this name or qualified ticker already exists");
    }
    if mode != Save::Infer {
        // Only an owner adding a marker deliberately can release its suppression.
        // Editing other fields on a remaining ambiguous listing is insufficient.
        let mut prior =
            db.prepare_cached("SELECT 1 FROM entity_aliases WHERE alias=? AND entity_id=?")?;
        for alias in &keys {
            if !create && prior.exists(params![alias, id])? {
                continue;
            }
            if mode == Save::Assistant {
                ensure!(!reserved(db, alias)?, "Create this entity in Tauris");
            } else {
                db.prepare_cached("DELETE FROM entity_suppressions WHERE alias=?")?
                    .execute([alias])?;
            }
        }
    }
    db.execute("INSERT INTO entities(id,kind,name,symbol,exchange,aliases,identity_key,revision,updated_at)
        VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,name=excluded.name,
        symbol=excluded.symbol,exchange=excluded.exchange,aliases=excluded.aliases,
        identity_key=excluded.identity_key,revision=excluded.revision,updated_at=excluded.updated_at,inferred=0",
        params![id,kind,name,symbol,exchange,serde_json::to_string(&aliases)?,identity,revision+1,ts])?;
    db.execute("DELETE FROM entity_aliases WHERE entity_id=?", [&id])?;
    for alias in keys {
        heads.insert(head(&alias).to_owned());
        db.prepare_cached("INSERT INTO entity_aliases VALUES(?,?,?)")?
            .execute(params![alias, head(&alias), id])?;
    }
    if let Some(project_id) = a["project_id"].as_str() {
        projects::add(db, project_id, "entity", &id)?;
    }
    // A newly ambiguous symbol must stop being an automatic association.
    // Explicit tags and links never depend on the alias dictionary.
    for key in heads {
        let tokens = db
            .prepare_cached("SELECT DISTINCT token FROM entity_mentions WHERE head=?")?
            .query_map([&key], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for token in tokens {
            let target = resolve(db, &token)?;
            db.prepare_cached("UPDATE entity_mentions SET entity_id=?1 WHERE head=?2 AND token=?3 AND entity_id IS NOT ?1")?
                .execute(params![target,key,token])?;
        }
    }
    get(db, &id)
}

// Read the count from the same live references as the detail view, including
// inherited note deadlines, without loading any document, page or snippet.
fn deletion_info(db: &Connection, id: &str) -> Result<Value> {
    db.prepare_cached("WITH refs AS MATERIALIZED (
        SELECT DISTINCT kind,item_id FROM entity_references WHERE entity_id=?1
    ), visible AS MATERIALIZED (
        SELECT c.kind,c.id FROM catalog c WHERE c.id IN (SELECT item_id FROM refs)
        AND EXISTS(SELECT 1 FROM refs r WHERE r.kind=c.kind AND r.item_id=c.id)
    ), projects AS (
        SELECT project_id FROM project_items WHERE kind='entity' AND item_id=?1
        UNION SELECT p.project_id FROM visible v CROSS JOIN project_items p ON p.kind=v.kind AND p.item_id=v.id
    ) SELECT (SELECT count(*) FROM visible),(SELECT count(*) FROM projects) FROM entities WHERE id=?1")?
        .query_row([id], |r| Ok(json!({"items":r.get::<_,i64>(0)?,"projects":r.get::<_,i64>(1)?})))
        .context("Entity not found")
}

fn unavailable(db: &Connection, ids: &Value) -> Result<Value> {
    let list = ids.as_array().context("Supply entity IDs")?;
    ensure!(list.len() <= 500, "Request up to 500 entities at once");
    ensure!(
        list.iter()
            .all(|v| v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 128)),
        "Invalid entity ID"
    );
    let rows = db
        .prepare_cached(
            "SELECT DISTINCT value FROM json_each(?) i
         WHERE NOT EXISTS(SELECT 1 FROM active_entities e WHERE e.id=i.value)",
        )?
        .query_map([ids.to_string()], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!(rows))
}

fn change_trash(db: &Connection, action: &str, a: &Value) -> Result<Value> {
    let id = text(a, "id")?;
    let (revision, trashed) = db
        .prepare_cached(
            "SELECT revision,EXISTS(SELECT 1 FROM entity_trash WHERE entity_id=?1)
         FROM entities WHERE id=?1",
        )?
        .query_row([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)))
        .context("Entity not found")?;
    ensure!(
        a["revision"].as_i64() == Some(revision) && trashed == (action != "trash_entity"),
        "Entity changed. Reload before continuing."
    );
    if action == "purge_entity" {
        purge(db, id)?;
    } else {
        let now = Utc::now();
        if trashed {
            db.execute("DELETE FROM entity_trash WHERE entity_id=?", [id])?;
        } else {
            db.execute(
                "INSERT INTO entity_trash VALUES(?,?)",
                params![id, now.timestamp()],
            )?;
        }
        db.execute(
            "UPDATE entities SET revision=revision+1,updated_at=? WHERE id=?",
            params![now.to_rfc3339(), id],
        )?;
    }
    Ok(json!({"id":id,"revision":revision+1}))
}

// The only destructive path, shared by owner confirmation and post-backup
// maintenance. Immutable document_links survive so old labels round-trip.
fn purge(db: &Connection, id: &str) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO entity_suppressions(alias,head,ticker)
         SELECT a.alias,a.head,e.kind='ticker' FROM entity_aliases a
         JOIN entities e ON e.id=a.entity_id WHERE e.id=?
         ON CONFLICT(alias) DO UPDATE SET ticker=max(ticker,excluded.ticker)",
    )?
    .execute([id])?;
    db.prepare_cached("UPDATE entity_mentions SET entity_id=NULL WHERE entity_id=?")?
        .execute([id])?;
    db.prepare_cached("DELETE FROM entity_tags WHERE entity_id=?")?
        .execute([id])?;
    db.prepare_cached("DELETE FROM project_items WHERE kind='entity' AND item_id=?")?
        .execute([id])?;
    db.prepare_cached(
        "DELETE FROM item_links WHERE (from_kind='entity' AND from_id=?1)
        OR (to_kind='entity' AND to_id=?1)",
    )?
    .execute([id])?;
    db.prepare_cached(
        "DELETE FROM settings WHERE key='focus' AND value->>'kind'='entity' AND value->>'id'=?",
    )?
    .execute([id])?;
    // entity_aliases and entity_trash cascade from the entity row.
    ensure!(
        db.prepare_cached(
            "DELETE FROM entities WHERE id=?1
        AND EXISTS(SELECT 1 FROM entity_trash WHERE entity_id=?1)"
        )?
        .execute([id])?
            == 1,
        "Entity is not in Trash"
    );
    Ok(())
}

pub fn purge_expired(db: &Connection) -> Result<usize> {
    let expired = db
        .prepare_cached("SELECT entity_id FROM entity_trash WHERE trashed_at<=?")?
        .query_map(
            [(Utc::now() - chrono::Duration::days(30)).timestamp()],
            |r| r.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in &expired {
        purge(db, id)?;
    }
    Ok(expired.len())
}

fn tag(db: &Connection, kind: &str, id: &str, entity_id: &str, add: bool) -> Result<()> {
    ensure!(
        kind != "entity" && projects::exists(db, kind, id)?,
        "Item not found or in trash"
    );
    ensure!(
        db.prepare_cached("SELECT 1 FROM active_entities WHERE id=?")?
            .exists([entity_id])?,
        "Entity not found"
    );
    if add {
        db.prepare_cached("INSERT OR IGNORE INTO entity_tags VALUES(?,?,?)")?
            .execute([kind, id, entity_id])?;
    } else {
        db.prepare_cached("DELETE FROM entity_tags WHERE kind=? AND item_id=? AND entity_id=?")?
            .execute([kind, id, entity_id])?;
    }
    Ok(())
}

fn tag_row(r: &Row<'_>) -> rusqlite::Result<Value> {
    let mut e = entity(r)?;
    e["manual"] = json!(r.get::<_, bool>(9)?);
    e["automatic"] = json!(r.get::<_, bool>(10)?);
    Ok(e)
}

fn tags(db: &Connection, kind: &str, id: &str) -> Result<Value> {
    ensure!(
        projects::exists(db, kind, id)?,
        "Item not found or in trash"
    );
    let mut q=db.prepare_cached(&format!(
        "WITH refs AS (
            SELECT entity_id, max(origin='manual') explicit,max(origin IN ('mention','inline')) automatic
            FROM entity_references WHERE kind=?1 AND item_id=?2 AND origin IN ('manual','mention','inline') GROUP BY entity_id
        ) SELECT {FIELDS},refs.explicit,refs.automatic FROM refs CROSS JOIN active_entities e ON e.id=refs.entity_id
          ORDER BY e.name COLLATE NOCASE,e.id LIMIT 500"))?;
    let rows = q
        .query_map([kind, id], tag_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Value::Array(rows))
}

// A notebook page needs only direct mentions and manual tags. Drive both
// indexes from the small set of visible IDs, including when a note was
// moved to the trash between fetching the page and requesting its tags.
fn note_tags(db: &Connection, args: &Value) -> Result<Value> {
    ensure!(text(args, "kind")? == "note", "Choose notebook notes");
    let ids = args["ids"].as_array().context("Supply note IDs")?;
    ensure!(ids.len() <= 80, "Request up to 80 notes at once");
    let mut grouped: HashMap<&str, Vec<Value>> = HashMap::new();
    for item in ids {
        let id = item
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .context("Invalid note ID")?;
        grouped.entry(id).or_default();
    }
    let mut q = db.prepare_cached(&format!(
        "WITH visible AS MATERIALIZED (
             SELECT n.id FROM research_notes n LEFT JOIN deadlines d ON d.id=n.deadline_id
             WHERE n.id IN (SELECT value FROM json_each(?1)) AND d.status IS NOT 'trashed'
         ), refs AS (
             SELECT t.item_id,t.entity_id,1 explicit FROM visible n
                 CROSS JOIN entity_tags t ON t.kind='note' AND t.item_id=n.id
             UNION ALL
             SELECT m.item_id,m.entity_id,0 FROM visible n
                 CROSS JOIN entity_mentions m ON m.kind='note' AND m.item_id=n.id
                 WHERE m.entity_id IS NOT NULL
         ), combined AS (
             SELECT item_id,entity_id,max(explicit) manual,min(explicit)=0 automatic
             FROM refs GROUP BY item_id,entity_id
         )
         SELECT {FIELDS},r.manual,r.automatic,r.item_id FROM combined r
         CROSS JOIN active_entities e ON e.id=r.entity_id
         ORDER BY r.item_id,e.name COLLATE NOCASE,e.id"
    ))?;
    let mut rows = q.query([args["ids"].to_string()])?;
    while let Some(row) = rows.next()? {
        if let Some(tags) = grouped.get_mut(row.get_ref(11)?.as_str()?) {
            if tags.len() < 500 {
                tags.push(tag_row(row)?);
            }
        }
    }
    Ok(serde_json::to_value(grouped)?)
}

// The caller holds one write transaction and records one receipt for the
// whole batch. Create all entities before indexing any note so references
// to a later row resolve to that row instead of creating inferred entities.
fn bulk_create(db: &Connection, a: &Value) -> Result<Value> {
    let rows = a["entities"].as_array().context("Missing entities")?;
    ensure!((1..=100).contains(&rows.len()), "Import 1 to 100 entities");
    let mut items = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        // Enforce the nested field allowlist even when called outside MCP.
        serde_json::from_value::<crate::mcp::BulkEntity>(row.clone())?;
        let entity = save(db, row, Save::Assistant)
            .with_context(|| format!("Cannot import entity {}", index + 1))?;
        items.push(json!({"id":entity["id"],"name":entity["name"]}));
    }
    for (index, (row, item)) in rows.iter().zip(&mut items).enumerate() {
        let mut note = row["note"].clone();
        if note.is_null() {
            continue;
        }
        note.as_object_mut()
            .context("Expected a note")?
            .retain(|_, value| !value.is_null());
        text(&note, "summary")?;
        let project = row["project_id"].as_str().unwrap_or("personal");
        note["project_id"] = json!(project);
        note["entity_ids"] = json!([item["id"]]);
        let saved = crate::writing::handle(db, "save_research_note", &note, "assistant")
            .with_context(|| format!("Cannot import note for entity {}", index + 1))?;
        projects::add(db, project, "note", text(&saved, "id")?)?;
        after_write(db, "save_research_note", &note, &saved, "assistant")?;
        item["note_id"] = saved["id"].clone();
    }
    Ok(json!({"count":items.len(),"items":items}))
}

pub fn handle(db: &Connection, action: &str, a: &Value, actor: &str) -> Result<Value> {
    match action {
        "create_entity" if matches!(actor, "user" | "workspace") => refine_or_create(db, a),
        "create_entity" => save(db, a, Save::Assistant),
        "bulk_create_entities" if actor == "assistant" => bulk_create(db, a),
        "update_entity" if matches!(actor, "user" | "workspace") => save(db, a, Save::Update),
        "list_trashed_entities" if matches!(actor, "user" | "workspace") => {
            Ok(Value::Array(find(db, a, true)?))
        }
        "entity_deletion_info" if matches!(actor, "user" | "workspace") => {
            deletion_info(db, text(a, "id")?)
        }
        "unavailable_entity_ids" if matches!(actor, "user" | "workspace") => {
            unavailable(db, &a["ids"])
        }
        "trash_entity" | "restore_entity" | "purge_entity"
            if matches!(actor, "user" | "workspace") =>
        {
            change_trash(db, action, a)
        }
        "search_entities" => Ok(Value::Array(find(db, a, false)?)),
        "get_entity_context" => context(db, a),
        "suggest_entities" => suggest(db, text(a, "text")?),
        "list_entity_tags" => tags(db, text(a, "kind")?, text(a, "id")?),
        "list_entity_tags_batch" if matches!(actor, "user" | "workspace") => note_tags(db, a),
        "tag_entity" | "untag_entity" => {
            ensure!(
                action == "tag_entity" || matches!(actor, "user" | "workspace"),
                "Remove tags in Tauris"
            );
            let (kind, id) = (text(a, "kind")?, text(a, "id")?);
            tag(db, kind, id, text(a, "entity_id")?, action == "tag_entity")?;
            tags(db, kind, id)
        }
        "reindex_entities" if matches!(actor, "user" | "workspace") => {
            start_backfill(db)?;
            Ok(json!({"queued":true}))
        }
        _ => bail!("Unknown entity action"),
    }
}

// Materialize only the matching IDs. A global catalog join here can cause
// SQLite to materialize every title in the workspace before applying LIMIT.
fn context(db: &Connection, a: &Value) -> Result<Value> {
    let id = text(a, "id")?;
    let current = get(db, id)?;
    let (limit, offset) = page(a);
    let filter="
        WITH refs AS MATERIALIZED (
            SELECT kind,item_id,group_concat(DISTINCT origin) origins,
                   min(nullif(snippet,'')) snippet, min(nullif(locator,'')) locator
            FROM entity_references
            WHERE entity_id=?1 AND (?2 IS NULL OR kind=?2)
            GROUP BY kind,item_id
        ), visible AS MATERIALIZED (
            SELECT c.* FROM catalog c
            WHERE c.id IN (SELECT item_id FROM refs)
              AND (?3 IS NULL OR c.status=?3)
              AND EXISTS(SELECT 1 FROM refs r WHERE r.kind=c.kind AND r.item_id=c.id)
        ), hits AS MATERIALIZED (
            SELECT c.* FROM visible c WHERE ?4 IS NULL OR EXISTS(
                SELECT 1 FROM project_items p WHERE p.project_id=?4 AND p.kind=c.kind AND p.item_id=c.id)
        ), page AS (
            SELECT c.* FROM hits c ORDER BY c.updated_at DESC,c.kind,c.id LIMIT ?5 OFFSET ?6
        ), agenda AS (
            SELECT c.*, d.due_utc, d.project_id,
                (c.status='open' AND CASE WHEN d.due_utc IS NULL THEN c.due_local>=coalesce(?7,date('now','localtime'))
                ELSE julianday(d.due_utc)>=julianday('now') END) upcoming,
                coalesce(julianday(d.due_utc),julianday(c.due_local||'T23:59:59','utc')) moment
            FROM hits c CROSS JOIN deadlines d ON c.id=d.id WHERE c.kind='deadline'
        )";
    let timeline = |when: &str, order: &str| {
        format!("json((SELECT json_group_array(json_object(
                'kind','deadline','id',id,'title',title,'status',status,'updated_at',updated_at,'project_id',project_id,
                'due_local',due_local,'due_utc',due_utc,'deadline_id',id)) FROM
                (SELECT * FROM agenda WHERE upcoming={when} ORDER BY moment {order},id LIMIT 4)))")
    };
    let upcoming = timeline("1", "ASC");
    let past = timeline("0", "DESC");
    let sql=format!("{filter}
        SELECT json_object('total',(SELECT count(*) FROM hits),'deadline_total',(SELECT count(*) FROM agenda),
         'upcoming',{upcoming},'past',{past},
         'projects',json((SELECT json_group_array(json_object('id',p.id,'name',p.name,'color',p.color))
             FROM projects p WHERE p.id IN (
               SELECT project_id FROM project_items WHERE kind='entity' AND item_id=?1
               UNION SELECT m.project_id FROM visible v CROSS JOIN project_items m ON m.kind=v.kind AND m.item_id=v.id))),
         'items',json((SELECT json_group_array(json_object(
              'id',c.id,'kind',c.kind,'title',c.title,'updated_at',c.updated_at,'status',c.status,'revision',c.revision,
              'due_local',c.due_local,'due_utc',d.due_utc,'format',c.format,'deadline_id',c.deadline_id,'document_id',n.document_id,
              'source_id',ev.snapshot->>'source_id','source_locator',
              coalesce('page='||(ev.snapshot->>'source_page')||coalesce('&paragraph='||(ev.snapshot->>'$.source_anchor.paragraph'),''),ev.snapshot->>'locator'),
              'project_id',coalesce(?4,(SELECT project_id FROM project_items WHERE kind=c.kind AND item_id=c.id ORDER BY inherited DESC,project_id LIMIT 1)),
              'locator',r.locator,'snippet',r.snippet,'origins',r.origins,
              'locators',json((SELECT json_group_array(locator) FROM
                (SELECT DISTINCT locator FROM entity_references WHERE entity_id=?1 AND kind=c.kind AND item_id=c.id AND locator!='' LIMIT 30)))
         )) FROM page c CROSS JOIN refs r ON r.kind=c.kind AND r.item_id=c.id
            LEFT JOIN deadlines d ON c.kind='deadline' AND d.id=c.id
            LEFT JOIN research_notes n ON c.kind='note' AND n.id=c.id
            LEFT JOIN evidence_revisions ev ON ev.id=n.evidence_id)))");
    let raw: String = db.prepare_cached(&sql)?.query_row(
        params![
            id,
            a["kind"].as_str(),
            a["status"].as_str(),
            a["project_id"].as_str(),
            limit,
            offset,
            a["today"].as_str()
        ],
        |r| r.get(0),
    )?;
    let mut result: Value = serde_json::from_str(&raw)?;
    result["entity"] = current;
    let items = result["items"]
        .as_array_mut()
        .context("Invalid entity results")?;
    for item in &mut *items {
        item["origins"] = json!(item["origins"]
            .as_str()
            .unwrap_or_default()
            .split(',')
            .collect::<Vec<_>>());
        item.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    }
    let next = offset.saturating_add(items.len() as i64);
    result["next_offset"] =
        json!((next < result["total"].as_i64().unwrap_or_default()).then_some(next));
    Ok(result)
}

// "$" requires a ticker. An unbraced @ phrase may continue with prose,
// so use the longest whole alias. Ties are suggestions, never guesses.
fn resolve(db: &Connection, token: &str) -> Result<Option<String>> {
    let exact = token.starts_with("@{");
    let alias = if exact {
        &token[2..token.len() - 1]
    } else {
        &token[1..]
    };
    let mut q = db.prepare_cached(
        // Trashed IDs stay reserved in this private index until purge, so a
        // previously ambiguous ticker cannot silently switch to another listing.
        // A purged alias participates as a null candidate for the same reason.
        "SELECT entity_id,alias FROM (
          SELECT a.entity_id,a.alias FROM entity_aliases a
          JOIN entities e ON e.id=a.entity_id WHERE a.head=?1 AND (?2=0 OR e.kind='ticker')
          UNION ALL SELECT NULL,alias FROM entity_suppressions WHERE head=?1 AND (?2=0 OR ticker)
        ) WHERE alias=?3 OR (?4 AND substr(?3,1,length(alias)+1)=alias||' ')
        ORDER BY length(alias) DESC LIMIT 2",
    )?;
    let mut rows = q.query(params![
        head(alias),
        token.starts_with('$'),
        alias,
        !exact && token.starts_with('@')
    ])?;
    let Some(first) = rows.next()? else {
        return Ok(None);
    };
    let id: Option<String> = first.get(0)?;
    let alias: String = first.get(1)?;
    if let Some(second) = rows.next()? {
        if alias == second.get::<_, String>(1)? {
            return Ok(None);
        }
    }
    Ok(id)
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')
}
fn markers(s: &str, mut add: impl FnMut(&str, &str, &str, usize) -> Result<()>) -> Result<()> {
    for (i, marker) in s.match_indices(['$', '@']) {
        if s[..i].chars().next_back().is_some_and(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '(' | '[' | '{' | '“' | '‘' | '"' | '\'' | ',' | ';' | '—' | '–'
                )
        }) {
            continue;
        }
        let prefix = &s[s.floor_char_boundary(i.saturating_sub(512))..i];
        if prefix
            .rsplit_once('\n')
            .map_or(prefix, |(_, line)| line)
            .trim_start()
            .starts_with('=')
            || prefix
                .rsplit(char::is_whitespace)
                .next()
                .is_some_and(|w| w.contains("://") || w.starts_with("mailto:"))
        {
            continue;
        }
        let tail = &s[i + 1..];
        let (token, first) = if let Some(braced) = tail.strip_prefix('{').filter(|_| marker == "@")
        {
            let Some((value, _)) = braced[..braced.floor_char_boundary(500)].split_once('}') else {
                continue;
            };
            let alias = norm(value);
            (format!("@{{{alias}}}"), head(&alias).to_owned())
        } else {
            let mut end = 0;
            for (j, c) in tail.char_indices() {
                if j >= 480
                    || (matches!(c, '.' | ':') && tail[j + 1..].starts_with(char::is_whitespace))
                    || !(word(c) || marker == "@" && j > 0 && c == ' ')
                {
                    break;
                }
                end = j + c.len_utf8();
            }
            let alias = norm(tail[..end].trim_end_matches(['.', ':', '-', ' ']));
            if alias.is_empty()
                || (marker == "$" && tail[end..].starts_with('$'))
                || !alias.chars().next().is_some_and(char::is_alphanumeric)
            {
                continue;
            }
            if marker == "$" && !alias.chars().any(char::is_alphabetic) {
                continue;
            }
            (format!("{marker}{alias}"), head(&alias).to_owned())
        };
        if first.is_empty() {
            continue;
        }
        let start = s[..i]
            .char_indices()
            .rev()
            .nth(54)
            .map_or(0, |(pos, _)| pos);
        let end = s[i..]
            .char_indices()
            .nth(150)
            .map_or(s.len(), |(pos, _)| i + pos);
        // Keep the excerpt on the line that contains the mention. Notes have
        // separate lines for the location, quotation, commentary and tags.
        let before = &s[start..i];
        let after = &s[i..end];
        let (before, clipped_left) = match before.rsplit_once('\n') {
            Some((_, line)) => (line, false),
            None if start == 0 => (before, false),
            None => (
                before.trim_start_matches(|c: char| !c.is_whitespace()),
                true,
            ),
        };
        let (after, clipped_right) = match after.split_once('\n') {
            Some((line, _)) => (line, false),
            None if end == s.len() => (after, false),
            None => (
                after
                    .rsplit_once(char::is_whitespace)
                    .map_or(after, |(words, _)| words),
                true,
            ),
        };
        let excerpt = format!(
            "{}{}{}{}",
            if clipped_left { "… " } else { "" },
            before.trim_start(),
            after.trim_end(),
            if clipped_right { "…" } else { "" }
        );
        add(&first, &token, &excerpt, i)?;
    }
    Ok(())
}

fn suggest(db: &Connection, input: &str) -> Result<Value> {
    ensure!(input.len() <= 800_000, "Select a shorter passage");
    let terms = input
        .split(|c: char| !word(c))
        .map(|s| s.trim_matches(['.', ':', '-']).to_lowercase())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    let mut q = db.prepare_cached(
        "SELECT a.alias,a.entity_id FROM entity_aliases a
        CROSS JOIN active_entities e ON e.id=a.entity_id WHERE a.head=? LIMIT 100",
    )?;
    let mut suggestions = vec![];
    for (i, w) in terms.iter().enumerate() {
        let mut rows = q.query([w])?;
        while let Some(row) = rows.next()? {
            let alias = row.get_ref(0)?.as_str()?;
            let id: String = row.get(1)?;
            if alias
                .split_whitespace()
                .zip(&terms[i..])
                .all(|(a, b)| a == b)
                && alias.split_whitespace().count() <= terms.len() - i
                && seen.insert(id.clone())
            {
                suggestions.push(get(db, &id)?);
                if suggestions.len() == 50 {
                    return Ok(json!(suggestions));
                }
            }
        }
    }
    Ok(Value::Array(suggestions))
}

fn record(db: &Connection, kind: &str, id: &str, part: &str, locator: &str, s: &str) -> Result<()> {
    if !s.contains(['$', '@']) {
        return Ok(());
    }
    let mut known = HashMap::new();
    markers(s, |first, token, snippet, _| {
        if known.contains_key(token) {
            return Ok(());
        }
        let resolved = resolve(db, token)?;
        db.prepare_cached(
            "INSERT OR IGNORE INTO entity_mentions
            (kind,item_id,part,token,head,locator,snippet,entity_id) VALUES(?,?,?,?,?,?,?,?)",
        )?
        .execute(params![
            kind, id, part, token, first, locator, snippet, resolved
        ])?;
        known.insert(token.to_owned(), ());
        Ok(())
    })
}
fn index_one(db: &Connection, collection: &str, key: i64) -> Result<()> {
    let sql=match collection{
        "note"=>"SELECT n.id,'','',f.title||char(10)||f.details FROM research_notes n JOIN research_fts f ON f.rowid=n.seq WHERE n.seq=?",
        "deadline"=>"SELECT id,'','',title||char(10)||description FROM deadlines WHERE rowid=?",
        "document"=>"SELECT id,'','',CASE WHEN deadline_id IS NULL THEN title ELSE '' END FROM documents WHERE rowid=?",
        "source"=>"SELECT id,'','',title FROM sources WHERE rowid=?",
        "page"=>"SELECT id,cast(page AS TEXT),locator,text FROM source_pages WHERE seq=?",
        "block"=>"SELECT b.document_id,cast(b.version AS TEXT),b.block_id,b.body FROM document_blocks b JOIN draft_fts f ON f.rowid=b.version WHERE b.version=? AND (instr(b.plain,'$') OR instr(b.plain,'@'))",
        "sheet"=>"SELECT id,'','',title FROM sheets WHERE rowid=?",
        _=>bail!("Unknown financial index"),
    };
    let kind = match collection {
        "page" => "source",
        "block" => "document",
        other => other,
    };
    let mut q = db.prepare_cached(sql)?;
    let mut rows = q.query([key])?;
    let Some(row) = rows.next()? else {
        return Ok(());
    };
    let id = row.get_ref(0)?.as_str()?;
    let part = row.get_ref(1)?.as_str()?;
    let locator = row.get_ref(2)?.as_str()?;
    if collection == "sheet" {
        db.prepare_cached("DELETE FROM entity_mentions WHERE kind='sheet' AND item_id=?")?
            .execute([id])?;
        // Formulas may contain absolute references like $A$1. Only index
        // prose from literal cells and never change a cell or computed value.
        let mut cells = db.prepare_cached(
            "SELECT j.key,j.value->>'raw' FROM sheets s,json_each(s.cells) j
            WHERE s.rowid=? AND (instr(s.cells,'@') OR instr(s.cells,'$'))
            AND (instr(j.value,'@') OR instr(j.value,'$'))",
        )?;
        let mut values = cells.query([key])?;
        while let Some(cell) = values.next()? {
            let address = cell.get_ref(0)?.as_str()?;
            let raw = cell.get_ref(1)?.as_str()?;
            if !raw.trim_start().starts_with('=') {
                record(db, kind, id, address, address, raw)?;
            }
        }
    } else {
        db.prepare_cached("DELETE FROM entity_mentions WHERE kind=? AND item_id=? AND part=?")?
            .execute([kind, id, part])?;
    }
    // Transcript timestamps and custom slide names are not page numbers.
    // Keep standard labels readable, and give all other pages a stable route.
    let routed;
    let locator = if collection == "page"
        && locator != part
        && !["page", "slide", "chapter", "section", "image"]
            .iter()
            .any(|field| locator.eq_ignore_ascii_case(&format!("{field} {part}")))
    {
        routed = format!("page={part}");
        routed.as_str()
    } else {
        locator
    };
    let raw = row.get_ref(3)?.as_str()?;
    if collection == "block" {
        return record(
            db,
            kind,
            id,
            part,
            locator,
            &prose(&serde_json::from_str(raw)?),
        );
    }
    record(db, kind, id, part, locator, raw)
}

fn owner(db: &Connection, kind: &str, id: &str) -> Result<()> {
    let table = COLLECTIONS
        .iter()
        .find(|(k, _)| *k == kind)
        .context("Invalid collection")?
        .1;
    let key = db
        .prepare_cached(&format!("SELECT rowid FROM {table} WHERE id=?"))?
        .query_row([id], |r| r.get(0))
        .optional()?;
    if let Some(k) = key {
        index_one(db, kind, k)?;
    }
    Ok(())
}

// Called inside the same write transaction as the item. A failed tag
// assignment cannot leave a half-created item or an orphaned tag.
pub fn after_write(
    db: &Connection,
    action: &str,
    a: &Value,
    result: &Value,
    actor: &str,
) -> Result<()> {
    let mut budget = 32;
    if matches!(
        action,
        "save_research_note" | "create_deadline" | "update_deadline"
    ) {
        for field in ["title", "body", "summary", "description"] {
            if field == "title" && !a["source_id"].is_null() {
                continue;
            }
            if let Some(s) = a[field].as_str() {
                let prior = a["id"].as_str().map(|id| {
                    (
                        if action == "save_research_note" {
                            "note"
                        } else {
                            "deadline"
                        },
                        id,
                    )
                });
                infer(db, s, false, prior, &mut budget)?;
            }
        }
    }
    let item = match action {
        "create_deadline" | "update_deadline" | "undo_deadline" => {
            Some(("deadline", text(result, "id")?))
        }
        "save_research_note" => Some(("note", text(result, "id")?)),
        "review_sheet_suggestion" if a["accept"] != true => None,
        "create_sheet" | "save_sheet" | "review_sheet_suggestion" => {
            Some(("sheet", text(result, "id")?))
        }
        "create_document" | "update_document_info" => Some(("document", text(result, "id")?)),
        "create_source" | "import_source" | "finish_source_upload" => {
            Some(("source", text(result, "id")?))
        }
        _ => None,
    };
    if let Some((kind, id)) = item {
        owner(db, kind, id)?;
        if action == "create_deadline" && a["document_id"].is_string() {
            owner(db, "document", id)?;
        }
        if !a["entity_ids"].is_null() {
            let ids = a["entity_ids"]
                .as_array()
                .context("Expected a list of entity IDs")?;
            ensure!(ids.len() <= 50, "Add up to 50 tags at once");
            for target in ids {
                tag(
                    db,
                    kind,
                    id,
                    target.as_str().context("Invalid entity ID")?,
                    true,
                )?;
            }
        }
    }
    match action {
        "index_source" => {
            let id = text(a, "id")?;
            if let Some(pages) = a["pages"].as_array() {
                for p in pages {
                    let key = db
                        .prepare_cached("SELECT seq FROM source_pages WHERE id=? AND page=?")?
                        .query_row(params![id, p["page"].as_i64()], |r| r.get(0))?;
                    index_one(db, "page", key)?;
                }
            }
        }
        "create_document" | "save_document" | "review_suggestion" => {
            let id = if action == "create_document" {
                text(result, "id")?
            } else {
                a["document_id"]
                    .as_str()
                    .or_else(|| a["deadline_id"].as_str())
                    .context("Missing document ID")?
            };
            db.prepare_cached(
                "DELETE FROM entity_mentions WHERE kind='document' AND item_id=? AND part!=''
                    AND NOT EXISTS(SELECT 1 FROM draft_fts f WHERE f.rowid=cast(part AS INTEGER))",
            )?
            .execute([id])?;
            let mut blocks = db.prepare_cached(
                "SELECT b.document_id,cast(b.version AS TEXT),b.block_id,b.body
                 FROM entity_changed_blocks c CROSS JOIN document_blocks b ON b.version=c.version
                 CROSS JOIN draft_fts f ON f.rowid=b.version",
            )?;
            let mut rows = blocks.query([])?;
            while let Some(r) = rows.next()? {
                let body = prose(&serde_json::from_str(r.get_ref(3)?.as_str()?)?);
                if action == "save_document" && actor == "user" && budget > 0 {
                    infer(db, &body, true, None, &mut budget)?;
                }
                record(
                    db,
                    "document",
                    r.get_ref(0)?.as_str()?,
                    r.get_ref(1)?.as_str()?,
                    r.get_ref(2)?.as_str()?,
                    &body,
                )?;
            }
            db.execute("DELETE FROM entity_changed_blocks", [])?;
        }
        _ => {}
    }
    Ok(())
}

// Resume an upgrade a few hundred rows at a time. New writes already index
// their own text. The migration itself needs only seven indexed MAX queries.
pub fn backfill(db: &Connection, limit: usize) -> Result<usize> {
    let mut count = 0;
    let limit = limit.clamp(1, 500);
    for &(kind, table) in COLLECTIONS {
        let Some((cursor, last)) = db
            .prepare_cached("SELECT cursor,last_row FROM entity_backfill WHERE collection=?")?
            .query_row([kind], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .optional()?
        else {
            continue;
        };
        let keys = db
            .prepare_cached(&format!(
                "SELECT rowid FROM {table} WHERE rowid>? AND rowid<=? ORDER BY rowid LIMIT ?"
            ))?
            .query_map(params![cursor, last, limit - count], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for &key in &keys {
            index_one(db, kind, key)?;
        }
        count += keys.len();
        if count < limit || keys.last() == Some(&last) {
            db.execute("DELETE FROM entity_backfill WHERE collection=?", [kind])?;
        } else {
            db.execute(
                "UPDATE entity_backfill SET cursor=? WHERE collection=?",
                params![keys.last(), kind],
            )?;
        }
        if count >= limit {
            break;
        }
    }
    Ok(count)
}

// A provisional symbol is a convenient starting point, not a second copy of
// the company when the owner subsequently fills out its name and exchange.
fn refine_or_create(db: &Connection, a: &Value) -> Result<Value> {
    let (base, qualified) = if a["kind"] == "ticker" {
        let symbol = text(a, "symbol")?.trim().to_ascii_uppercase();
        let exchange = a["exchange"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        (
            format!("ticker::{symbol}"),
            format!("ticker:{exchange}:{symbol}"),
        )
    } else {
        let name = norm(text(a, "name")?);
        (
            format!("topic:{name}"),
            format!("{}:{name}", text(a, "kind")?),
        )
    };
    let inferred = db
        .prepare_cached(
            "SELECT id,revision,EXISTS(SELECT 1 FROM entity_trash t WHERE t.entity_id=e.id)
      FROM entities e WHERE inferred AND identity_key IN (?1,?2)
      ORDER BY identity_key=?2 DESC LIMIT 1",
        )?
        .query_row(params![base, qualified], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .optional()?;
    if let Some((id, revision, trashed)) = inferred {
        ensure!(
            !trashed,
            "This entity is in Trash. Restore it in Archive first."
        );
        let mut edit = a.clone();
        edit["id"] = json!(id);
        edit["revision"] = json!(revision);
        save(db, &edit, Save::Update)
    } else {
        save(db, a, Save::Create)
    }
}

fn prose(block: &Value) -> String {
    fn walk(v: &Value, s: &mut String) {
        match v["type"].as_str() {
            Some("codeBlock" | "internalLink" | "citation" | "figure") => s.push('\n'),
            Some("text") => {
                if v["marks"].as_array().is_some_and(|marks| {
                    marks
                        .iter()
                        .any(|m| m["type"] == "code" || m["type"] == "link")
                }) {
                    s.push('\n');
                } else if let Some(text) = v["text"].as_str() {
                    s.push_str(text);
                }
            }
            _ => {
                if matches!(
                    v["type"].as_str(),
                    Some("paragraph" | "heading" | "hardBreak")
                ) {
                    s.push('\n');
                }
                if let Some(children) = v["content"].as_array() {
                    for child in children {
                        walk(child, s);
                    }
                }
            }
        }
    }
    let mut output = String::new();
    walk(block, &mut output);
    output
}

// Only authored text can create records. Imported quotes, indexes, source
// material and sheets may resolve existing symbols but never grow the registry.
// Unresolved text beyond this per-write budget is still searchable/indexed.
fn infer(
    db: &Connection,
    s: &str,
    draft: bool,
    prior: Option<(&str, &str)>,
    budget: &mut usize,
) -> Result<()> {
    if *budget == 0 || !s.contains(['$', '@']) {
        return Ok(());
    }
    markers(s, |first, token, _, at| {
        if *budget == 0 {
            return Ok(());
        }
        let rest = &s[at + 1..];
        let braced = token.starts_with("@{");
        let field = if braced {
            rest[1..].split('}').next().unwrap_or_default().trim()
        } else {
            let name = rest
                .split(|c| !word(c))
                .next()
                .unwrap_or_default()
                .trim_end_matches(['.', ':', '-']);
            if draft && name.len() == rest.len() {
                return Ok(());
            }
            name
        };
        if field.is_empty()
            || field.chars().count() > 120
            || field.contains(['{', '}'])
            || field.contains(char::is_control)
        {
            return Ok(());
        }
        // Never guess a new listing when a known alias, partial name or
        // ambiguous ticker already explains this token.
        let exists = if braced {
            db.prepare_cached(
                "SELECT 1 FROM entity_aliases WHERE alias=?1
                UNION ALL SELECT 1 FROM entity_suppressions WHERE alias=?1",
            )?
            .exists([norm(field)])?
        } else {
            db.prepare_cached(
                "SELECT 1 FROM entity_aliases WHERE head=?1
                UNION ALL SELECT 1 FROM entity_suppressions WHERE head=?1",
            )?
            .exists([first])?
        };
        if exists {
            return Ok(());
        }
        if let Some((kind, id)) = prior {
            // Do not resurrect a removed alias when the user edits another field.
            if db
                .prepare_cached(
                    "SELECT 1 FROM entity_mentions WHERE kind=? AND item_id=? AND token=?",
                )?
                .exists([kind, id, token])?
            {
                return Ok(());
            }
        }
        let fields = if token.starts_with('$') {
            let (exchange, symbol) = if let Some((x, symbol)) = field.split_once(':') {
                (Some(x), symbol)
            } else {
                (None, field)
            };
            let code = |s: &str| {
                !s.is_empty()
                    && s.len() <= 32
                    && s.as_bytes()[0].is_ascii_alphanumeric()
                    && s.as_bytes()[s.len() - 1].is_ascii_alphanumeric()
                    && s.bytes().all(|b| {
                        b.is_ascii_uppercase() || b.is_ascii_digit() || b"-._".contains(&b)
                    })
            };
            if !code(symbol)
                || exchange.is_some_and(|x| !code(x))
                || (exchange.is_none() && !symbol.as_bytes()[0].is_ascii_uppercase())
            {
                return Ok(());
            }
            // A fresh qualified marker also registers its bare symbol.
            // It must not undo suppression of the unqualified marker.
            if exchange.is_some() && reserved(db, &norm(symbol))? {
                return Ok(());
            }
            // $A1, $AB42, $XFD3 and absolute-cell notation belong to sheets.
            let letters = symbol.bytes().take_while(u8::is_ascii_uppercase).count();
            if exchange.is_none()
                && letters <= 3
                && letters < symbol.len()
                && symbol[letters..].bytes().all(|b| b.is_ascii_digit())
            {
                return Ok(());
            }
            json!({"name":symbol,"kind":"ticker","symbol":symbol,"exchange":exchange})
        } else {
            if !braced {
                let next = &rest[field.len()..];
                if field.contains(['.', ':'])
                    || !field.chars().next().is_some_and(char::is_alphabetic)
                    || (next.starts_with(' ')
                        && !field.chars().skip(1).any(char::is_uppercase)
                        && next
                            .trim_start()
                            .chars()
                            .next()
                            .is_some_and(char::is_uppercase))
                {
                    return Ok(());
                }
            }
            json!({"name":field,"kind":"topic"})
        };
        let e = save(db, &fields, Save::Infer)?;
        db.prepare_cached("UPDATE entities SET inferred=1 WHERE id=?")?
            .execute([text(&e, "id")?])?;
        *budget -= 1;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notebook_tag_batches_match_single_reads_and_hide_trashed_items() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::Store::open(dir.path())?;
        let call = |name: &str, args: Value| db.call(name, args, "user");
        let d = call(
            "create_deadline",
            json!({"title":"Call","due_local":"2099-01-01","timezone":"UTC"}),
        )?;
        let a = call(
            "save_research_note",
            json!({"title":"A","deadline_id":d["id"],"body":"$ACME and @FedRate"}),
        )?;
        let b = call(
            "save_research_note",
            json!({"title":"B","project_id":"personal","body":"$ACME"}),
        )?;
        let ticker = call("search_entities", json!({"query":"ACME"}))?[0]["id"].clone();
        call(
            "tag_entity",
            json!({"kind":"note","id":a["id"],"entity_id":ticker}),
        )?;
        let args = json!({"kind":"note","ids":[a["id"],b["id"],a["id"],"missing"]});
        let batch = call("list_entity_tags_batch", args.clone())?;
        for note in [&a, &b] {
            let single = call("list_entity_tags", json!({"kind":"note","id":note["id"]}))?;
            assert_eq!(batch[note["id"].as_str().unwrap()], single);
        }
        assert_eq!(batch["missing"], json!([]));
        let activity = call("get_entity_context", json!({"id":ticker}))?;
        assert_eq!(activity["deadline_total"], 1);
        assert_eq!(activity["upcoming"][0]["id"], d["id"]);
        call(
            "update_deadline",
            json!({"id":d["id"],"revision":1,"status":"trashed"}),
        )?;
        let after = call("list_entity_tags_batch", args.clone())?;
        assert_eq!(after[a["id"].as_str().unwrap()], json!([]));
        assert!(call(
            "list_entity_tags_batch",
            json!({"kind":"note","ids":vec!["id";81]})
        )
        .is_err());
        call("set_preferences", json!({"assistant":true}))?;
        assert!(db
            .call("list_entity_tags_batch", args, "assistant")
            .is_err());
        Ok(())
    }

    #[test]
    fn v4_upgrade_preserves_the_unflushed_journal_and_pre_upgrade_snapshot() -> Result<()> {
        use crate::{journal, recovery, sources, Store};
        let dir = tempfile::tempdir()?;
        let branch;
        {
            let db = Connection::open(dir.path().join("tauris.db"))?;
            crate::configure(&db)?;
            db.execute_batch(include_str!("../tests/fixtures/workspace-v3.sql"))?;
            sources::migrate(&db)?;
            init(&db)?;
            recovery::init(&db)?;
            // v4 also split file_links out of the derived links view.
            db.execute_batch(
                "CREATE VIEW file_links AS SELECT * FROM derived_links; PRAGMA user_version=4;",
            )?;
            journal::init(&db)?;
            journal::ensure_base(dir.path(), &db)?;
            let tx = db.unchecked_transaction()?;
            tx.execute_batch("INSERT INTO entities VALUES('symbol','ticker','Acme','ACME',NULL,'[]','ticker::ACME',1,'2025-01-01',1);
                INSERT INTO entity_aliases VALUES('acme','acme','symbol');
                INSERT INTO project_items(project_id,kind,item_id) VALUES('personal','entity','symbol');")?;
            journal::record(&tx, "create_entity", "user")?;
            tx.commit()?;
            branch = journal::status(dir.path(), &db)?["branch"].clone();
        }
        let app = Store::open(dir.path())?;
        let call = |name: &str, args: Value| app.call(name, args, "user");
        let before = call("list_backups", json!({}))?[0].clone();
        assert!(before.as_str().unwrap().ends_with("-before-upgrade"));
        let target = json!({"id":"symbol","revision":1});
        call("trash_entity", target.clone())?;
        call("restore_point", json!({"branch":branch,"sequence":1}))?;
        assert_eq!(
            call("search_entities", json!({"query":"$ACME"}))?[0]["id"],
            "symbol"
        );
        call("trash_entity", target)?;
        call("restore_backup", json!({"name":before}))?;
        assert_eq!(
            call("list_items", json!({"kind":"entity"}))?[0]["id"],
            "symbol"
        );
        let db = app.lock()?;
        assert_eq!(crate::schema_version(&db)?, 5);
        recovery::validate_sqlite(&db)?;
        Ok(())
    }

    #[test]
    fn matching_stays_ambiguous_across_deletion_backfill_and_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let app = crate::Store::open(dir.path())?;
        let call = |name: &str, args: Value| app.call(name, args, "user");
        let create = |exchange: &str| {
            call(
                "create_entity",
                json!({"kind":"ticker","symbol":"ACME","name":"Acme","exchange":exchange}),
            )
        };
        let removed = create("XNAS")?;
        let kept = create("XLON")?;
        let n = call(
            "save_research_note",
            json!({"project_id":"personal","title":"Watch $ACME"}),
        )?;
        let tags = || call("list_entity_tags", json!({"kind":"note","id":n["id"]}));
        assert_eq!(tags()?, json!([]));
        let t = call("trash_entity", removed)?;
        assert_eq!(tags()?, json!([]));
        let trashed_point = call("protect_now", json!({}))?;
        call("purge_entity", t.clone())?;
        let purged_point = call("protect_now", json!({}))?;
        call(
            "restore_point",
            json!({"branch":trashed_point["branch"],"sequence":trashed_point["sequence"]}),
        )?;
        assert_eq!(call("list_trashed_entities", json!({}))?[0]["id"], t["id"]);
        call(
            "restore_point",
            json!({"branch":purged_point["branch"],"sequence":purged_point["sequence"]}),
        )?;
        assert_eq!(call("list_trashed_entities", json!({}))?, json!([]));
        call(
            "update_entity",
            json!({"id":kept["id"],"revision":1,"name":"Another name"}),
        )?;
        call("reindex_entities", json!({}))?;
        {
            let db = app.lock()?;
            let tx = db.unchecked_transaction()?;
            while backfill(&tx, 5)? > 0 {}
            crate::journal::record(&tx, "reindex_entities", "system")?;
            tx.commit()?;
        }
        assert_eq!(tags()?, json!([]));
        assert_eq!(
            call("search_entities", json!({"query":"$ACME"}))?[0]["id"],
            kept["id"]
        );
        Ok(())
    }

    #[test]
    fn upgrade_populated_v3_and_resume_after_one_row() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("../tests/fixtures/workspace-v3.sql"))?;
        assert_eq!(crate::schema_version(&db)?, 3);
        crate::migrate(&db, 3)?;
        let ticker = save(
            &db,
            &json!({"kind":"ticker","name":"Acme Inc","symbol":"ACME"}),
            Save::Create,
        )?;
        assert_eq!(backfill(&db, 1)?, 1);
        let mut processed = 1;
        while backfill(&db, 1)? > 0 {
            processed += 1;
        }
        assert_eq!(processed, 5);
        assert_eq!(context(&db, &json!({"id":ticker["id"]}))?["total"], 2);
        let topic = save(&db, &json!({"kind":"topic","name":"Rates"}), Save::Create)?;
        let notes = context(&db, &json!({"id":topic["id"]}))?;
        assert_eq!(notes["items"][0]["kind"], "note");
        assert_eq!(notes["items"][0]["title"], "Annual report");
        assert_eq!(
            db.query_row("SELECT count(*) FROM document_revisions", [], |r| r
                .get::<_, i64>(0))?,
            2
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))?,
            0
        );
        Ok(())
    }
}
