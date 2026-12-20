//! Test the document, spreadsheet and attachment boundaries together.
use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;
use uuid::Uuid;

fn deadline(db: &Store) -> Result<Value> {
    db.call("set_preferences", json!({"assistant":true}), "user")?;
    Ok(db.call(
        "create_deadline",
        json!({"title":"Lab report","due_local":"2098-01-01T09:00","timezone":"UTC"}),
        "user",
    )?["id"]
        .clone())
}

fn propose(db: &Store, id: &Value, text: &str, reason: &str) -> Result<Value> {
    db.call(
        "propose_document_edit",
        json!({
            "operation_id":Uuid::new_v4().to_string(),"deadline_id":id,"revision":1,
            "mode":"append","text":text,"reason":reason
        }),
        "assistant",
    )
}

#[test]
fn approved_snapshot_preserves_typed_cells_and_can_be_restored_without_the_sheet() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let id = deadline(&db)?;
    let mut sheet = db.call(
        "create_sheet",
        json!({
            "title":"Amounts","deadline_id":id,
            "cells":{
                "B2":{"raw":"Date"}, "C2":{"raw":"Total"}, "D2":{"raw":"","format":"accounting"},
                "B3":{"raw":"45292","format":"date"}, "C3":{"raw":"=3/10","format":"percent"},
                "D3":{"raw":"FALSE"}
            },
            "values":{"B2":"Date","C2":"Total","B3":45292,"C3":0.3,"D3":false}
        }),
        "user",
    )?;
    let source = sheet["id"].as_str().unwrap();
    let text = format!("[[sheet:{source}:1:B2:D3:table]]\n[[sheet:{source}:1:B2:C3:bar]]");
    let suggestion = propose(&db, &id, &text, "Show calculations")?;
    let retry = propose(&db, &id, &text, "Different explanation")?;
    assert_eq!(retry, suggestion);
    let query = json!({"deadline_id":id});
    assert_eq!(
        db.call("list_suggestions", query.clone(), "user")?,
        json!([suggestion])
    );
    assert_eq!(
        db.call("read_document", query.clone(), "user")?["revision"],
        1
    );

    let doc = db.call(
        "review_suggestion",
        json!({"deadline_id":id,"id":suggestion["id"],"accept":true}),
        "user",
    )?;
    assert_eq!(doc["word_count"], 0);
    assert_eq!(doc["revision"], 2);
    assert_eq!(doc["content"]["content"][1]["attrs"]["kind"], "bar");
    let figure = &doc["content"]["content"][0];
    assert_eq!(figure["type"], "figure");
    let attrs = &figure["attrs"];
    assert_eq!(attrs["sheet_id"], source);
    assert_eq!(
        attrs["data"],
        json!([["Date", "Total", ""], [45292, 0.3, false]])
    );
    assert_eq!(
        attrs["formulas"],
        json!([["Date", "Total", ""], ["45292", "=3/10", "FALSE"]])
    );
    assert_eq!(
        attrs["formats"],
        json!([[null, null, "accounting"], ["date", "percent", null]])
    );
    assert_eq!(db.call("read_document", query.clone(), "assistant")?, doc);
    assert!(db
        .call(
            "propose_document_edit",
            json!({"deadline_id":id,"revision":2,
        "operation_id":"replace-figure","mode":"replace","block_id":attrs["id"],"text":"Remove"}),
            "assistant"
        )
        .is_err());
    for (field, value) in [
        ("data", json!("0.3")),
        ("formulas", json!("=0.3")),
        ("formats", json!("currency")),
    ] {
        let mut forged = doc.clone();
        forged["content"]["content"][0]["attrs"][field][1][1] = value;
        assert!(db.call("save_document", forged, "user").is_err());
    }

    sheet["cells"]["C3"]["raw"] = json!("18");
    db.call("save_sheet", sheet.clone(), "user")?;
    db.call(
        "delete_sheet",
        json!({"id":sheet["id"],"revision":2}),
        "user",
    )?;
    let blank = json!({"type":"paragraph","attrs":{"id":"blank"}});
    db.call(
        "save_document",
        json!({"deadline_id":id,"revision":2,"order":["blank"],"blocks":[blank]}),
        "user",
    )?;
    drop(db);
    let db = Store::open(dir.path())?;
    let mut past = db.call(
        "read_document",
        json!({"deadline_id":id,"revision":2}),
        "user",
    )?;
    assert_eq!(past["content"], doc["content"]);
    past["revision"] = json!(3);
    db.call("save_document", past, "user")?;
    assert_eq!(
        db.call("read_document", query, "user")?["content"],
        doc["content"]
    );
    Ok(())
}

