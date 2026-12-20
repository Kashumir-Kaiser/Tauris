//! Public command boundary tests for standalone drafts, research, and selection review.
use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;
use uuid::Uuid;

fn standalone(store: &Store) -> Result<Value> {
    let draft = store.call(
        "create_document",
        json!({"project_id":"personal","title":"Field study","word_target":350}),
        "user",
    )?;
    assert_eq!(draft["revision"], 1);
    assert_eq!(draft["word_target"], 350);
    assert!(draft["deadline_id"].is_null());
    assert_eq!(
        store.call("get_document", json!({"document_id":draft["id"]}), "user")?,
        draft
    );
    Ok(draft["id"].clone())
}

#[test]
fn standalone_research_has_backlinks_and_needs_no_deadline() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let id = standalone(&db)?;
    let lookup = db.call("search_workspace", json!({"query":"Field study"}), "user")?;
    assert_eq!(lookup[0]["document_id"], id);
    let project_note = db.call(
        "save_research_note",
        json!({
            "project_id":"personal","title":"Pollen","quote":"First count"
        }),
        "user",
    )?;
    assert!(project_note["document_id"].is_null());
    let note = db.call(
        "save_research_note",
        json!({"document_id":id,"title":"Alpine flora","body":"Wild gentian"}),
        "user",
    )?;
    assert_eq!(note["project_id"], "personal");
    assert_eq!(note["document_id"], id);
    assert!(note["deadline_id"].is_null());
    assert_eq!(
        db.call("list_notes", json!({"deadline_id":id}), "user")?,
        json!([note])
    );
    assert_eq!(
        db.call("list_notes", json!({"id":project_note["id"]}), "user")?,
        json!([project_note])
    );
    assert_eq!(
        db.call("list_notes", json!({"project_id":"personal"}), "user")?,
        json!([note, project_note])
    );
    let paragraph = json!({"type":"paragraph","attrs":{"id":"p"},"content":[
        {"type":"text","text":"Survey data "},
        {"type":"citation","attrs":{"evidence_id":project_note["evidence_id"],"label":"Field notes"}}
    ]});
    db.call(
        "save_document",
        json!({"deadline_id":id,"revision":1,"order":["p"],"blocks":[paragraph]}),
        "user",
    )?;
    let mut updated = project_note.clone();
    updated["quote"] = json!("Corrected count");
    db.call("save_research_note", updated, "user")?;
    drop(db);
    let db = Store::open(dir.path())?;
    let doc = db.call("read_document", json!({"document_id":id}), "user")?;
    assert!(doc["deadline_id"].is_null());
    assert_eq!(doc["content"]["content"][0], paragraph);
    let evidence = db.call(
        "get_evidence",
        json!({"evidence_id":project_note["evidence_id"]}),
        "user",
    )?;
    assert_eq!(evidence["quote"], "First count");
    assert_eq!(evidence["backlinks"][0]["document_id"], id);
    assert!(evidence["backlinks"][0]["deadline_id"].is_null());
    let results = db.call("search_workspace", json!({"query":"Survey"}), "user")?;
    assert_eq!(results[0]["document_id"], id);
    assert!(results[0]["deadline_id"].is_null());
    let trail = db.call("get_research_trail", json!({"document_id":id}), "user")?;
    assert_eq!(trail["notes"], json!([note]));
    assert_eq!(trail["citations"][0]["evidence"], project_note);
    assert_eq!(db.call("list_deadlines", json!({}), "user")?, json!([]));
    Ok(())
}

