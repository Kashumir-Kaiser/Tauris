use anyhow::Result;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{fs, path::Path};
use tauris::Store;

fn deadline(store: &Store) -> Result<Value> {
    store.call(
        "create_deadline",
        json!({"title":"Report", "due_local":"2099-11-20"}),
        "user",
    )
}

#[test]
fn sheet_revisions_links_search_and_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let task = deadline(&store)?;
    let first = store.call("create_sheet", json!({"title":"Forecast"}), "user")?;
    assert_eq!(first["revision"], 1);
    assert_eq!(first["cells"], json!({}));
    assert_eq!(first["widths"], json!({}));
    assert!(first["deadline_id"].is_null());

    let id = &first["id"];
    let args = json!({
        "id":id,"revision":1,"title":"  Calculations  ","deadline_id":task["id"],
        "cells":{
            "A1":{"raw":"-0.5","format":"percent","italic":true},
            "AA2":{"raw":"=A1*2","format":"accounting","bold":true},
            "CV10000":{"raw":"資料".repeat(2048)}
        },
        "widths":{"0":56,"99":480}
    });
    let meta = store.call("save_sheet", args.clone(), "user")?;
    assert_eq!(meta["title"], "Calculations");
    assert_eq!(meta["revision"], 2);
    assert_eq!(meta["deadline_title"], "Report");
    assert!(meta.get("cells").is_none() && meta.get("widths").is_none());
    assert!(store
        .call("save_sheet", args.clone(), "user")
        .unwrap_err()
        .to_string()
        .contains("conflict"));
    assert!(store
        .call("delete_sheet", json!({"id":id,"revision":1}), "user")
        .is_err());
    drop(store);

    let store = Store::open(dir.path())?;
    let saved = store.call("get_sheet", json!({"id":id}), "user")?;
    assert_eq!(saved["cells"], args["cells"]);
    assert_eq!(saved["widths"], args["widths"]);
    let linked = store.call("list_sheets", json!({"deadline_id":task["id"]}), "user")?;
    assert_eq!(linked, json!([meta]));
    let hits = store.call("search_workspace", json!({"query":"calcULations"}), "user")?;
    assert_eq!(
        hits,
        json!([{"kind":"Sheet","sheet_id":id,"deadline_id":task["id"],"title":"Calculations","snippet":"Report"}])
    );

    assert!(store.call("list_sheets", json!({}), "assistant").is_err());
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    for method in [
        "get_sheet",
        "save_sheet",
        "delete_sheet",
        "cache_sheet_values",
        "list_sheet_suggestions",
        "review_sheet_suggestion",
        "read_file",
    ] {
        let error = store
            .call(
                method,
                json!({"id":id,"operation_id":"attempt"}),
                "assistant",
            )
            .unwrap_err();
        assert!(error.to_string().contains("Tool not available"));
    }
    assert_eq!(
        store.call(
            "search_workspace",
            json!({"query":"calculations"}),
            "assistant"
        )?,
        hits
    );
    assert_eq!(
        store.call(
            "list_sheets",
            json!({"deadline_id":task["id"]}),
            "assistant"
        )?,
        linked
    );
    let trail = store.call(
        "get_research_trail",
        json!({"deadline_id":task["id"]}),
        "assistant",
    )?;
    assert!(trail["activity"].to_string().contains("save_sheet"));

    let mut update = saved;
    update["deadline_id"] = Value::Null;
    let detached = store.call("save_sheet", update, "user")?;
    assert!(detached["deadline_title"].is_null());
    assert_eq!(
        store.call("list_sheets", json!({"deadline_id":task["id"]}), "user")?,
        json!([])
    );
    assert_eq!(
        store.call("delete_sheet", json!({"id":id,"revision":3}), "user")?,
        json!({})
    );
    assert!(store.call("get_sheet", json!({"id":id}), "user").is_err());
    Ok(())
}

