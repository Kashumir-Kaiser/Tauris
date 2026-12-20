use anyhow::Result;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    fs,
    time::{Duration, SystemTime},
};
use tauris::Store;

fn upload(store: &Store, project: &str, name: &str, data: &[u8]) -> Result<Value> {
    let ticket = store.call(
        "begin_source_upload",
        json!({"name":name,"size":data.len()}),
        "user",
    )?;
    let id = &ticket["upload_id"];
    let mut at = 0;
    for part in data.chunks(1024 * 1024) {
        let receipt = store.call(
            "append_source_chunk",
            json!({"upload_id":id,"offset":at,"data":STANDARD.encode(part)}),
            "user",
        )?;
        at += part.len();
        assert_eq!(receipt["offset"], at);
    }
    store.call(
        "finish_source_upload",
        json!({"upload_id":id,"project_id":project}),
        "user",
    )
}

#[test]
fn staged_upload_deduplicates_across_projects_and_round_trips_a_byte_range() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let bytes = vec![b'a'; 1024 * 1024 + 41];
    let project = store.call(
        "save_project",
        json!({"name":"Calculus","color":"#167768"}),
        "user",
    )?;
    let source = upload(&store, "personal", "Calculus.pdf", &bytes)?;
    assert_eq!(source["size"], bytes.len());
    assert_eq!(source["format"], "pdf");
    assert_eq!(source["status"], "pending");
    let again = upload(
        &store,
        project["id"].as_str().unwrap(),
        "Renamed.pdf",
        &bytes,
    )?;
    assert_eq!(again["id"], source["id"]);
    assert_eq!(fs::read_dir(dir.path().join("attachments"))?.count(), 1);
    assert_eq!(
        store.call("list_sources", json!({"project_id":project["id"]}), "user")?,
        json!([source])
    );
    let read = store.call(
        "read_source_chunk",
        json!({"id":source["id"],"offset":1024*1024,"length":64}),
        "user",
    )?;
    assert_eq!(read["offset"], bytes.len());
    assert_eq!(
        STANDARD.decode(read["data"].as_str().unwrap())?,
        bytes[1024 * 1024..]
    );
    let saved = store.call("export_source", json!({"id":source["id"]}), "user")?;
    assert_eq!(fs::read(saved["path"].as_str().unwrap())?, bytes);
    let attachment = dir
        .path()
        .join("attachments")
        .join(source["attachment_id"].as_str().unwrap());
    fs::File::options()
        .write(true)
        .open(&attachment)?
        .set_modified(SystemTime::now() - Duration::from_secs(32 * 86400))?;
    store.dispatch(&|_, _| true)?;
    assert_eq!(fs::read(&attachment)?, bytes);
    Ok(())
}

#[test]
fn partial_uploads_and_bad_offsets_never_publish() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    for invalid in [
        json!({"name":"../secret","size":50}),
        json!({"name":"book","size":0}),
        json!({"name":"book","size":268435457}),
    ] {
        assert!(store.call("begin_source_upload", invalid, "user").is_err());
    }
    let ticket = store.call(
        "begin_source_upload",
        json!({"name":"Book.pdf","size":12}),
        "user",
    )?;
    let id = &ticket["upload_id"];
    for invalid in [
        json!({"upload_id":id,"offset":1,"data":"YQ=="}),
        json!({"upload_id":id,"offset":0,"data":STANDARD.encode("more than 12 bytes")}),
        json!({"upload_id":id,"offset":0,"data":"bad!"}),
    ] {
        assert!(store.call("append_source_chunk", invalid, "user").is_err());
    }
    assert!(store
        .call(
            "finish_source_upload",
            json!({"upload_id":id,"project_id":"personal"}),
            "user"
        )
        .is_err());
    store.call("cancel_source_upload", ticket.clone(), "user")?;
    assert_eq!(store.call("list_sources", json!({}), "user")?, json!([]));
    assert!(store
        .call(
            "append_source_chunk",
            json!({"upload_id":id,"offset":0,"data":"YQ=="}),
            "user"
        )
        .is_err());
    Ok(())
}

