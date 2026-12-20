//! Exercise project reuse through the UI and assistant command boundaries.
use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;

fn project(store: &Store) -> Result<Value> {
    let p = store.call(
        "save_project",
        json!({"name":"Finance","color":"#108871"}),
        "user",
    )?;
    Ok(p["id"].clone())
}
fn read(store: &Store, p: &Value) -> Result<Value> {
    store.call("read_project", json!({"project_id":p}), "user")
}
fn rows(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

#[test]
fn project_placements_are_local_and_threads_follow_shared_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let p = project(&db)?;
    let personal = json!("personal");
    let sheet = db.call(
        "create_sheet",
        json!({"title":"Valuation","project_id":p,"cells":{"A1":{"raw":"345"}}}),
        "user",
    )?;
    let issue=db.call("create_issue",json!({"kind":"sheet","file_id":sheet["id"],"file_revision":1,"range":"A1","body":"Is that in thousands?"}),"user")?;
    let membership = json!({"project_id":personal,"kind":"sheet","id":sheet["id"]});
    for _ in 0..2 {
        db.call("add_project_item", membership.clone(), "user")?;
    }
    for update in [
        json!({"label":"Assumptions","pinned":true,"group":"Revenue"}),
        json!({"x":-23.0,"y":410.0}),
    ] {
        let mut patch = membership.clone();
        patch
            .as_object_mut()
            .unwrap()
            .extend(update.as_object().unwrap().clone());
        db.call("save_position", patch, "user")?;
    }
    let other = read(&db, &personal)?;
    assert_eq!(other["total"], 2);
    let item = rows(&other["items"])
        .iter()
        .find(|i| i["kind"] == "sheet")
        .unwrap();
    assert_eq!(item["x"], -23.0);
    assert_eq!(item["pinned"], true);
    assert_eq!(item["label"], "Assumptions");
    assert_eq!(item["group"], "Revenue");
    assert_eq!(other["links"][0]["from_id"], issue["id"]);
    assert_eq!(other["links"][0]["locator"], "A1");
    let anchor = json!({"kind":"issue","id":issue["id"]});
    db.call("set_focus", anchor, "user")?;
    drop(db);
    let db = Store::open(dir.path())?;
    assert_eq!(
        db.call("get_context", json!({}), "user")?["focus"]["id"],
        issue["id"]
    );
    assert_eq!(read(&db, &personal)?, other);
    let original = read(&db, &p)?;
    assert!(rows(&original["items"])
        .iter()
        .all(|i| i["pinned"] == false && i["label"].is_null()));
    db.call("remove_project_item", membership, "user")?;
    assert_eq!(read(&db, &personal)?["total"], 0);
    assert_eq!(read(&db, &p)?, original);
    assert!(db.call("set_focus", json!({}), "user")?.is_null());
    Ok(())
}

#[test]
fn backlinks_are_live_and_retries_cannot_relabel_user_work() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    db.call("set_preferences", json!({"assistant":true}), "user")?;
    let p = project(&db)?;
    let doc = db.call(
        "create_document",
        json!({"title":"Draft","project_id":p}),
        "user",
    )?;
    let note = db.call(
        "save_research_note",
        json!({"title":"Study","project_id":p,"quote":"Operating income doubled."}),
        "user",
    )?;
    let mut link = json!({"from_kind":"document","from_id":doc["id"],"to_kind":"note","to_id":note["id"],"label":"Fact check","locator":"p. 4"});
    db.call("link_items", link.clone(), "user")?;
    link["label"] = json!("New label");
    for token in ["link1", "link1", "link2"] {
        link["operation_id"] = json!(token);
        assert_eq!(
            db.call("link_items", link.clone(), "assistant")?["label"],
            "Fact check"
        );
    }
    let lookup = json!({"kind":"note","id":note["id"]});
    let actual = db.call("get_connections", lookup.clone(), "assistant")?;
    assert_eq!(rows(&actual["links"]).len(), 1);
    assert_eq!(actual["items"][0]["id"], doc["id"]);
    assert_eq!(actual["links"][0]["locator"], "p. 4");
    let citation =
        json!({"type":"citation","attrs":{"evidence_id":note["evidence_id"],"label":"Study"}});
    db.call("save_document",json!({"document_id":doc["id"],"revision":1,
        "content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"p"},"content":[citation]}]}}),"user")?;
    assert_eq!(rows(&read(&db, &p)?["links"]).len(), 2);
    db.call("unlink_items", link, "user")?;
    assert_eq!(read(&db, &p)?["links"][0]["label"], "Cites");
    db.call(
        "save_document",
        json!({"document_id":doc["id"],"revision":2,
        "content":{"type":"doc","content":[{"type":"paragraph","attrs":{"id":"p"}}]}}),
        "user",
    )?;
    assert_eq!(
        db.call("get_connections", lookup, "assistant")?["links"],
        json!([])
    );
    let rename = json!({"id":doc["id"],"original_title":"Draft","original_target":0,"title":"Final","word_target":1800});
    db.call("update_document_info", rename.clone(), "user")?;
    assert!(db.call("update_document_info", rename, "user").is_err());
    let page = db.call(
        "read_project",
        json!({"project_id":p,"limit":1}),
        "assistant",
    )?;
    assert_eq!(page["total"], 2);
    assert_eq!(page["next_offset"], 1);
    Ok(())
}

#[test]
fn deadline_moves_retain_positions_and_trash_hides_deadline_and_draft() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let p = project(&db)?;
    let personal = json!("personal");
    let task = db.call(
        "create_deadline",
        json!({"title":"Paper","project":"Personal","due_local":"2099-02-21"}),
        "user",
    )?;
    let id = &task["id"];
    let placement =
        json!({"project_id":p,"kind":"document","id":id,"label":"Research plan","pinned":true});
    db.call("add_project_item", placement.clone(), "user")?;
    db.call("save_position", placement.clone(), "user")?;
    db.call(
        "update_deadline",
        json!({"id":id,"revision":1,"project":"Finance"}),
        "user",
    )?;
    assert_eq!(read(&db, &personal)?["total"], 0);
    assert!(db.call("remove_project_item", placement, "user").is_err());
    let all = read(&db, &p)?;
    assert_eq!(all["total"], 2);
    assert!(rows(&all["items"])
        .iter()
        .any(|i| i["pinned"] == true && i["inherited"] == true));
    db.call("set_focus", json!({"kind":"document","id":id}), "user")?;
    db.call(
        "update_deadline",
        json!({"id":id,"revision":2,"status":"trashed"}),
        "user",
    )?;
    assert!(db.call("get_context", json!({}), "user")?["focus"].is_null());
    assert_eq!(read(&db, &p)?["total"], 0);
    db.call(
        "update_deadline",
        json!({"id":id,"revision":3,"status":"open"}),
        "user",
    )?;
    assert_eq!(read(&db, &p)?["total"], 2);
    Ok(())
}