#[test]
fn invalid_data_cannot_replace_saved_work() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let sheet = store.call(
        "create_sheet",
        json!({"title":"Test","cells":{"A1":{"raw":"Keep me"}}}),
        "user",
    )?;
    for invalid in [
        json!({"deadline_id":123}),
        json!({"deadline_id":"missing"}),
        json!({"title":" "}),
        json!({"cells":null}),
        json!({"widths":null}),
        json!({"widths":{"-1":65}}),
        json!({"widths":{"100":120}}),
        json!({"widths":{"01":120}}),
        json!({"widths":{"42":481}}),
        json!({"widths":{"42":55}}),
        json!({"widths":{"0":"120"}}),
        json!({"cells":{"A1":{"raw":42}}}),
        json!({"cells":{"A1":{"format":"date"}}}),
        json!({"cells":{"A1":{"raw":"1","format":"unsupported"}}}),
        json!({"cells":{"A1":{"raw":"1","bold":"true"}}}),
        json!({"cells":{"A1":{"raw":"1","style":{}}}}),
        json!({"cells":{"A1":{"raw":"x".repeat(4097)}}}),
    ] {
        let mut args = sheet.clone();
        for (k, v) in invalid.as_object().unwrap() {
            args[k] = v.clone();
        }
        assert!(
            store.call("save_sheet", args, "user").is_err(),
            "accepted {invalid}"
        );
    }
    for invalid in [
        "", "1", "A", "A0", "A10001", "CW1", "DA1", "a1", "A+1", "A01", "Ä1", "A-1", "A1:Z99",
        "A1.0", "AAA1",
    ] {
        let mut update = sheet.clone();
        update["cells"][invalid] = json!({"raw":"1"});
        assert!(
            store.call("save_sheet", update, "user").is_err(),
            "accepted {invalid}"
        );
    }
    for key in ["revision", "cells", "widths", "deadline_id"] {
        let mut incomplete = sheet.clone();
        incomplete.as_object_mut().unwrap().remove(key);
        assert!(
            store.call("save_sheet", incomplete, "user").is_err(),
            "missing {key}"
        );
    }
    let mut oversized = sheet.clone();
    for row in 1..=1024 {
        oversized["cells"][format!("A{row}")] = json!({"raw":"x".repeat(4096)});
    }
    assert!(store
        .call("save_sheet", oversized, "user")
        .unwrap_err()
        .to_string()
        .contains("4 MB"));
    let mut dense = sheet.clone();
    for column in ['A', 'B', 'C', 'D', 'E'] {
        for row in 1..=10_000 {
            dense["cells"][format!("{column}{row}")] = json!({"raw":"1"});
        }
    }
    dense["cells"]["F1"] = json!({"raw":"1"});
    assert!(store
        .call("save_sheet", dense, "user")
        .unwrap_err()
        .to_string()
        .contains("50,000"));
    assert_eq!(
        store.call("get_sheet", json!({"id":sheet["id"]}), "user")?,
        sheet
    );
    Ok(())
}

#[test]
fn purging_a_deadline_detaches_its_sheet() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let task = deadline(&store)?;
    let sheet = store.call(
        "create_sheet",
        json!({"title":"Ledger","deadline_id":task["id"],"cells":{"A1":{"raw":"99"}}}),
        "user",
    )?;
    store.call(
        "update_deadline",
        json!({"id":task["id"],"revision":task["revision"],"status":"trashed"}),
        "user",
    )?;
    drop(store);
    Connection::open(dir.path().join("tauris.db"))?.execute_batch(
        "UPDATE deadlines SET trashed_at=1; DELETE FROM settings WHERE key='last_maintenance';",
    )?;
    let store = Store::open(dir.path())?;
    store.run_maintenance()?;
    assert!(store
        .call("get_deadline", json!({"id":task["id"]}), "user")
        .is_err());
    let saved = store.call("get_sheet", json!({"id":sheet["id"]}), "user")?;
    assert!(saved["deadline_id"].is_null());
    assert!(saved["deadline_title"].is_null());
    assert_eq!(saved["cells"], sheet["cells"]);
    Ok(())
}