#[test]
fn pages_are_searchable_scoped_replaceable_and_backed_up() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let source = upload(&store, "personal", "Theory.pptx", b"offline deck")?;
    let id = &source["id"];
    let ready = store.call(
        "index_source",
        json!({"id":id,"reset":true,"pages":[
        {"page":1,"locator":"Slide 1","text":"Conclusions"},
        {"page":2,"locator":"Slide 2","text":"Market segmentation and pricing"}
    ],"done":true}),
        "user",
    )?;
    assert_eq!(ready["page_count"], 2);
    assert_eq!(ready["status"], "ready");
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    let matches = store.call(
        "search_sources",
        json!({"project_id":"personal","query":"market segm"}),
        "assistant",
    )?;
    assert_eq!(matches[0]["id"], *id);
    assert_eq!(matches[0]["locator"], "Slide 2");
    assert_eq!(matches[0]["snippet"], "Market segmentation and pricing");
    assert_eq!(
        store.call(
            "search_sources",
            json!({"project_id":"missing","query":"pricing"}),
            "assistant"
        )?,
        json!([])
    );
    let original = store.call("read_source", json!({"id":id,"page":2}), "assistant")?;
    assert_eq!(original["pages"].as_array().unwrap().len(), 1);
    assert_eq!(
        original["pages"][0]["text"],
        "Market segmentation and pricing"
    );
    for restricted in [
        "read_source_chunk",
        "begin_source_upload",
        "save_source_image",
        "index_source",
        "export_source",
    ] {
        assert!(store
            .call(
                restricted,
                json!({"id":id,"operation_id":"no"}),
                "assistant"
            )
            .is_err());
    }
    let invalid = json!({"id":id,"reset":true,"pages":[{"page":1,"locator":"Slide 1","text":"x".repeat(256*1024+1)}]});
    assert!(store.call("index_source", invalid, "user").is_err());
    assert_eq!(
        store.call("read_source", json!({"id":id,"page":2}), "assistant")?,
        original
    );
    let backup = store.call("create_backup", json!({}), "user")?;
    let replaced=store.call("index_source",json!({"id":id,"pages":[{"page":2,"locator":"Slide 2","text":"Forecast revised"}],"done":true}),"user")?;
    assert_eq!(replaced["page_count"], 2);
    assert_eq!(
        store.call("search_sources", json!({"query":"pricing"}), "assistant")?,
        json!([])
    );
    assert_eq!(
        store.call("search_sources", json!({"query":"revised"}), "assistant")?[0]["page"],
        2
    );
    store.call("restore_backup", json!({"name":backup["name"]}), "user")?;
    assert!(store
        .call("read_source", json!({"id":id}), "assistant")
        .is_err());
    assert_eq!(
        store.call("read_source", json!({"id":id,"page":2}), "user")?,
        original
    );
    assert_eq!(
        store.call("search_sources", json!({"query":"pricing"}), "user")?,
        matches
    );
    Ok(())
}

#[test]
fn bookmarks_and_previews_are_scoped_to_their_source() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let link = store.call(
        "create_source",
        json!({"project_id":"personal","title":"Reading","url":"https://example.org/text"}),
        "user",
    )?;
    assert_eq!(
        store.call("list_sources", json!({"query":"example.org"}), "user")?,
        json!([link])
    );
    assert!(store
        .call(
            "create_source",
            json!({"project_id":"personal","title":"No","url":"file:///tmp/file"}),
            "user"
        )
        .is_err());
    let data = include_bytes!("../icons/icon.png");
    let image = upload(&store, "personal", "chart.png", data)?;
    let deck = upload(&store, "personal", "intro.pptx", b"presentation")?;
    store.call("set_preferences", json!({"assistant":true}), "user")?;
    let got = store.call("read_source_image", json!({"id":image["id"]}), "assistant")?;
    assert_eq!(got["mime_type"], "image/png");
    assert_eq!(got["data"], STANDARD.encode(data));
    let request = json!({"id":deck["id"],"page":2,"image":3});
    assert_eq!(
        store.call("read_source_image", request.clone(), "assistant")?["ready"],
        false
    );
    let mut saved = request.clone();
    saved["data"] = json!(STANDARD.encode("not an image"));
    assert!(store
        .call("save_source_image", saved.clone(), "user")
        .is_err());
    saved["data"] = json!(STANDARD.encode(data));
    store.call("save_source_image", saved, "user")?;
    assert_eq!(
        store.call("read_source_image", request, "assistant")?["data"],
        got["data"]
    );
    assert_eq!(
        store.call(
            "read_source_image",
            json!({"id":deck["id"],"page":2,"image":2}),
            "assistant"
        )?["ready"],
        false
    );
    Ok(())
}

#[test]
fn stale_ocr_cannot_discard_other_picture_text() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let src = upload(&store, "personal", "slides.pptx", b"presentation")?;
    let page = |text: &str, previous: Option<&str>| {
        json!({
          "id":src["id"],"pages":[{"page":1,"locator":"Slide 1","text":text,"previous_text":previous}],"done":true
        })
    };
    store.call("index_source", page("Title", None), "user")?;
    store.call("index_source", page("Title – Chart", Some("Title")), "user")?;
    assert!(store
        .call("index_source", page("Title – Photo", Some("Title")), "user")
        .is_err());
    let result = store.call("read_source", json!({"id":src["id"]}), "user")?;
    assert_eq!(result["pages"][0]["text"], "Title – Chart");
    Ok(())
}
