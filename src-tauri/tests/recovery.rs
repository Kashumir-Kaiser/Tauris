use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;

fn protect(store: &Store) -> Result<Value> {
    store.call("protect_now", json!({}), "user")
}

#[test]
fn preview_and_recover_content_without_rewinding_other_work() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let user = |a: &str, v: Value| store.call(a, v, "user");
    let doc = user(
        "create_document",
        json!({"title":"Q4","project_id":"personal"}),
    )?;
    let note = user(
        "save_research_note",
        json!({"title":"Quarterly","document_id":doc["id"],"body":"$AAPL grew 7%"}),
    )?;
    let sheet = user(
        "create_sheet",
        json!({"title":"Valuation","cells":{"A1":{"raw":"=18*4"}}}),
    )?;
    user(
        "save_document",
        json!({"document_id":doc["id"],"revision":1,"order":["one"],"blocks":[{"type":"paragraph","attrs":{"id":"one"},"content":[{"type":"text","text":"First draft"}]}]}),
    )?;
    let status = protect(&store)?;
    assert_eq!(status["pending"], 0);
    let target = json!({"branch":status["branch"],"sequence":status["sequence"]});
    let mut modified = sheet.clone();
    modified["cells"]["A1"]["raw"] = json!("2");
    user("save_sheet", modified)?;
    user(
        "save_research_note",
        json!({"id":note["id"],"title":"Changed","body":"Later","revision":1}),
    )?;
    user(
        "save_document",
        json!({"document_id":doc["id"],"revision":2,"order":["one"],"blocks":[{"type":"paragraph","attrs":{"id":"one"},"content":[{"type":"text","text":"Later"}]}]}),
    )?;
    let other = user("create_sheet", json!({"title":"Untouched"}))?;
    let v = user("preview_point", target.clone())?;
    assert_eq!(v["counts"]["sheets"], 1);
    assert_eq!(v["items"].as_array().unwrap().len(), 3);
    for item in v["items"].as_array().unwrap() {
        let mut arg = target.clone();
        for key in ["id", "kind", "current_revision"] {
            arg[key] = item[key].clone();
        }
        let restored = user("restore_item", arg.clone())?;
        assert!(
            restored["revision"].as_i64().unwrap() > item["current_revision"].as_i64().unwrap()
        );
        assert!(user("restore_item", arg).is_err());
    }
    assert_eq!(
        user("get_sheet", json!({"id":sheet["id"]}))?["cells"]["A1"]["raw"],
        "=18*4"
    );
    assert_eq!(
        user("get_sheet", json!({"id":other["id"]}))?["title"],
        "Untouched"
    );
    assert_eq!(
        user("list_notes", json!({"document_id":doc["id"]}))?[0]["body"],
        "$AAPL grew 7%"
    );
    assert_eq!(
        user("read_document", json!({"document_id":doc["id"]}))?["content"]["content"][0]
            ["content"][0]["text"],
        "First draft"
    );
    Ok(())
}

#[test]
fn restore_forks_history_and_rejects_outdated_clients() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Store::open(dir.path())?;
    let user = |a: &str, v: Value| app.call(a, v, "user");
    user("set_preferences", json!({"assistant":true}))?;
    let before = user("get_bootstrap", json!({}))?;
    let request =
        json!({"title":"PITR","due_local":"2044-05-01","operation_id":"one","group_id":"batch"});
    let deadline = app.call("create_deadline", request.clone(), "assistant")?;
    let s = protect(&app)?;
    let target = json!({"sequence":s["sequence"],"branch":s["branch"]});
    let next = json!({"id":deadline["id"],"revision":1,"title":"Newer","operation_id":"two","group_id":"batch"});
    app.call("update_deadline", next, "assistant")?;
    let ops = app.call(
        "get_operation_status",
        json!({"group_id":"batch"}),
        "assistant",
    )?;
    assert_eq!(ops["operations"].as_array().unwrap().len(), 2);
    assert_eq!(ops["operations"][0]["sequence"], s["sequence"]);
    let v = user("restore_point", target)?;
    assert!(v["previous"]["name"].is_string());
    assert!(app.call("get_context", json!({}), "assistant").is_err());
    let after = user("get_bootstrap", json!({}))?;
    assert_ne!(before["workspace_epoch"], after["workspace_epoch"]);
    assert!(user(
        "create_sheet",
        json!({"title":"Stale","workspace_epoch":before["workspace_epoch"]})
    )
    .is_err());
    assert_eq!(
        user("get_deadline", json!({"id":deadline["id"]}))?["title"],
        "PITR"
    );
    user("set_preferences", json!({"assistant":true}))?;
    assert_eq!(app.call("create_deadline", request, "assistant")?, deadline);
    assert_ne!(s["branch"], protect(&app)?["branch"]);
    assert_eq!(
        user("list_deadlines", json!({}))?.as_array().unwrap().len(),
        1
    );
    Ok(())
}

