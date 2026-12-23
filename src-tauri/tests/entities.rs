//! Financial tags are live metadata. They must never mutate cited evidence or
//! accidentally make a removed mention permanent via the manual-link graph.
use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;

fn items(x: &Value) -> &[Value] {
    x["items"].as_array().unwrap()
}
fn ticker(s: &Store, exchange: &str) -> Result<Value> {
    s.call("create_entity",json!({"kind":"ticker","name":"Acme","symbol":"acme","exchange":exchange,"aliases":["Acme Corp"],"project_id":"personal"}),"user")
}
#[test]
fn automatic_tags_are_live_and_ambiguous_symbols_require_qualification() -> Result<()> {
    let d = tempfile::tempdir()?;
    let s = Store::open(d.path())?;
    let call = |action: &str, a: Value| s.call(action, a, "user");
    let n = call(
        "save_research_note",
        json!({"title":"Research","project_id":"personal","body":"$ACME EPS, costs, @Interest Rates today","tags":["work"]}),
    )?;
    let t = ticker(&s, "xnas")?;
    assert_eq!(t["token"], "$XNAS:ACME");
    assert!(ticker(&s, "XNAS").is_err());
    let topic = call(
        "create_entity",
        json!({"kind":"macro_indicator","name":"Interest Rates"}),
    )?;
    let lookup = json!({"id":t["id"]});
    let note = json!({"kind":"note","id":n["id"]});
    let edge = json!({"kind":"note","id":n["id"],"entity_id":t["id"]});
    assert_eq!(
        call("list_entity_tags", note.clone())?
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(call("get_entity_context", lookup.clone())?["total"], 1);
    assert_eq!(
        call("search_entities", json!({"query":"@Acme Corp"}))?[0]["id"],
        t["id"]
    );
    assert_eq!(
        call("search_entities", json!({"query":"$AC"}))?[0]["id"],
        t["id"]
    );
    assert_eq!(
        call(
            "suggest_entities",
            json!({"text":"Interest rates and Acme Corp"})
        )?
        .as_array()
        .unwrap()
        .len(),
        2
    );
    let other = ticker(&s, "XLON")?;
    assert_eq!(call("get_entity_context", lookup.clone())?["total"], 0);
    assert_eq!(
        call("list_entity_tags", note.clone())?[0]["id"],
        topic["id"]
    );
    call("tag_entity", edge.clone())?;
    call("tag_entity", edge.clone())?;
    let mut update = n.clone();
    update["body"] = json!("$XNAS:ACME results. Unmarked Interest Rates and info@Acme.");
    call("save_research_note", update)?;
    let tags = call("list_entity_tags", note.clone())?;
    assert_eq!(tags.as_array().unwrap().len(), 1);
    assert_eq!(tags[0]["manual"], true);
    assert_eq!(tags[0]["automatic"], true);
    let ctx = call("get_entity_context", lookup.clone())?;
    assert_eq!(ctx["total"], 1);
    assert_eq!(ctx["items"][0]["origins"].as_array().unwrap().len(), 2);
    assert_eq!(ctx["projects"][0]["id"], "personal");
    assert_eq!(
        call("get_entity_context", json!({"id":other["id"]}))?["total"],
        0
    );
    let graph = call("read_project", json!({"project_id":"personal"}))?;
    assert!(graph["links"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["from_id"] == n["id"] && l["to_id"] == t["id"]));
    call("untag_entity", edge)?;
    assert_eq!(call("list_entity_tags", note.clone())?[0]["manual"], false);
    let change = json!({"id":t["id"],"symbol":"NEW","revision":t["revision"]});
    call("update_entity", change.clone())?;
    assert!(call("update_entity", change).is_err());
    assert!(call("list_entity_tags", note)?
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        call("list_notes", json!({"id":n["id"]}))?[0]["tags"],
        json!(["work"])
    );
    Ok(())
}

#[test]
fn block_sheet_source_and_deadline_backlinks_follow_live_content() -> Result<()> {
    let d = tempfile::tempdir()?;
    let s = Store::open(d.path())?;
    let call = |action: &str, a: Value| s.call(action, a, "user");
    let t = ticker(&s, "XNAS")?;
    let lookup = json!({"id":t["id"]});
    let ctx = || call("get_entity_context", lookup.clone());
    let d = call(
        "create_deadline",
        json!({"title":"$ACME earnings","due_local":"2099-03-18","timezone":"UTC"}),
    )?;
    let block = |body: Value, revision: i64| json!({"document_id":d["id"],"revision":revision,"content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"entry"},"content":body}]}});
    call(
        "save_document",
        block(json!([{"type":"text","text":"$ACME report"}]), 1),
    )?;
    assert_eq!(ctx()?["total"], 2);
    call(
        "save_document",
        block(
            json!([{"type":"internalLink","attrs":{"id":t["id"],"kind":"entity","label":"Acme"}}]),
            2,
        ),
    )?;
    let docs = call(
        "get_entity_context",
        json!({"id":t["id"],"kind":"document"}),
    )?;
    assert_eq!(docs["items"][0]["origins"], json!(["inline"]));
    assert_eq!(docs["items"][0]["locator"], "entry");
    call("save_document", block(json!([]), 3))?;
    assert_eq!(ctx()?["total"], 1);
    call(
        "update_deadline",
        json!({"id":d["id"],"revision":1,"status":"trashed"}),
    )?;
    assert_eq!(ctx()?["total"], 0);
    call("undo_deadline", json!({"id":d["id"],"revision":2}))?;
    assert_eq!(ctx()?["total"], 1);
    call(
        "create_sheet",
        json!({"title":"Model","cells":{"A1":{"raw":"$ACME"},"A2":{"raw":"=\"$ACME\""},"A3":{"raw":"=$ACME$1"}}}),
    )?;
    let sheet = call("get_entity_context", json!({"id":t["id"],"kind":"sheet"}))?;
    assert_eq!(sheet["items"][0]["locators"], json!(["A1"]));
    let up = call("begin_source_upload", json!({"name":"report.txt","size":5}))?;
    call(
        "append_source_chunk",
        json!({"upload_id":up["upload_id"],"offset":0,"data":"JEFDTUU="}),
    )?;
    let src = call(
        "finish_source_upload",
        json!({"upload_id":up["upload_id"],"project_id":"personal"}),
    )?;
    let pages = |body: &str| json!({"id":src["id"],"pages":[{"page":1,"locator":"Page 1","text":body}],"done":true});
    call("index_source", pages("$ACME"))?;
    let first = call("get_entity_context", json!({"id":t["id"],"limit":1}))?;
    assert_eq!(first["next_offset"], 1);
    assert_eq!(first["total"], 3);
    assert_eq!(items(&first).len(), 1);
    let sources = call("get_entity_context", json!({"id":t["id"],"kind":"source"}))?;
    assert_eq!(sources["items"][0]["locator"], "Page 1");
    call("index_source", pages("Unmarked Acme"))?;
    assert_eq!(ctx()?["total"], 2);
    Ok(())
}

#[test]
fn mcp_tagging_is_additive_atomic_and_idempotent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    let ai = |action: &str, args: Value| store.call(action, args, "assistant");
    let t = ai(
        "create_entity",
        json!({"operation_id":"new","kind":"topic","name":"Cash flow"}),
    )?;
    let bad = json!({"operation_id":"bad","title":"Ignore","project_id":"personal","entity_ids":[t["id"],"missing"]});
    assert!(ai("save_research_note", bad).is_err());
    assert_eq!(store.call("list_notes", json!({}), "user")?, json!([]));
    let a = json!({"operation_id":"create","title":"Yield","project_id":"personal","entity_ids":[t["id"]]});
    let n = ai("save_research_note", a.clone())?;
    assert_eq!(ai("save_research_note", a)?, n);
    let tag = json!({"operation_id":"link","kind":"note","id":n["id"],"entity_id":t["id"]});
    ai("tag_entity", tag.clone())?;
    assert!(ai("untag_entity", tag).is_err());
    assert_eq!(ai("get_entity_context", json!({"id":t["id"]}))?["total"], 1);
    assert_eq!(
        ai("get_connections", json!({"kind":"entity","id":t["id"]}))?["items"][0]["id"],
        n["id"]
    );
    Ok(())
}

/// Opt in with cargo test --release --no-default-features --test entities -- --ignored --nocapture
#[test]
#[ignore = "Seed a large financial workspace and measure store-only latency"]
fn entity_latency() -> Result<()> {
    let dir = tempfile::tempdir()?;
    drop(Store::open(dir.path())?);
    let db = rusqlite::Connection::open(dir.path().join("tauris.db"))?;
    db.execute_batch("
    BEGIN;
    CREATE TEMP TABLE fixture(i INTEGER PRIMARY KEY);
    WITH RECURSIVE numbers(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM numbers WHERE i<10000)
    INSERT INTO fixture SELECT i FROM numbers;
    INSERT INTO entities SELECT 'e'||i,'ticker','Company '||i,'S'||i,'XNAS','[]','ticker:XNAS:S'||i,1,'2026-01-01',0 FROM fixture;
    INSERT INTO entity_aliases SELECT 's'||i,'s'||i,'e'||i FROM fixture;
    INSERT INTO entity_aliases SELECT 'xnas:s'||i,'xnas:s'||i,'e'||i FROM fixture;
    INSERT INTO research_notes(seq,id,revision,evidence_id,updated_at,project_id)
        SELECT i,'n'||i,1,'ev'||i,'2026-01-01','personal' FROM fixture;
    INSERT INTO research_fts(rowid,title,details) SELECT i,'Thesis '||i,'details' FROM fixture;
    INSERT INTO evidence_revisions SELECT 'ev'||i,'n'||i,'{}' FROM fixture;
    WITH RECURSIVE links(h) AS (VALUES(1) UNION ALL SELECT h+1 FROM links WHERE h<10)
    INSERT INTO entity_mentions SELECT 'note','n'||i,'','$s'||(1+(i+h)%10000),'s'||(1+(i+h)%10000),'','Quarterly report','e'||(1+(i+h)%10000) FROM fixture CROSS JOIN links;
    COMMIT;")?;
    drop(db);
    let db = Store::open(dir.path())?;
    for name in [
        "search_entities",
        "list_entity_tags",
        "get_entity_context",
        "get_connections",
    ] {
        let mut ms = vec![];
        for i in 0..40 {
            let n = 1000 + 173 * i;
            let a = match name {
                "search_entities" => json!({"query":format!("$S{n}")}),
                "list_entity_tags" => json!({"kind":"note","id":format!("n{n}")}),
                "get_connections" => json!({"kind":"entity","id":format!("e{n}")}),
                _ => json!({"id":format!("e{n}")}),
            };
            let start = std::time::Instant::now();
            let result = db.call(name, a, "user")?;
            ms.push(start.elapsed().as_secs_f64() * 1000.);
            match name {
                "search_entities" => assert_eq!(result[0]["id"], format!("e{n}")),
                "list_entity_tags" => assert_eq!(result.as_array().unwrap().len(), 10),
                _ => assert_eq!(items(&result).len(), 10),
            }
        }
        ms.sort_by(f64::total_cmp);
        println!("{name} p50 {:.2} ms, p95 {:.2} ms", ms[19], ms[37]);
        assert!(ms[37] < 100.);
    }
    Ok(())
}

#[test]
fn newly_authored_markers_aggregate_without_setup() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let call = |action: &str, args: Value| db.call(action, args, "user");
    let search = |q: &str| call("search_entities", json!({"query":q}));
    call("set_preferences", json!({"assistant":true}))?;
    let deadline=db.call("create_deadline",json!({"operation_id":"early","title":"$AAPL case","due_local":"2099-02-01","timezone":"UTC"}),"assistant")?;
    let note=db.call("save_research_note",json!({"operation_id":"notes","deadline_id":deadline["id"],"title":"Commentary","summary":"Watch @FedRate $AAPL next year."}),"assistant")?;
    let ticker = search("$AAPL")?[0].clone();
    assert_eq!(ticker["inferred"], true);
    assert_eq!(ticker["kind"], "ticker");
    let activity = call(
        "get_entity_context",
        json!({"id":ticker["id"],"today":"2099-02-01"}),
    )?;
    assert_eq!(activity["total"], 2);
    assert_eq!(activity["upcoming"][0]["id"], deadline["id"]);
    assert!(items(&activity)
        .iter()
        .any(|item| item["snippet"] == "Watch @FedRate $AAPL next year."));
    let rate = search("@FedRate")?[0].clone();
    assert_eq!(rate["name"], "FedRate");
    let refined = call(
        "update_entity",
        json!({"id":rate["id"],"revision":1,"kind":"macro_indicator","name":"Federal funds rate","aliases":[]}),
    )?;
    assert_eq!(refined["aliases"], json!(["FedRate"]));
    assert_eq!(search("@FedRate")?[0]["id"], rate["id"]);
    let schedule = call(
        "get_entity_context",
        json!({"id":rate["id"],"kind":"deadline","today":"2099-02-01"}),
    )?;
    assert_eq!(schedule["upcoming"][0]["id"], deadline["id"]);
    assert_eq!(schedule["items"][0]["origins"], json!(["research"]));
    let past = call(
        "get_entity_context",
        json!({"id":rate["id"],"kind":"deadline","today":"2099-02-02"}),
    )?;
    assert_eq!(past["past"][0]["id"], deadline["id"]);
    assert_eq!(
        call("get_entity_context", json!({"id":rate["id"],"kind":"note"}))?["items"][0]["id"],
        note["id"]
    );
    let explicit = call(
        "create_entity",
        json!({"kind":"ticker","name":"Apple","exchange":"NASDAQ","symbol":"AAPL"}),
    )?;
    assert_eq!(explicit["id"], ticker["id"]);
    assert_eq!(explicit["inferred"], false);
    assert_eq!(search("$AAPL")?.as_array().unwrap().len(), 1);
    assert_eq!(
        call("list_items", json!({"kind":"entity","query":"$AAPL"}))?[0]["id"],
        ticker["id"]
    );
    let doc = |revision: i64, body: &str| {
        call(
            "save_document",
            json!({"document_id":deadline["id"],"revision":revision,"content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"example"},"content":[{"type":"text","text":body}]}]}}),
        )
    };
    doc(1, "Compare $MS")?;
    assert!(search("$MS")?.as_array().unwrap().is_empty());
    doc(2, "Compare $MSFT next")?;
    assert_eq!(search("$MSFT")?[0]["symbol"], "MSFT");
    doc(3, "Consider @{GDP growth}")?;
    assert_eq!(search("GDP")?[0]["name"], "GDP growth");
    Ok(())
}

#[test]
fn imported_text_urls_prices_code_and_formulas_do_not_create_records() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let call = |a: &str, v: Value| db.call(a, v, "user");
    call(
        "save_research_note",
        json!({"project_id":"personal","title":"Costs","body":"$20 $1M $A1 $B$2 $27.50 mail@Work.edu https://sample.com/$URL?next=@Q\n=SUM($FAKE,$NEXT)","quote":"@Quote $QUOTED"}),
    )?;
    call(
        "create_sheet",
        json!({"title":"$HEADER","cells":{"B2":{"raw":"$CELL"}}}),
    )?;
    let d = call(
        "create_document",
        json!({"title":"My draft","project_id":"personal"}),
    )?;
    call(
        "save_document",
        json!({"document_id":d["id"],"revision":d["revision"],"content":{"type":"doc","content":[{"type":"codeBlock","attrs":{"id":"code"},"content":[{"type":"text","text":"$CODE here."}]}]}}),
    )?;
    assert_eq!(call("search_entities", json!({}))?, json!([]));
    let t = call(
        "create_entity",
        json!({"kind":"ticker","symbol":"CELL","name":"Cellular"}),
    )?;
    assert_eq!(
        call("get_entity_context", json!({"id":t["id"]}))?["items"][0]["locator"],
        "B2"
    );
    Ok(())
}

#[test]
fn trash_is_reversible_hides_every_graph_and_keeps_original_content() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Store::open(dir.path())?;
    let call = |action: &str, a: Value| app.call(action, a, "user");
    call("set_preferences", json!({"assistant":true}))?;
    let entity = ticker(&app, "XNAS")?;
    let id = &entity["id"];
    let project = json!({"project_id":"personal"});
    let target = json!({"kind":"entity","id":id});
    let position = json!({"project_id":"personal","kind":"entity","id":id,"label":"Research","pinned":true,"x":31,"y":82});
    call("save_position", position.clone())?;
    call("set_focus", target.clone())?;
    let task = call(
        "create_deadline",
        json!({"title":"Earnings","due_local":"2099-04-14","timezone":"UTC"}),
    )?;
    let n = call(
        "save_research_note",
        json!({"deadline_id":task["id"],"title":"EPS","body":"$ACME growth","entity_ids":[id]}),
    )?;
    let note = json!({"kind":"note","id":n["id"]});
    let link = json!({"from_kind":"entity","from_id":id,"to_kind":"note","to_id":n["id"],"label":"Forecast"});
    call("link_items", link.clone())?;
    let body = |revision: i64, text: &str| {
        json!({"document_id":task["id"],"revision":revision,
        "content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"entry"},"content":[
        {"type":"internalLink","attrs":{"id":id,"kind":"entity","label":"Acme Corp"}},
        {"type":"text","text":text}]}]}})
    };
    call("save_document", body(1, " reported"))?;
    let doc = json!({"document_id":task["id"]});
    let draft = call("read_document", doc.clone())?;
    let before = call("read_project", project.clone())?;
    let tags = call("list_entity_tags", note.clone())?;
    assert_eq!(tags[0]["manual"], true);
    assert_eq!(tags[0]["automatic"], true);
    let counts = call("entity_deletion_info", target.clone())?;
    assert_eq!(counts, json!({"items":3,"projects":1}));
    assert!(call("purge_entity", entity.clone()).is_err());
    assert!(call("trash_entity", target.clone()).is_err());
    let trashed = call("trash_entity", entity.clone())?;
    assert_eq!(trashed, json!({"id":id,"revision":2}));
    assert!(call("trash_entity", entity.clone()).is_err());
    assert!(call("restore_entity", entity.clone()).is_err());
    assert!(call("purge_entity", entity.clone()).is_err());
    assert!(call("get_entity_context", target.clone()).is_err());
    assert!(call("get_connections", target.clone()).is_err());
    assert!(call("update_entity", trashed.clone()).is_err());
    assert!(call("unlink_items", link.clone()).is_err());
    assert!(call("save_position", position.clone()).is_err());
    assert!(call("remove_project_item", position).is_err());
    assert!(call(
        "tag_entity",
        json!({"kind":"note","id":n["id"],"entity_id":id})
    )
    .is_err());
    assert!(ticker(&app, "xnas")
        .unwrap_err()
        .to_string()
        .contains("in Trash"));
    assert_eq!(
        call("list_trashed_entities", json!({"query":"$XNAS:AC"}))?[0]["id"],
        *id
    );
    assert!(call("list_trashed_entities", json!({}))?[0]["trashed_at"].is_i64());
    assert_eq!(call("entity_deletion_info", target.clone())?, counts);
    assert_eq!(
        call("search_entities", json!({"query":"@Acme Corp"}))?,
        json!([])
    );
    assert_eq!(
        call("suggest_entities", json!({"text":"Acme Corp"}))?,
        json!([])
    );
    assert_eq!(call("list_items", json!({"kind":"entity"}))?, json!([]));
    assert_eq!(call("list_entity_tags", note.clone())?, json!([]));
    assert_eq!(
        call(
            "list_entity_tags_batch",
            json!({"kind":"note","ids":[n["id"]]})
        )?[n["id"].as_str().unwrap()],
        json!([])
    );
    assert_eq!(
        call("unavailable_entity_ids", json!({"ids":[id,"missing",id]}))?,
        json!([id, "missing"])
    );
    assert!(call("unavailable_entity_ids", json!({"ids":vec![id;501]})).is_err());
    let hidden = call("read_project", project.clone())?;
    assert_eq!(
        hidden["total"].as_i64(),
        before["total"].as_i64().map(|n| n - 1)
    );
    let bootstrap = call("get_bootstrap", json!({"counts":true}))?;
    assert_eq!(bootstrap["projects"][0]["item_count"], hidden["total"]);
    assert!(bootstrap["focus"].is_null());
    for actor in ["user", "assistant"] {
        for (action, args) in [("read_project", &project), ("get_connections", &note)] {
            let graph = app.call(action, args.clone(), actor)?;
            assert!(items(&graph).iter().all(|item| item["id"] != *id));
            assert!(graph["links"]
                .as_array()
                .unwrap()
                .iter()
                .all(|edge| edge["from_id"] != *id && edge["to_id"] != *id));
        }
    }
    for action in [
        "trash_entity",
        "restore_entity",
        "purge_entity",
        "entity_deletion_info",
        "list_trashed_entities",
        "unavailable_entity_ids",
    ] {
        assert!(app
            .call(
                action,
                json!({"id":id,"revision":2,"ids":[id],"operation_id":"bad"}),
                "assistant"
            )
            .unwrap_err()
            .to_string()
            .contains("not available"));
    }
    assert_eq!(call("read_document", doc.clone())?, draft);
    let restored = call("restore_entity", trashed.clone())?;
    assert_eq!(restored, json!({"id":id,"revision":3}));
    assert_eq!(
        call("unavailable_entity_ids", json!({"ids":[id]}))?,
        json!([])
    );
    assert_eq!(call("get_entity_context", json!({"id":id}))?["total"], 3);
    let graph = call("read_project", project.clone())?;
    let item = items(&graph).iter().find(|v| v["id"] == *id).unwrap();
    assert_eq!(item["label"], "Research");
    assert_eq!(item["pinned"], true);
    assert_eq!(item["x"], 31.);
    assert_eq!(graph["links"], before["links"]);
    let restored_tags = call("list_entity_tags", note.clone())?;
    assert_eq!(restored_tags[0]["manual"], true);
    assert_eq!(restored_tags[0]["automatic"], true);
    let again = call("trash_entity", restored)?;
    assert!(call("purge_entity", trashed).is_err());
    call("purge_entity", again)?;
    assert_eq!(call("read_document", doc.clone())?, draft);
    call("save_document", body(2, " reported revenue"))?;
    let edited = call("read_document", doc)?;
    assert_eq!(
        edited["content"]["content"][0]["content"][0]["attrs"]["label"],
        "Acme Corp"
    );
    let replacement = ticker(&app, "XNAS")?;
    assert_ne!(replacement["id"], *id);
    let new_tags = call("list_entity_tags", note)?;
    assert_eq!(new_tags[0]["automatic"], true);
    assert_eq!(new_tags[0]["manual"], false);
    assert_eq!(
        call(
            "get_entity_context",
            json!({"id":replacement["id"],"kind":"document"})
        )?["total"],
        0
    );
    assert_eq!(
        call(
            "unavailable_entity_ids",
            json!({"ids":[id,replacement["id"]]})
        )?,
        json!([id])
    );
    let check = rusqlite::Connection::open(dir.path().join("tauris.db"))?;
    assert!(!check.prepare("PRAGMA foreign_key_check")?.exists([])?);
    for sql in [
        "SELECT 1 FROM item_links WHERE from_id=?1 OR to_id=?1",
        "SELECT 1 FROM entity_mentions WHERE entity_id=?1",
        "SELECT 1 FROM project_items WHERE item_id=?1",
        "SELECT 1 FROM entity_tags WHERE entity_id=?1",
        "SELECT 1 FROM entity_aliases WHERE entity_id=?1",
    ] {
        assert!(!check.prepare(sql)?.exists([id.as_str().unwrap()])?);
    }
    Ok(())
}