#[test]
fn sheet_only_workspace_gets_a_daily_backup() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let sheet = store.call("create_sheet", json!({"title":"Notes"}), "user")?;
    store.run_maintenance()?;
    let backups = store.call("list_backups", json!({}), "user")?;
    assert!(backups[0].as_str().unwrap().ends_with("-auto"));
    store.call(
        "delete_sheet",
        json!({"id":sheet["id"],"revision":1}),
        "user",
    )?;
    store.call("restore_backup", json!({"name":backups[0]}), "user")?;
    assert_eq!(
        store.call("get_sheet", json!({"id":sheet["id"]}), "user")?,
        sheet
    );
    Ok(())
}

fn version(path: &Path) -> Result<i64> {
    Ok(
        Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?.query_row(
            "PRAGMA user_version",
            [],
            |r| r.get(0),
        )?,
    )
}

#[test]
fn upgrades_v1_on_open_and_can_restore_it_without_mutating_the_snapshot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("tauris.db");
    Connection::open(&db)?.execute_batch(include_str!("fixtures/workspace-v1.sql"))?;
    let store = Store::open(dir.path())?;
    let task = store.call("get_deadline", json!({"id":"report"}), "user")?;
    assert_eq!(task["word_target"], 2500);
    assert_eq!(task["document_id"], "report");
    assert_eq!(version(&db)?, 4);
    let snapshots = store.call("list_backups", json!({}), "user")?;
    let original = snapshots
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .find(|n| n.ends_with("-before-upgrade"))
        .unwrap();
    let old_db = dir.path().join("backups").join(original).join("tauris.db");
    assert_eq!(version(&old_db)?, 1);
    let before = fs::read(&old_db)?;
    let sheet = store.call(
        "create_sheet",
        json!({"title":"New","deadline_id":task["id"]}),
        "user",
    )?;
    let safety = store.call("restore_backup", json!({"name":original}), "user")?;
    assert_eq!(fs::read(&old_db)?, before);
    assert_eq!(version(&db)?, 4);
    assert_eq!(store.call("list_sheets", json!({}), "user")?, json!([]));
    assert_eq!(
        store.call("get_deadline", json!({"id":task["id"]}), "user")?,
        task
    );
    verify_upgraded_draft(&store)?;
    store.call("create_sheet", json!({"title":"After restore"}), "user")?;
    store.call(
        "restore_backup",
        json!({"name":safety["previous"]["name"]}),
        "user",
    )?;
    assert_eq!(
        store.call("get_sheet", json!({"id":sheet["id"]}), "user")?,
        sheet
    );
    Ok(())
}

fn verify_upgraded_draft(store: &Store) -> Result<()> {
    let args = json!({"document_id":"report"});
    let current = store.call("read_document", args.clone(), "user")?;
    assert_eq!(current["title"], "Report");
    assert_eq!(current["word_target"], 2500);
    assert_eq!(current["revision"], 2);
    assert_eq!(
        current["content"]["content"][0]["content"][0]["text"],
        "Orchid"
    );
    let earlier = store.call(
        "read_document",
        json!({"deadline_id":"report","revision":1}),
        "user",
    )?;
    assert_eq!(earlier["word_count"], 0);
    let notes = store.call(
        "list_notes",
        json!({"project_id":"personal","query":"Botany"}),
        "user",
    )?;
    assert_eq!(notes[0]["document_id"], "report");
    assert_eq!(notes[0]["quote"], "Updated");
    let original = store.call("get_evidence", json!({"evidence_id":"original"}), "user")?;
    assert_eq!(original["quote"], "First");
    assert_eq!(original["backlinks"][0]["document_id"], "report");
    let pending = store.call("list_suggestions", args, "user")?;
    assert_eq!(pending[0]["id"], "edit");
    let updated = store.call(
        "review_suggestion",
        json!({"id":"edit","document_id":"report","accept":true}),
        "user",
    )?;
    assert_eq!(updated["revision"], 3);
    Ok(())
}

