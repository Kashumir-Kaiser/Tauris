//! End-to-end issue handling through the same transaction boundary as the UI and MCP.
use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;
use tempfile::TempDir;

fn workspace() -> Result<(TempDir, Store, Value)> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    db.call("set_preferences", json!({"assistant":true}), "user")?;
    let doc = db.call(
        "create_document",
        json!({"title":"Results","project_id":"personal"}),
        "user",
    )?;
    Ok((dir, db, doc["id"].clone()))
}

fn paragraph(text: &str) -> Value {
    json!({"type":"paragraph","attrs":{"id":"paragraph"},"content":[{"type":"text","text":text}]})
}

fn write(db: &Store, doc: &Value, rev: i64, content: Value) -> Result<Value> {
    db.call(
        "save_document",
        json!({"document_id":doc,"revision":rev,
        "content":{"type":"doc","content":content}}),
        "user",
    )
}

fn context(db: &Store, id: &Value) -> Result<Value> {
    db.call("get_issue_context", json!({"id":id}), "user")
}

#[test]
fn thread_revisions_links_retries_and_reopen_are_independent_of_draft() -> Result<()> {
    let (dir, db, doc) = workspace()?;
    let note = db.call(
        "save_research_note",
        json!({"document_id":doc,"title":"Survey","quote":"Forty percent."}),
        "user",
    )?;
    let link = json!({"kind":"note","id":note["id"],"label":"Proof","locator":"Page 8"});
    let issue = db.call(
        "create_issue",
        json!({"kind":"document","file_id":doc,
        "file_revision":1,"body":"Verify percentage","links":[link]}),
        "user",
    )?;
    let id = &issue["id"];
    assert_eq!(issue["links"], json!([link]));
    assert_eq!(issue["status"], "open");
    assert_eq!(issue["revision"], 1);
    assert_eq!(issue["segments"], json!([]));
    assert_eq!(issue["stale"], false);
    let args = json!({"operation_id":"reply","id":id,"revision":1,"body":"The source says 40%."});
    let replied = db.call("reply_to_issue", args.clone(), "assistant")?;
    assert_eq!(db.call("reply_to_issue", args, "assistant")?, replied);
    assert_eq!(replied["reply_count"], 1);
    assert_eq!(replied["revision"], 2);
    assert!(db
        .call(
            "update_issue",
            json!({"id":id,"revision":1,"status":"resolved"}),
            "user"
        )
        .is_err());
    assert!(db
        .call(
            "reply_to_issue",
            json!({"id":id,"revision":1,"body":"Obsolete"}),
            "user"
        )
        .is_err());
    for action in ["update_issue", "delete_issue"] {
        assert!(db
            .call(
                action,
                json!({"operation_id":action,"id":id,"revision":2,"status":"resolved"}),
                "assistant"
            )
            .is_err());
    }
    db.call(
        "update_issue",
        json!({"id":id,"revision":2,"status":"in_review"}),
        "user",
    )?;
    db.call(
        "reply_to_issue",
        json!({"id":id,"revision":3,"body":"I checked."}),
        "user",
    )?;
    let updated = db.call(
        "update_issue",
        json!({"id":id,"revision":4,"status":"resolved","body":"Checked percentage"}),
        "user",
    )?;
    assert_eq!(updated["revision"], 5);
    drop(db);
    let db = Store::open(dir.path())?;
    assert_eq!(
        db.call("get_document", json!({"document_id":doc}), "user")?["revision"],
        1
    );
    assert_eq!(
        db.call(
            "list_issues",
            json!({"project_id":"personal","status":"resolved"}),
            "assistant"
        )?,
        json!([updated])
    );
    assert_eq!(
        db.call(
            "list_issues",
            json!({"file_id":doc,"status":"open"}),
            "user"
        )?,
        json!([])
    );
    let saved = db.call("get_issue_context", json!({"id":id,"limit":1}), "assistant")?;
    assert_eq!(saved["replies"][0]["actor"], "assistant");
    assert_eq!(saved["next_offset"], 1);
    let second = db.call(
        "get_issue_context",
        json!({"id":id,"limit":1,"offset":1}),
        "assistant",
    )?;
    assert_eq!(second["replies"][0]["body"], "I checked.");
    assert!(second["next_offset"].is_null());
    assert!(saved["connections"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == note["id"]));
    db.call(
        "update_issue",
        json!({"id":id,"revision":5,"status":"open"}),
        "user",
    )?;
    db.call("delete_issue", json!({"id":id,"revision":6}), "user")?;
    assert!(context(&db, id).is_err());
    let links = db.call(
        "get_connections",
        json!({"kind":"note","id":note["id"]}),
        "user",
    )?;
    assert!(!links["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == *id));
    Ok(())
}

#[test]
fn selection_relocates_by_utf16_and_detects_lost_or_changed_text() -> Result<()> {
    let (_dir, db, doc) = workspace()?;
    write(&db, &doc, 1, json!([paragraph("🦊 claim here.")]))?;
    let make = |start: usize, end: usize, quote: &str| {
        json!({"kind":"document","file_id":doc,
        "file_revision":2,"body":"Verify","segments":[{"block_id":"paragraph","start":start,"end":end,"quote":quote}]})
    };
    assert!(db.call("create_issue", make(1, 2, "x"), "user").is_err());
    assert!(db
        .call("create_issue", make(3, 8, "wrong"), "user")
        .is_err());
    let input = make(3, 8, "claim");
    let issue = db.call("create_issue", input.clone(), "user")?;
    let id = &issue["id"];
    assert_eq!(issue["segments"][0]["prefix"], "🦊 ");
    write(&db, &doc, 2, json!([paragraph("New 🦊 claim here.")]))?;
    assert!(db.call("create_issue", input, "user").is_err());
    let relocated = context(&db, id)?;
    assert_eq!(relocated["file_revision"], 2);
    assert_eq!(relocated["revision"], 1);
    assert_eq!(relocated["current_revision"], 3);
    assert_eq!(relocated["segments"][0]["start"], 7);
    assert_eq!(relocated["original"]["segments"][0]["start"], 3);
    assert_eq!(relocated["stale"], false);
    let proposal = |from: i64, to: i64| {
        json!({"operation_id":format!("edit-{from}"),"document_id":doc,"issue_id":id,
        "revision":3,"block_id":"paragraph","mode":"replace_selection","from":from,"to":to,"text":"finding"})
    };
    assert!(db
        .call("propose_document_edit", proposal(0, 3), "assistant")
        .is_err());
    let accepted = db.call("propose_document_edit", proposal(7, 12), "assistant")?;
    assert_eq!(accepted["issue_id"], *id);
    db.call(
        "review_suggestion",
        json!({"document_id":doc,"id":accepted["id"],"accept":true}),
        "user",
    )?;
    let changed = context(&db, id)?;
    assert_eq!(changed["stale"], true);
    assert_eq!(changed["original"]["segments"][0]["quote"], "claim");
    assert_eq!(
        changed["current"]["blocks"][0]["text"],
        "New 🦊 finding here."
    );
    let reanchored = db.call(
        "update_issue",
        json!({"id":id,"revision":1,"file_revision":4,
        "segments":[{"block_id":"paragraph","start":7,"end":14}]}),
        "user",
    )?;
    assert_eq!(reanchored["segments"][0]["quote"], "finding");
    assert_eq!(reanchored["stale"], false);
    write(
        &db,
        &doc,
        4,
        json!([{"type":"paragraph","attrs":{"id":"other"}}]),
    )?;
    assert_eq!(context(&db, id)?["current"]["blocks"][0]["missing"], true);
    Ok(())
}

#[test]
fn original_cell_snapshot_survives_edits_but_not_sheet_deletion() -> Result<()> {
    let (_dir, db, _) = workspace()?;
    let sheet = db.call(
        "create_sheet",
        json!({"project_id":"personal","title":"Totals",
        "cells":{"A1":{"raw":"Outside"},"AA4":{"raw":"=2+2"},"AB4":{"raw":"4"}},
        "values":{"AA4":4,"AB4":4}}),
        "user",
    )?;
    let file = &sheet["id"];
    let make = |range: &str| json!({"kind":"sheet","file_id":file,"body":"Review these amounts","file_revision":1,"range":range});
    assert!(db.call("create_issue", make("A1:Z100"), "user").is_err());
    assert!(db.call("create_issue", make("A0"), "user").is_err());
    let issue = db.call("create_issue", make("AA4:AB4"), "user")?;
    let id = &issue["id"];
    let proposal = |changes: Value| json!({"operation_id":changes.to_string(),"issue_id":id,"id":file,"revision":1,"changes":changes});
    assert!(db
        .call(
            "propose_sheet_edit",
            proposal(json!({"A1":"scope"})),
            "assistant"
        )
        .is_err());
    let suggestion = db.call(
        "propose_sheet_edit",
        proposal(json!({"AA4":"=5+1"})),
        "assistant",
    )?;
    assert_eq!(suggestion["issue_id"], *id);
    assert_eq!(
        db.call("list_sheet_suggestions", json!({"id":file}), "user")?[0]["issue_id"],
        *id
    );
    let mut update = sheet.clone();
    update["cells"]["A1"]["raw"] = json!("Unrelated change");
    db.call("save_sheet", update.clone(), "user")?;
    let saved = context(&db, id)?;
    assert_eq!(saved["stale"], false);
    assert!(saved["original"]["cells"].get("A1").is_none());
    assert_eq!(saved["original"]["cells"]["AA4"]["value"], 4);
    let mut approved = db.call(
        "review_sheet_suggestion",
        json!({"id":file,"suggestion_id":suggestion["id"],"revision":2,"accept":true}),
        "user",
    )?;
    assert_eq!(approved["cells"]["A1"]["raw"], "Unrelated change");
    let changed = context(&db, id)?;
    assert_eq!(changed["stale"], true);
    assert_eq!(changed["original"]["cells"]["AA4"]["raw"], "=2+2");
    assert_eq!(changed["current"]["cells"]["AA4"]["raw"], "=5+1");
    let mut stale = proposal(json!({"AA4":"=7"}));
    stale["revision"] = json!(3);
    assert!(db.call("propose_sheet_edit", stale, "assistant").is_err());
    approved["cells"]["AA4"]["raw"] = json!("=2+2");
    db.call("save_sheet", approved, "user")?;
    assert_eq!(context(&db, id)?["stale"], false);
    db.call("delete_sheet", json!({"id":file,"revision":4}), "user")?;
    assert!(context(&db, id).is_err());
    Ok(())
}

#[test]
fn invalid_links_rollback_whole_issue_and_reply_and_context_is_bounded() -> Result<()> {
    let (_dir, db, doc) = workspace()?;
    write(&db, &doc, 1, json!([paragraph(&"ñ".repeat(40000))]))?;
    let invalid = json!([{"kind":"source","id":"missing","locator":"Page 99"}]);
    let mut request = json!({"kind":"document","file_id":doc,"file_revision":2,
        "operation_id":"attempt","body":"Need a source","links":invalid});
    assert!(db
        .call("create_issue", request.clone(), "assistant")
        .is_err());
    assert_eq!(db.call("list_issues", json!({}), "user")?, json!([]));
    request["links"] = json!([]);
    let issue = db.call("create_issue", request.clone(), "assistant")?;
    assert_eq!(db.call("create_issue", request, "assistant")?, issue);
    let id = &issue["id"];
    let reply = json!({"id":id,"body":"Try here","revision":1,"links":invalid});
    assert!(db.call("reply_to_issue", reply, "user").is_err());
    let details = context(&db, id)?;
    assert_eq!(details["replies"], json!([]));
    assert_eq!(details["revision"], 1);
    assert_eq!(details["original"]["available"], true);
    assert_eq!(details["original"]["truncated"], true);
    assert_eq!(details["original"]["tool"], "read_document");
    let full = db.call(
        "read_document",
        details["original"]["args"].clone(),
        "assistant",
    )?;
    assert_eq!(full["outline"][0]["id"], "paragraph");
    assert_eq!(
        details["original"]["blocks"][0]["text"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        512
    );
    Ok(())
}

#[test]
fn figure_anchor_follows_the_frozen_document_and_flags_a_refresh() -> Result<()> {
    let (_dir, db, doc) = workspace()?;
    let sheet = db.call(
        "create_sheet",
        json!({"title":"Data","cells":{"A1":{"raw":"9"}},"values":{"A1":9}}),
        "user",
    )?;
    let file = &sheet["id"];
    let marker = format!("[[sheet:{}:1:A1:A1:table]]", file.as_str().unwrap());
    let proposal = db.call(
        "propose_document_edit",
        json!({"operation_id":"figure","document_id":doc,
        "mode":"append","revision":1,"text":marker}),
        "assistant",
    )?;
    let mut current = db.call(
        "review_suggestion",
        json!({"document_id":doc,"id":proposal["id"],"accept":true}),
        "user",
    )?;
    let key = current["content"]["content"][0]["attrs"]["id"].clone();
    let issue = db.call(
        "create_issue",
        json!({"file_id":doc,"kind":"document","file_revision":2,"body":"Caption needs units",
        "segments":[{"block_id":key}]}),
        "user",
    )?;
    let id = &issue["id"];
    db.call("delete_sheet", json!({"id":file,"revision":1}), "user")?;
    let previous = context(&db, id)?;
    assert_eq!(previous["stale"], false);
    assert_eq!(
        previous["original"]["blocks"][0]["figure"]["data"],
        json!([[9]])
    );
    current["content"]["content"][0]["attrs"]["title"] = json!("New caption");
    db.call("save_document", current, "user")?;
    let changed = context(&db, id)?;
    assert_eq!(changed["stale"], true);
    assert_eq!(changed["original"]["blocks"][0]["figure"]["title"], "Data");
    Ok(())
}

#[test]
fn multiple_passages_preserve_their_occurrence_or_mark_the_issue_stale() -> Result<()> {
    let (_dir, db, doc) = workspace()?;
    write(&db, &doc, 1, json!([paragraph("One 4. Two 4. aaa")]))?;
    let make = |segments: Value| {
        json!({"kind":"document","file_id":doc,
        "file_revision":2,"body":"Compare amounts","segments":segments})
    };
    let span = |start: usize, end: usize| json!({"block_id":"paragraph","start":start,"end":end});
    for invalid in [
        json!([span(1, 5), span(4, 6)]),
        json!([span(1,5),{"block_id":"paragraph"}]),
        json!([{"block_id":"paragraph","quote":"One"}]),
        json!([{"block_id":"missing"}]),
        json!(vec![span(1, 2); 33]),
    ] {
        assert!(db.call("create_issue", make(invalid), "user").is_err());
    }
    let issue = db.call(
        "create_issue",
        make(json!([span(4, 5), span(11, 12)])),
        "user",
    )?;
    let overlapping = db.call("create_issue", make(json!([span(15, 17)])), "user")?;
    write(&db, &doc, 2, json!([paragraph("Now One 4. Two 4. aaa")]))?;
    let details = context(&db, &issue["id"])?;
    assert_eq!(details["stale"], false);
    assert_eq!(details["segments"][0]["start"], 8);
    assert_eq!(details["segments"][1]["start"], 15);
    assert_eq!(
        context(&db, &overlapping["id"])?["segments"][0]["start"],
        19
    );
    write(&db, &doc, 3, json!([paragraph("Now One 4. aa")]))?;
    assert_eq!(context(&db, &issue["id"])?["stale"], true);
    assert_eq!(context(&db, &overlapping["id"])?["stale"], true);
    Ok(())
}

#[test]
fn a_replaced_inline_link_with_identical_offsets_is_a_changed_selection() -> Result<()> {
    let (_dir, db, doc) = workspace()?;
    let note = db.call(
        "save_research_note",
        json!({"document_id":doc,"title":"Survey","quote":"75%."}),
        "user",
    )?;
    let node = |label: &str| {
        json!({"type":"paragraph","attrs":{"id":"paragraph"},"content":[
            {"type":"text","text":"🦊","marks":[{"type":"bold"}]},
            {"type":"internalLink","attrs":{"kind":"note","id":note["id"],"label":label}},
            {"type":"hardBreak"},{"type":"text","text":"7"}
        ]})
    };
    write(&db, &doc, 1, json!([node("First")]))?;
    let issue=db.call("create_issue",json!({"kind":"document","file_id":doc,
        "file_revision":2,"body":"Check link","segments":[{"block_id":"paragraph","start":2,"end":5,"quote":"\u{fffc}\n7"}]}),"user")?;
    write(&db, &doc, 2, json!([node("Changed")]))?;
    assert_eq!(context(&db, &issue["id"])?["stale"], true);
    Ok(())
}

#[test]
fn assistant_sheet_retries_and_issue_filters_are_project_scoped() -> Result<()> {
    let (_dir, db, _) = workspace()?;
    let other = db.call(
        "save_project",
        json!({"name":"Another","color":"#132234"}),
        "user",
    )?;
    let make = |project: &str, operation_id: &str| {
        db.call("create_sheet",json!({"title":"Data","project_id":project,"cells":{"B2":{"raw":"4"}},"operation_id":operation_id}),"assistant")
    };
    let personal = make("personal", "a")?;
    let second = make(other["id"].as_str().unwrap(), "b")?;
    assert_ne!(personal["id"], second["id"]);
    assert_eq!(make("personal", "c")?["id"], personal["id"]);
    let list = db.call(
        "list_sheets",
        json!({"project_id":other["id"]}),
        "assistant",
    )?;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], second["id"]);
    let issue = db.call(
        "create_issue",
        json!({"kind":"sheet","file_id":personal["id"],"file_revision":1,
        "body":"Proof","range":"B2","operation_id":"d"}),
        "assistant",
    )?;
    let list_issues = || {
        db.call(
            "list_issues",
            json!({"project_id":other["id"]}),
            "assistant",
        )
    };
    assert_eq!(list_issues()?, json!([]));
    let item = json!({"project_id":other["id"],"kind":"sheet","id":personal["id"]});
    db.call("add_project_item", item.clone(), "user")?;
    assert_eq!(list_issues()?, json!([issue]));
    db.call("remove_project_item", item, "user")?;
    assert_eq!(list_issues()?, json!([]));
    Ok(())
}

#[test]
fn pending_sheet_edits_are_rechecked_at_approval_and_preserved_on_conflict() -> Result<()> {
    let (_dir, db, _) = workspace()?;
    let sheet = db.call(
        "create_sheet",
        json!({"title":"Totals","cells":{"B2":{"raw":"4"}}}),
        "user",
    )?;
    let file = &sheet["id"];
    let issue = db.call(
        "create_issue",
        json!({"kind":"sheet","file_id":file,"file_revision":1,"range":"B2","body":"Verify"}),
        "user",
    )?;
    let id = &issue["id"];
    let proposal = db.call(
        "propose_sheet_edit",
        json!({"operation_id":"edit","issue_id":id,"id":file,"revision":1,
        "changes":{"B2":"5"}}),
        "assistant",
    )?;
    let accept = || {
        db.call(
            "review_sheet_suggestion",
            json!({"id":file,"revision":1,"suggestion_id":proposal["id"],"accept":true}),
            "user",
        )
    };
    db.call(
        "update_issue",
        json!({"id":id,"revision":1,"status":"resolved"}),
        "user",
    )?;
    assert!(accept().is_err());
    db.call(
        "update_issue",
        json!({"id":id,"revision":2,"status":"open","range":"A1","file_revision":1}),
        "user",
    )?;
    assert!(accept().is_err());
    let pending = || db.call("list_sheet_suggestions", json!({"id":file}), "user");
    assert_eq!(pending()?[0]["issue_id"], *id);
    db.call("delete_issue", json!({"id":id,"revision":3}), "user")?;
    let detached = pending()?;
    assert_eq!(detached[0]["id"], proposal["id"]);
    assert!(detached[0].get("issue_id").is_none());
    assert_eq!(accept()?["cells"]["B2"]["raw"], "5");
    Ok(())
}

#[test]
fn linked_evidence_is_bounded_addressed_and_respects_trash() -> Result<()> {
    let (_dir, db, doc) = workspace()?;
    let ticket = db.call(
        "begin_source_upload",
        json!({"name":"Proof.pptx","size":3}),
        "user",
    )?;
    db.call(
        "append_source_chunk",
        json!({"upload_id":ticket["upload_id"],"offset":0,"data":"YWJj"}),
        "user",
    )?;
    let source = db.call(
        "finish_source_upload",
        json!({"upload_id":ticket["upload_id"],"project_id":"personal"}),
        "user",
    )?;
    db.call(
        "index_source",
        json!({"id":source["id"],"done":true,"pages":[
            {"page":1,"locator":"Slide 1","text":"Wrong slide"},
            {"page":2,"locator":"Slide 2","text":"🦊".repeat(4000)}
        ]}),
        "user",
    )?;
    let other = db.call(
        "create_document",
        json!({"project_id":"personal","title":"Linked"}),
        "user",
    )?;
    write(&db, &other["id"], 1, json!([paragraph("Chosen block")]))?;
    let sheet=db.call("create_sheet",json!({"title":"Totals","cells":{"A1":{"raw":"Outside"},"B2":{"raw":"=2+2"}},"values":{"B2":4}}),"user")?;
    let task = db.call(
        "create_deadline",
        json!({"title":"Important","due_local":"2099-12-01"}),
        "user",
    )?;
    let note=db.call("save_research_note",json!({"deadline_id":task["id"],"title":"Note","quote":"Private text","body":"My comments"}),"user")?;
    let issue = db.call(
        "create_issue",
        json!({"kind":"document","file_id":doc,"file_revision":1,"body":"Verify",
        "links":[{"kind":"source","id":source["id"],"locator":"Slide 2"},
        {"kind":"document","id":other["id"],"locator":"paragraph"},
        {"kind":"note","id":note["id"],"label":"Private details"},
        {"kind":"sheet","id":sheet["id"],"locator":"B2"},
        {"kind":"source","id":source["id"],"locator":"Slide 9"}]}),
        "user",
    )?;
    let id = &issue["id"];
    let read = || db.call("get_issue_context", json!({"id":id}), "assistant");
    let details = read()?;
    let evidence = details["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 5);
    assert!(
        evidence
            .iter()
            .map(|e| e["excerpt"].as_str().unwrap().len())
            .sum::<usize>()
            <= 8192
    );
    let proof = |tool: &str| evidence.iter().find(|e| e["tool"] == tool).unwrap();
    assert_eq!(proof("read_sheet")["excerpt"], "B2: =2+2 → 4");
    assert_eq!(proof("read_document")["excerpt"], "Chosen block");
    assert_eq!(proof("read_document")["args"]["revision"], 2);
    assert_eq!(proof("get_evidence")["field"], "quote");
    assert_eq!(proof("get_evidence")["excerpt"], "Private text");
    assert_eq!(
        proof("get_evidence")["args"]["evidence_id"],
        note["evidence_id"]
    );
    let slide = evidence.iter().find(|e| e["locator"] == "Slide 2").unwrap();
    assert!(slide["excerpt"].as_str().unwrap().starts_with('🦊'));
    assert_eq!(slide["args"]["page"], 2);
    assert_eq!(slide["visual"]["tool"], "read_source_image");
    assert_eq!(slide["truncated"], true);
    assert_eq!(slide["available"], true);
    assert_eq!(
        evidence.iter().find(|e| e["locator"] == "Slide 9").unwrap()["available"],
        false
    );
    db.call(
        "reply_to_issue",
        json!({"id":id,"revision":1,"body":"See draft","links":[
        {"kind":"document","id":task["id"],"label":"Private work"}]}),
        "user",
    )?;
    assert_eq!(read()?["evidence_more"], true);
    db.call(
        "update_deadline",
        json!({"id":task["id"],"revision":task["revision"],"status":"trashed"}),
        "user",
    )?;
    let after = read()?;
    assert!(!after.to_string().contains("Private"));
    assert_eq!(after["evidence"].as_array().unwrap().len(), 4);
    assert_eq!(after["evidence_more"], false);
    Ok(())
}