#[test]
fn selection_review_keeps_utf16_boundaries_style_links_and_block_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    db.call("set_preferences", json!({"assistant":true}), "user")?;
    let id = standalone(&db)?;
    let sheet = db.call(
        "create_sheet",
        json!({"title":"Statistics","project_id":"personal"}),
        "user",
    )?;
    let mut block = json!({"type":"heading","attrs":{"id":"h","level":2},"content":[
        {"type":"text","text":"📗 "},
        {"type":"internalLink","attrs":{"kind":"sheet","id":sheet["id"],"label":"Data","locator":"A1:B5"}},
        {"type":"hardBreak"},
        {"type":"text","text":"fresh ","marks":[{"type":"italic"}]},
        {"type":"text","text":"draft heading","marks":[{"type":"bold"},{"type":"link","attrs":{"href":"https://example.org"}}]}
    ]});
    let write = |block: &Value| {
        db.call(
            "save_document",
            json!({"document_id":id,"revision":1,"order":["h"],"blocks":[block]}),
            "user",
        )
    };
    let mut unknown = block.clone();
    unknown["content"][1]["attrs"]["id"] = json!("missing");
    assert!(write(&unknown).is_err());
    write(&block)?;
    let issue=db.call("create_issue",json!({"kind":"document","file_id":id,"file_revision":2,
        "body":"Clarify heading","segments":[{"block_id":"h","start":11,"end":16,"quote":"draft"}]}),"user")?;
    let suggest =
        |from: i64, to: i64, original: &str, issue_id: &Value| {
            db.call("propose_document_edit",json!({
        "operation_id":Uuid::new_v4().to_string(),"document_id":id,"revision":2,
        "mode":"replace_selection","block_id":"h","from":from,"to":to,"original":original,
        "text":"updated","issue_id":issue_id
    }),"assistant")
        };
    for (from, to, original) in [
        (0, 1, "📗"),
        (3, 4, "\u{fffc}"),
        (10, 12, " d"),
        (11, 16, "stale"),
        (11, 55, "draft"),
    ] {
        assert!(suggest(from, to, original, &Value::Null).is_err());
    }
    assert!(suggest(5, 10, "fresh", &issue["id"]).is_err());
    let edit = suggest(11, 16, "draft", &issue["id"])?;
    assert_eq!(edit["issue_id"], issue["id"]);
    assert_eq!(edit["from"], 11);
    assert_eq!(edit["to"], 16);
    assert_eq!(edit, suggest(11, 16, "draft", &issue["id"])?);
    let query = json!({"document_id":id});
    assert_eq!(
        db.call("read_document", query.clone(), "user")?["content"]["content"][0],
        block
    );
    let approved = db.call(
        "review_suggestion",
        json!({"document_id":id,"id":edit["id"],"accept":true}),
        "user",
    )?;
    block["content"][4]["text"] = json!("updated heading");
    assert_eq!(approved["content"]["content"][0], block);
    let connections = db.call(
        "get_connections",
        json!({"kind":"sheet","id":sheet["id"]}),
        "user",
    )?;
    assert_eq!(connections["links"][0]["locator"], "A1:B5");
    assert_eq!(connections["links"][0]["from_id"], id);
    assert_eq!(db.call("list_suggestions", query, "user")?, json!([]));
    Ok(())
}

#[test]
fn deadline_updates_keep_the_document_title_and_target_in_sync() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let task = db.call(
        "create_deadline",
        json!({"title":"Essay","due_local":"2099-04-23"}),
        "user",
    )?;
    let id = &task["id"];
    db.call(
        "update_deadline",
        json!({"id":id,"revision":1,"title":"New title","word_target":900,"project":"Research"}),
        "user",
    )?;
    let doc = db.call("get_document", json!({"document_id":id}), "user")?;
    assert_eq!(doc["title"], "New title");
    assert_eq!(doc["word_target"], 900);
    assert_eq!(doc["deadline_id"], id.clone());
    assert_ne!(doc["project_id"], "personal");
    assert_eq!(doc["revision"], 1);
    Ok(())
}

#[test]
fn page_quotes_must_match_the_indexed_text_and_link_back_to_their_source() -> Result<()> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    db.call("set_preferences", json!({"assistant":true}), "user")?;
    let passage = "Site 5. Mean daily temperature rose by 0.9 °C over the study period.";
    let upload = db.call(
        "begin_source_upload",
        json!({"name":"survey.txt","size":passage.len()}),
        "user",
    )?;
    db.call(
        "append_source_chunk",
        json!({"upload_id":upload["upload_id"],"offset":0,"data":STANDARD.encode(passage)}),
        "user",
    )?;
    let source = db.call(
        "finish_source_upload",
        json!({"upload_id":upload["upload_id"],"project_id":"personal"}),
        "user",
    )?;
    let id = source["id"].clone();
    db.call(
        "index_source",
        json!({"id":id,"pages":[{"page":1,"locator":"Page 1","text":passage}],"done":true}),
        "user",
    )?;

    let quote = |text: &str, page: i64| {
        db.call("save_research_note",json!({"operation_id":Uuid::new_v4().to_string(),
        "title":"Climate","project_id":"personal","source_id":id,"source_page":page,"quote":text,"locator":""}),"assistant")
    };
    assert!(quote("rose by 1.2 °C", 1).is_err());
    assert!(quote("rose by 0.9 °C", 2).is_err());
    assert!(db
        .call("list_notes", json!({}), "user")?
        .as_array()
        .unwrap()
        .is_empty());
    let note = quote("rose by 0.9 °C", 1)?;
    assert_eq!(note["locator"], "Page 1");
    assert_eq!(note["source_id"], id);
    assert_eq!(note["source_page"], 1);
    let links = db.call("get_connections", json!({"kind":"source","id":id}), "user")?;
    assert_eq!(links["links"][0]["from_id"], note["id"]);
    assert_eq!(links["links"][0]["locator"], "Page 1");
    let mut altered = note;
    altered["quote"] = json!("False quote");
    assert!(db.call("save_research_note", altered, "user").is_err());
    let diagram = db.call(
        "save_research_note",
        json!({"title":"Diagram","project_id":"personal",
        "source_id":id,"locator":"Chart 1","summary":"Rising trend"}),
        "user",
    )?;
    assert_eq!(diagram["locator"], "Chart 1");
    Ok(())
}