#[test]
fn upgrades_v2_with_saved_formula_results_and_intact_document_history() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("tauris.db");
    {
        let connection = Connection::open(&db)?;
        connection.execute_batch(include_str!("fixtures/workspace-v1.sql"))?;
        connection.execute_batch(include_str!("fixtures/workspace-v2.sql"))?;
    }
    let store = Store::open(dir.path())?;
    assert_eq!(version(&db)?, 4);
    verify_upgraded_draft(&store)?;
    let sheet = store.call("read_sheet", json!({"id":"budget"}), "user")?;
    assert_eq!(sheet["cells"]["B2"]["value"], 63);
    assert_eq!(sheet["cells"]["B2"]["raw"], "=7*9");
    assert!(!Connection::open(db)?
        .prepare("PRAGMA foreign_key_check")?
        .exists([])?);
    Ok(())
}

#[test]
fn desktop_exports_are_binary_safe_and_extension_preserving() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    for ext in [
        "pdf", "docx", "xlsx", "csv", "tsv", "txt", "html", "json", "md",
    ] {
        let bytes = if ext == "txt" {
            &[][..]
        } else {
            &b"\0\x80\xfe\xff\x01"[..]
        };
        let file = store.call(
            "save_file",
            json!({"name":format!("{}.{}", "漢".repeat(100), ext),"data":STANDARD.encode(bytes)}),
            "user",
        )?;
        let path = Path::new(file["path"].as_str().unwrap());
        assert_eq!(path.parent().unwrap(), dir.path().join("exports"));
        assert_eq!(path.extension().unwrap(), ext);
        assert_eq!(fs::read(path)?, bytes);
    }
    assert!(store
        .call(
            "save_file",
            json!({"name":"../outside.xlsx","data":"YQ=="}),
            "user"
        )
        .is_err());
    assert!(store
        .call(
            "save_file",
            json!({"name":"test.xlsx","data":"invalid!"}),
            "user"
        )
        .is_err());
    Ok(())
}