#[test]
fn proposal_needs_complete_values_and_approval_requires_current_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let id = deadline(&db)?;
    let sheet = db.call(
        "create_sheet",
        json!({"title":"Hours","cells":{"A1":{"raw":"Hours"},"A2":{"raw":"=1+1"}}}),
        "user",
    )?;
    let source = sheet["id"].as_str().unwrap();
    let marker = |range: &str, kind: &str| format!("[[sheet:{source}:1:{range}:{kind}]]");
    let request = format!("Summary\n{}", marker("A1:A2", "line"));
    assert!(propose(&db, &id, &request, "").is_err());
    let cache = |values: Value| {
        db.call(
            "cache_sheet_values",
            json!({"id":source,"revision":1,"values":values}),
            "user",
        )
    };
    cache(json!({"A1":"Hours"}))?;
    assert!(propose(&db, &id, &request, "").is_err());
    cache(json!({"A1":"Hours","A2":2}))?;
    for text in [
        marker("A1:U2", "table"),
        marker("A1:A101", "table"),
        marker("A1:F84", "table"),
        marker("A1:A1", "line"),
        marker("B2:B3", "table"),
        marker("A1:A2", "image"),
        marker("A1:A2", "invalid"),
        format!("Inline {}", marker("A1:A2", "table")),
    ] {
        assert!(propose(&db, &id, &text, "").is_err(), "{text}");
    }
    let suggestion = propose(&db, &id, &request, "")?;
    db.call("save_sheet", sheet, "user")?;
    let approval = json!({"deadline_id":id,"id":suggestion["id"],"accept":true});
    let failure = db.call("review_suggestion", approval, "user").unwrap_err();
    assert!(failure.to_string().contains("Sheet revision conflict"));
    let query = json!({"deadline_id":id});
    assert_eq!(
        db.call("read_document", query.clone(), "user")?["revision"],
        1
    );
    assert_eq!(
        db.call("list_suggestions", query, "user")?,
        json!([suggestion])
    );
    Ok(())
}

#[test]
fn only_real_image_attachments_are_stored_and_survive_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let id = deadline(&db)?;
    let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let load = |data: &str| {
        db.call(
            "load_file",
            json!({"name":"sample.png","data":data}),
            "user",
        )
    };
    let image = load(png)?;
    let standalone = json!({"type":"figure","attrs":{"id":"photo","kind":"image","image":image,
        "title":"Photograph","sheet_id":null,"revision":null,"range":null,"data":[],"formulas":[]}});
    let mut invalid = standalone.clone();
    for bad in [
        load("VGhpcyBpcyB0ZXh0Lg==")?,
        json!({"id":"missing","name":"missing.png"}),
    ] {
        invalid["attrs"]["image"] = bad;
        assert!(db
            .call(
                "save_document",
                json!({"deadline_id":id,"revision":1,
            "blocks":[invalid],"order":["photo"]}),
                "user"
            )
            .is_err());
    }
    let sheet = db.call(
        "create_sheet",
        json!({"title":"Figures","cells":{"D4":{"raw":"","image":image}}}),
        "user",
    )?;
    let mut linked = standalone.clone();
    linked["attrs"]["id"] = json!("linked");
    linked["attrs"]["sheet_id"] = sheet["id"].clone();
    linked["attrs"]["revision"] = json!(1);
    linked["attrs"]["range"] = json!("D4:D4");
    db.call(
        "save_document",
        json!({"deadline_id":id,"revision":1,
        "blocks":[standalone,linked],"order":["photo","linked"]}),
        "user",
    )?;
    db.call(
        "delete_sheet",
        json!({"id":sheet["id"],"revision":1}),
        "user",
    )?;
    drop(db);
    let db = Store::open(dir.path())?;
    let doc = db.call("read_document", json!({"deadline_id":id}), "user")?;
    assert_eq!(doc["content"]["content"], json!([standalone, linked]));
    assert_eq!(
        db.call("read_file", json!({"id":image["id"]}), "user")?["data"],
        png
    );
    Ok(())
}