#[test]
fn expiry_keeps_the_whole_shared_notebook_and_detaches_independently_shared_notes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let project = |name: &str| {
        db.call(
            "save_project",
            json!({"name":name,"color":"#123456"}),
            "user",
        )
    };
    let a = project("Archive")?;
    let b = project("Research")?;
    // Link the note to the lexicographically later project to prove shared
    // notebook membership takes priority over an arbitrary first result.
    let (home, other) = if a["id"].as_str() > b["id"].as_str() {
        (&a["id"], &b["id"])
    } else {
        (&b["id"], &a["id"])
    };
    let task = |name: &str| {
        db.call(
            "create_deadline",
            json!({"title":name,"due_local":"2099-04-23"}),
            "user",
        )
    };
    let shared = task("Shared draft")?;
    let expired = task("Unshared draft")?;
    let add = |kind: &str, id: &Value, project: &Value| {
        db.call(
            "add_project_item",
            json!({"kind":kind,"id":id,"project_id":project}),
            "user",
        )
    };
    let note = |doc: &Value, title: &str| {
        db.call(
            "save_research_note",
            json!({"document_id":doc["id"],"title":title}),
            "user",
        )
    };
    let cited = note(&shared, "Reused")?;
    let notebook = note(&shared, "Original notebook")?;
    let standalone = note(&expired, "Independently shared")?;
    let forgotten = note(&expired, "Discarded")?;
    add("document", &shared["id"], other)?;
    add("document", &shared["id"], home)?;
    add("note", &cited["id"], home)?;
    add("note", &standalone["id"], other)?;
    db.call("save_document",json!({"document_id":shared["id"],"revision":1,"order":["p"],"blocks":[
        {"type":"paragraph","attrs":{"id":"p"},"content":[{"type":"citation","attrs":{"evidence_id":cited["evidence_id"],"label":"Reused"}}]}
    ]}),"user")?;
    for d in [&shared, &expired] {
        db.call(
            "update_deadline",
            json!({"id":d["id"],"revision":1,"status":"trashed"}),
            "user",
        )?;
    }
    drop(db);
    let path = dir.path().join("tauris.db");
    rusqlite::Connection::open(&path)?.execute_batch(
        "UPDATE deadlines SET trashed_at=1; DELETE FROM settings WHERE key='last_maintenance';",
    )?;
    let db = Store::open(dir.path())?;
    db.run_maintenance()?;
    for d in [&shared, &expired] {
        assert!(db
            .call("get_deadline", json!({"id":d["id"]}), "user")
            .is_err());
    }
    let saved = db.call("get_document", json!({"document_id":shared["id"]}), "user")?;
    assert_eq!(saved["project_id"], *home);
    assert!(saved["deadline_id"].is_null());
    let list = db.call(
        "list_notes",
        json!({"document_id":shared["id"],"project_id":home}),
        "user",
    )?;
    assert_eq!(list.as_array().unwrap().len(), 2);
    for item in [&cited, &notebook] {
        let found = list
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == item["id"])
            .unwrap();
        assert_eq!(found["document_id"], shared["id"]);
        assert_eq!(found["project_id"], *home);
        assert!(found["deadline_id"].is_null());
    }
    let proof = db.call(
        "get_evidence",
        json!({"evidence_id":cited["evidence_id"]}),
        "user",
    )?;
    assert_eq!(proof["backlinks"][0]["document_id"], shared["id"]);
    assert!(proof["backlinks"][0]["deadline_id"].is_null());
    assert!(db
        .call("get_document", json!({"document_id":expired["id"]}), "user")
        .is_err());
    let lone = db.call("list_notes", json!({"id":standalone["id"]}), "user")?;
    assert_eq!(lone[0]["project_id"], *other);
    assert!(lone[0]["document_id"].is_null() && lone[0]["deadline_id"].is_null());
    assert_eq!(
        db.call("list_notes", json!({"id":forgotten["id"]}), "user")?,
        json!([])
    );
    assert!(!rusqlite::Connection::open(path)?
        .prepare("PRAGMA foreign_key_check")?
        .exists([])?);
    Ok(())
}