#[test]
fn assistant_retries_do_not_duplicate_sheets_or_leak_stale_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let task = deadline(&store)?;
    let mut create = json!({"operation_id":"make","title":"Budget","cells":{
        "A1":{"raw":"2"},"B1":{"raw":"=A1*2","format":"currency"},
        "B2":{"raw":"FALSE"},"B3":{"raw":"=A1-A1"},"C2":{"raw":"Memo"}
    }});
    assert!(store
        .call("create_sheet", create.clone(), "assistant")
        .is_err());
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    let mut events = store.subscribe();
    let mut sheet = store.call("create_sheet", create.clone(), "assistant")?;
    let id = sheet["id"].clone();
    let created = events.try_recv()?;
    assert_eq!(created["sheet_id"], id);
    assert_eq!(created["actor"], "assistant");
    assert_eq!(
        store.call("create_sheet", create.clone(), "assistant")?,
        sheet
    );
    create["operation_id"] = json!("new-id");
    create["title"] = json!("  BUDGET ");
    assert_eq!(
        store.call("create_sheet", create.clone(), "assistant")?,
        sheet
    );
    create["operation_id"] = json!("different");
    create["cells"]["A1"]["raw"] = json!("3");
    assert!(store
        .call("create_sheet", create.clone(), "assistant")
        .is_err());
    assert!(events.try_recv().is_err());
    create["deadline_id"] = task["id"].clone();
    let linked = store.call("create_sheet", create.clone(), "assistant")?;
    assert_ne!(linked["id"], id);
    assert_eq!(events.try_recv()?["sheet_id"], linked["id"]);
    let unsolved = store.call("read_sheet", json!({"id":id}), "assistant")?;
    assert_eq!(unsolved["values_available"], false);
    assert!(unsolved["cells"]["A1"].get("value").is_none());
    for bad in [json!({"A1":null}), json!({"D3":0}), json!({"A1":[3]})] {
        assert!(store
            .call(
                "cache_sheet_values",
                json!({"id":id,"revision":1,"values":bad}),
                "user"
            )
            .is_err());
    }
    let counter = store.call("get_changes", json!({}), "user")?;
    let cache = json!({"id":id,"revision":1,"values":{"B1":4,"B2":false,"B3":0,"C2":"Memo"}});
    store.call("cache_sheet_values", cache.clone(), "user")?;
    assert!(events.try_recv().is_err());
    assert_eq!(store.call("get_changes", json!({}), "user")?, counter);
    let got = store.call("read_sheet", json!({"id":id,"range":"A1:B3"}), "assistant")?;
    assert_eq!(got["revision"], 1);
    assert_eq!(got["values_available"], true);
    assert_eq!(
        got["cells"],
        json!({
            "A1":{"raw":"2"},"B1":{"raw":"=A1*2","format":"currency","value":4},
            "B2":{"raw":"FALSE","value":false},"B3":{"raw":"=A1-A1","value":0}
        })
    );
    assert_eq!(
        store.call("read_sheet", json!({"id":id,"range":"C2"}), "assistant")?["cells"],
        json!({"C2":{"raw":"Memo","value":"Memo"}})
    );
    for bad in ["A0", "A1:C0", "B2:A1", "A1:C2:Z9", "A1:CW1", "a1", "A1:"] {
        assert!(store
            .call("read_sheet", json!({"id":id,"range":bad}), "assistant")
            .is_err());
    }
    sheet["cells"]["A1"]["raw"] = json!("5");
    let saved = store.call("save_sheet", sheet.clone(), "user")?;
    assert_eq!(events.try_recv()?["sheet_id"], id);
    assert!(store.call("cache_sheet_values", cache, "user").is_err());
    let got = store.call("read_sheet", json!({"id":id}), "assistant")?;
    assert_eq!(got["values_available"], false);
    assert!(got["cells"]["B1"].get("value").is_none());
    sheet["revision"] = saved["revision"].clone();
    sheet["values"] = json!({"B1":10});
    store.call("save_sheet", sheet, "user")?;
    assert_eq!(
        store.call("read_sheet", json!({"id":id}), "assistant")?["cells"]["B1"]["value"],
        10
    );
    store.call("set_preferences", json!({"assistant":false}), "user")?;
    assert!(store
        .call("read_sheet", json!({"id":id}), "assistant")
        .is_err());
    Ok(())
}