#[test]
fn independent_history_recovers_a_corrupt_database_and_retains_original() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let status = {
        let db = Store::open(dir.path())?;
        db.call("create_sheet", json!({"title":"A saved model"}), "user")?;
        protect(&db)?
    };
    let damaged = b"damaged SQLite header";
    std::fs::write(dir.path().join("tauris.db"), damaged)?;
    let app = Store::open_for_host(dir.path())?;
    assert!(app.in_recovery());
    assert!(app
        .call("create_sheet", json!({"title":"Bad"}), "user")
        .is_err());
    assert!(app
        .call("emergency_status", json!({}), "assistant")
        .is_err());
    let recovered = app.call(
        "emergency_restore",
        json!({"branch":status["branch"],"sequence":status["sequence"],"confirmed":true}),
        "user",
    )?;
    assert_eq!(
        std::fs::read(
            std::path::Path::new(recovered["preserved"].as_str().unwrap()).join("tauris.db")
        )?,
        damaged
    );
    drop(app);
    let db = Store::open(dir.path())?;
    assert_eq!(
        db.call("list_sheets", json!({}), "user")?[0]["title"],
        "A saved model"
    );
    Ok(())
}

#[test]
fn unexpected_exit_leaves_a_durable_receipt_and_recoverable_history() -> Result<()> {
    const KEY: &str = "TAURIS_TEST_CHILD_WORKSPACE";
    if let Some(root) = std::env::var_os(KEY) {
        let app = Store::open(std::path::Path::new(&root))?;
        app.call("set_preferences", json!({"assistant":true}), "user")?;
        app.call(
            "create_sheet",
            json!({"title":"Committed","cells":{},"operation_id":"power-loss"}),
            "assistant",
        )?;
        // Exit without dropping the DB connection, flushing history or replying.
        std::process::exit(0);
    }
    let dir = tempfile::tempdir()?;
    let run = std::process::Command::new(std::env::current_exe()?)
        .arg("--exact")
        .arg("unexpected_exit_leaves_a_durable_receipt_and_recoverable_history")
        .env(KEY, dir.path())
        .status()?;
    assert!(run.success());
    let app = Store::open(dir.path())?;
    let args = json!({"title":"Committed","cells":{},"operation_id":"power-loss"});
    let sheet = app.call("create_sheet", args, "assistant")?;
    assert_eq!(sheet["title"], "Committed");
    assert_eq!(
        app.call("list_sheets", json!({}), "user")?
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let s = protect(&app)?;
    let preview = app.call("preview_point", json!({"sequence":s["sequence"]}), "user")?;
    assert_eq!(preview["counts"]["sheets"], 1);
    Ok(())
}

#[test]
fn long_mcp_runs_page_in_commit_order_and_refuse_stale_restores() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Store::open(dir.path())?;
    app.call("set_preferences", json!({"assistant":true}), "user")?;
    for i in 0..52 {
        app.call("save_research_note",json!({"title":format!("Idea {i}"),"project_id":"personal","operation_id":i.to_string(),"group_id":"long"}),"assistant")?;
    }
    let first = app.call(
        "get_operation_status",
        json!({"group_id":"long"}),
        "assistant",
    )?;
    let second = app.call(
        "get_operation_status",
        json!({"group_id":"long","offset":first["next_offset"]}),
        "assistant",
    )?;
    assert_eq!(first["operations"][0]["operation_id"], "0");
    assert_eq!(second["operations"][0]["operation_id"], "50");
    assert!(second["next_offset"].is_null());
    let preview = app.call("preview_point", json!({"sequence":1}), "user")?;
    app.call("create_sheet", json!({"title":"Later work"}), "user")?;
    let stale = json!({"sequence":1,"expected_sequence":preview["expected_sequence"]});
    assert!(app.call("restore_point", stale.clone(), "user").is_err());
    assert!(app.call("restore_point", stale, "assistant").is_err());
    assert_eq!(
        app.call("list_sheets", json!({}), "user")?[0]["title"],
        "Later work"
    );
    Ok(())
}