#[test]
fn scheduling_an_existing_draft_preserves_identity_history_and_research() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    db.call("set_preferences", json!({"assistant":true}), "user")?;
    let id = standalone(&db)?;
    let scope = json!({"document_id":id});
    let note = db.call(
        "save_research_note",
        json!({"document_id":id,"title":"Botany","quote":"Sample 3"}),
        "user",
    )?;
    let block = json!({"type":"paragraph","attrs":{"id":"text"},"content":[
        {"type":"text","text":"Original words"},
        {"type":"citation","attrs":{"evidence_id":note["evidence_id"],"label":"Botany"}}
    ]});
    db.call(
        "save_document",
        json!({"document_id":id,"revision":1,"order":["text"],"blocks":[block]}),
        "user",
    )?;
    let history = db.call("list_revisions", scope.clone(), "user")?;
    let suggestion = db.call(
        "propose_document_edit",
        json!({"operation_id":"edit","document_id":id,
        "revision":2,"mode":"append","text":"Observations"}),
        "assistant",
    )?;
    let request = json!({"operation_id":"convert","document_id":id,"title":"Field study","word_target":350,
        "project":"Personal","due_local":"2099-05-18T14:00","timezone":"UTC","reminders":[{"before_minutes":60}]});
    assert!(db
        .call("create_deadline", request.clone(), "assistant")
        .is_err());
    for (key, bad) in [
        ("title", json!("Stale title")),
        ("word_target", json!(349)),
        ("project", json!("Unrelated project")),
        ("document_id", json!("missing")),
    ] {
        let mut wrong = request.clone();
        wrong[key] = bad;
        assert!(db.call("create_deadline", wrong, "user").is_err());
    }
    assert_eq!(db.call("list_deadlines", json!({}), "user")?, json!([]));
    assert!(db.call("get_document", scope.clone(), "user")?["deadline_id"].is_null());

    let task = db.call("create_deadline", request.clone(), "user")?;
    assert_eq!(task["id"], id);
    assert_eq!(task["document_id"], id);
    assert_eq!(task["word_count"], 2);
    assert_eq!(task["word_target"], 350);
    assert_eq!(task["project"], "Personal");
    assert!(db.call("create_deadline", request, "user").is_err());
    assert_eq!(
        db.call("list_reminders", json!({"deadline_id":id}), "user")?[0]["deadline_id"],
        id
    );
    drop(db);

    let db = Store::open(dir.path())?;
    assert!(db
        .call("undo_deadline", json!({"id":id,"revision":1}), "user")
        .is_err());
    assert_eq!(db.call("get_deadline", json!({"id":id}), "user")?, task);
    assert_eq!(db.call("list_revisions", scope.clone(), "user")?, history);
    let doc = db.call("read_document", scope.clone(), "user")?;
    assert_eq!(doc["deadline_id"], id);
    assert_eq!(doc["content"]["content"][0], block);
    let trail = db.call("get_research_trail", scope, "user")?;
    assert_eq!(trail["notes"][0]["deadline_id"], id);
    assert_eq!(trail["notes"][0]["id"], note["id"]);
    assert_eq!(trail["citations"][0]["evidence"], note);
    let edited = db.call(
        "review_suggestion",
        json!({"document_id":id,"id":suggestion["id"],"accept":true}),
        "user",
    )?;
    assert_eq!(edited["revision"], 3);
    db.call(
        "update_deadline",
        json!({"id":id,"revision":1,"due_local":"2099-06-11T11:15"}),
        "user",
    )?;
    let undo = db.call("undo_deadline", json!({"id":id,"revision":2}), "user")?;
    assert_eq!(undo["due_local"], task["due_local"]);
    assert_eq!(undo["status"], "open");
    assert_eq!(undo["word_count"], 3);
    Ok(())
}

#[test]
fn unassigned_drafts_use_the_builtin_personal_project_when_scheduled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let doc = db.call("create_document", json!({"title":"Notes"}), "user")?;
    let id = &doc["id"];
    let request = json!({"document_id":id,"title":"Notes","word_target":0,"project":"Personal","due_local":"2099-04-23"});
    let task = db.call("create_deadline", request, "user")?;
    assert_eq!(task["id"], *id);
    let saved = db.call("get_document", json!({"document_id":id}), "user")?;
    assert_eq!(saved["project_id"], "personal");
    Ok(())
}