#[test]
fn proposal_review_preserves_concurrent_edits_and_rejects_overlapping_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    let mut sheet = store.call(
        "create_sheet",
        json!({
            "title":"Quarterly","cells":{"A1":{"raw":"2","bold":true},"B2":{"raw":"remove"}},
            "values":{"A1":2,"B2":"remove"}
        }),
        "user",
    )?;
    let id = sheet["id"].clone();
    let mut events = store.subscribe();
    let mut request = json!({"operation_id":"a","id":id,"revision":1,"changes":{"A1":"3","B2":"","B3":"=A1*2"},"reason":"Correct total"});
    let first = store.call("propose_sheet_edit", request.clone(), "assistant")?;
    let event = events.try_recv()?;
    assert_eq!(event["action"], "propose_sheet_edit");
    assert_eq!(event["sheet_id"], id);
    request["operation_id"] = json!("b");
    request["reason"] = json!("updated reason");
    assert_eq!(
        store.call("propose_sheet_edit", request.clone(), "assistant")?,
        first
    );
    assert!(events.try_recv().is_err());
    let conflict = store.call(
        "propose_sheet_edit",
        json!({"operation_id":"c","id":id,"revision":1,"changes":{"A1":"6","D4":"4"}}),
        "assistant",
    )?;
    assert_eq!(store.call("get_sheet", json!({"id":id}), "user")?, sheet);
    assert_eq!(
        store.call("read_sheet", json!({"id":id}), "assistant")?["cells"]["A1"]["value"],
        2
    );
    assert_eq!(
        store
            .call("list_sheet_suggestions", json!({"id":id}), "user")?
            .as_array()
            .unwrap()
            .len(),
        2
    );
    sheet["cells"]["C1"] = json!({"raw":"My own edit","italic":true});
    sheet["title"] = json!("Renamed by owner");
    store.call("save_sheet", sheet, "user")?;
    request["operation_id"] = json!("stale");
    assert!(store
        .call("propose_sheet_edit", request, "assistant")
        .is_err());
    let mut review = json!({"id":id,"suggestion_id":first["id"],"revision":1,"accept":true,
        "values":{"A1":3,"B3":6,"C1":"My own edit"}});
    assert!(store
        .call("review_sheet_suggestion", review.clone(), "user")
        .is_err());
    review["revision"] = json!(2);
    let mut events = store.subscribe();
    let accepted = store.call("review_sheet_suggestion", review, "user")?;
    assert_eq!(events.try_recv()?["sheet_id"], id);
    assert_eq!(accepted["revision"], 3);
    assert_eq!(accepted["title"], "Renamed by owner");
    assert_eq!(
        accepted["cells"],
        json!({
            "A1":{"raw":"3","bold":true},"B3":{"raw":"=A1*2"},"C1":{"raw":"My own edit","italic":true}
        })
    );
    assert_eq!(
        store.call("read_sheet", json!({"id":id}), "assistant")?["cells"]["B3"]["value"],
        6
    );
    let mut bad = json!({"id":id,"suggestion_id":conflict["id"],"revision":3,"accept":true});
    let err = store
        .call("review_sheet_suggestion", bad.clone(), "user")
        .unwrap_err();
    assert!(err.to_string().contains("conflict at A1"));
    assert_eq!(store.call("get_sheet", json!({"id":id}), "user")?, accepted);
    assert_eq!(
        store.call("list_sheet_suggestions", json!({"id":id}), "user")?,
        json!([
            {"id":conflict["id"],"revision":1,"changes":{"A1":"6","D4":"4"},"reason":""}
        ])
    );
    bad["accept"] = json!(false);
    assert_eq!(
        store.call("review_sheet_suggestion", bad, "user")?,
        accepted
    );
    assert_eq!(
        store.call("list_sheet_suggestions", json!({"id":id}), "user")?,
        json!([])
    );
    let mut dense = json!({});
    for row in 1..=501 {
        dense[format!("A{row}")] = json!("1");
    }
    for invalid in [
        dense,
        json!({}),
        json!({"CW1":"42"}),
        json!({"A1":42}),
        json!({"B2":null}),
        json!({"B3":"!".repeat(4097)}),
    ] {
        assert!(store
            .call(
                "propose_sheet_edit",
                json!({"operation_id":"bad","id":id,"revision":3,"changes":invalid}),
                "assistant"
            )
            .is_err());
    }
    Ok(())
}