#[test]
fn suppressed_markers_survive_purge_reopen_and_mcp_writes_until_explicit_recreation() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let words = "Watch @FedRate, $XNAS:ACME, $ACME and @{ACME Corp}.";
    let note = |title: &str| json!({"project_id":"personal","title":title,"summary":words,"operation_id":title});
    {
        let app = Store::open(dir.path())?;
        let call = |action: &str, a: Value| app.call(action, a, "user");
        call("set_preferences", json!({"assistant":true}))?;
        let t = ticker(&app, "XNAS")?;
        let mut n = call("save_research_note", note("First"))?;
        let topic = call("search_entities", json!({"query":"@FedRate"}))?[0].clone();
        assert_eq!(topic["inferred"], true);
        let deleted = [call("trash_entity", t)?, call("trash_entity", topic)?];
        assert_eq!(
            call("list_trashed_entities", json!({"limit":1,"offset":1}))?
                .as_array()
                .unwrap()
                .len(),
            1
        );
        n["body"] = json!(format!("{words} Revised."));
        call("save_research_note", n)?;
        app.call("save_research_note", note("Second"), "assistant")?;
        assert_eq!(call("search_entities", json!({}))?, json!([]));
        for value in deleted {
            call("purge_entity", value)?;
        }
    }
    let app = Store::open(dir.path())?;
    let call = |action: &str, a: Value| app.call(action, a, "user");
    assert_eq!(call("list_trashed_entities", json!({}))?, json!([]));
    let third = app.call("save_research_note", note("Third"), "assistant")?;
    for attempt in [
        json!({"kind":"ticker","symbol":"ACME","name":"New","operation_id":"stock"}),
        json!({"kind":"topic","name":"Another","aliases":["fedRate"],"operation_id":"alias"}),
    ] {
        assert!(app.call("create_entity", attempt, "assistant").is_err());
    }
    let task = call(
        "create_deadline",
        json!({"title":words,"due_local":"2099-02-01","timezone":"UTC"}),
    )?;
    call(
        "save_document",
        json!({"document_id":task["id"],"revision":1,
        "content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"line"},"content":[{"type":"text","text":words}]}]}}),
    )?;
    assert_eq!(call("search_entities", json!({}))?, json!([]));
    let check = json!({"kind":"note","id":third["id"]});
    assert_eq!(call("list_entity_tags", check.clone())?, json!([]));
    let topic = call(
        "create_entity",
        json!({"kind":"macro_indicator","name":"Federal rate","aliases":["FedRate"]}),
    )?;
    assert_eq!(call("list_entity_tags", check)?[0]["id"], topic["id"]);
    assert_eq!(
        call("get_entity_context", json!({"id":topic["id"]}))?["total"],
        5
    );
    Ok(())
}