#[test]
fn pictures_survive_pruning_in_sheets_and_in_older_doc_revisions() -> Result<()> {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let task = deadline(&store)?;
    let picture = store.call(
        "load_file",
        json!({
            "name":"chart.png", "data": STANDARD.encode(include_bytes!("../icons/icon.png"))
        }),
        "user",
    )?;
    let doc_picture = store.call("load_file",json!({
        "name":"dot.png", "data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
    }),"user")?;
    let unused = store.call(
        "load_file",
        json!({
            "name":"wrong.png", "data":STANDARD.encode("not an image")
        }),
        "user",
    )?;
    for bad in [
        unused.clone(),
        json!({"id":"a".repeat(64),"name":"missing.png"}),
        json!({"id":picture["id"],"name":"../file.png"}),
    ] {
        assert!(store
            .call(
                "create_sheet",
                json!({"title":"Invalid","cells":{"A1":{"raw":"","image":bad}}}),
                "user"
            )
            .is_err());
    }
    let mut create = json!({"title":"Photos","cells":{"A1":{"raw":"","image":picture}}});
    store.call("create_sheet", create.clone(), "user")?;
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    create["operation_id"] = json!("inject");
    assert!(store.call("create_sheet", create, "assistant").is_err());
    store.call("save_document",json!({
        "deadline_id":task["id"],"revision":1,
        "content":{"type":"doc","content":[{"type":"figure","attrs":{
            "id":"first","kind":"image","title":"Study","image":doc_picture,"data":[],"formulas":[]
        }}]}
    }),"user")?;
    store.call(
        "save_document",
        json!({
            "deadline_id":task["id"],"revision":2,
            "content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"later"}}]}
        }),
        "user",
    )?;
    let then = SystemTime::now() - Duration::from_secs(35 * 86400);
    for file in [&picture, &doc_picture, &unused] {
        let path = dir
            .path()
            .join("attachments")
            .join(file["id"].as_str().unwrap());
        fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(then)?;
    }
    store.run_maintenance()?;
    for file in [&picture, &doc_picture] {
        store.call("read_file", json!({"id":file["id"]}), "user")?;
    }
    assert!(store
        .call("read_file", json!({"id":unused["id"]}), "user")
        .is_err());
    let old = store.call(
        "read_document",
        json!({"deadline_id":task["id"],"revision":2}),
        "user",
    )?;
    assert_eq!(old["content"]["content"][0]["attrs"]["image"], doc_picture);
    Ok(())
}

#[test]
fn concurrent_assistant_retries_and_user_edits_commit_once() -> Result<()> {
    use std::{sync::Barrier, thread};
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    let mut events = store.subscribe();
    let barrier = Barrier::new(3);
    let create = |operation_id: &str| {
        barrier.wait();
        store.call(
            "create_sheet",
            json!({"operation_id":operation_id,"title":"Costs","cells":{}}),
            "assistant",
        )
    };
    let mut sheet = thread::scope(|s| -> Result<Value> {
        let first = s.spawn(|| create("first"));
        let second = s.spawn(|| create("second"));
        barrier.wait();
        let sheet = first.join().unwrap()?;
        assert_eq!(sheet, second.join().unwrap()?);
        Ok(sheet)
    })?;
    assert_eq!(events.try_recv()?["sheet_id"], sheet["id"]);
    assert!(events.try_recv().is_err());
    let id = sheet["id"].clone();
    sheet["cells"]["A1"] = json!({"raw":"Rent"});
    let propose = |revision: i64| {
        store.call(
            "propose_sheet_edit",
            json!({
                "operation_id":"cost","id":id,"revision":revision,"changes":{"B1":"120"}
            }),
            "assistant",
        )
    };
    let pending = thread::scope(|s| -> Result<Value> {
        let human = s.spawn(|| {
            barrier.wait();
            store.call("save_sheet", sheet, "user")
        });
        let assistant = s.spawn(|| {
            barrier.wait();
            propose(1)
        });
        barrier.wait();
        let saved = human.join().unwrap()?;
        assert_eq!(saved["revision"], 2);
        match assistant.join().unwrap() {
            Ok(pending) => Ok(pending),
            Err(conflict) => {
                assert!(conflict.to_string().contains("Revision conflict"));
                propose(2)
            }
        }
    })?;
    let reviewed = store.call(
        "review_sheet_suggestion",
        json!({
            "id":id,"revision":2,"suggestion_id":pending["id"],"accept":true
        }),
        "user",
    )?;
    assert_eq!(
        reviewed["cells"],
        json!({"A1":{"raw":"Rent"},"B1":{"raw":"120"}})
    );
    assert_eq!(reviewed["revision"], 3);
    assert_eq!(
        store.call("list_sheet_suggestions", json!({"id":id}), "user")?,
        json!([])
    );
    Ok(())
}
