//! Persistence tests using the same command boundary and on-disk databases
//! as the installed application. All files live in isolated temporary roots.
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    sync::{Arc, Barrier},
    thread,
    time::{Duration, SystemTime},
};
use tauris::Store;
use uuid::Uuid;

const FILE: &[u8] = b"%PDF-1.5\n\0\x80\xfe\xff\n%%EOF";

fn write(store: &Store, action: &str, mut args: Value) -> Result<Value> {
    args["operation_id"] = json!(Uuid::new_v4().to_string());
    store.call(action, args, "user")
}

fn deadline(store: &Store, title: &str) -> Result<Value> {
    let task = write(
        store,
        "create_deadline",
        json!({
            "title": title, "due_local": "2098-06-11T09:30", "timezone": "Europe/London"
        }),
    )?;
    Ok(task["id"].clone())
}

fn attach(store: &Store, name: &str) -> Result<Value> {
    write(
        store,
        "load_file",
        json!({"name":name, "data":STANDARD.encode(FILE)}),
    )
}

fn restore(store: &Store, name: &Value) -> Result<Value> {
    store.call("restore_backup", json!({"name":name}), "user")
}

#[test]
fn portable_backup_preserves_cited_attachment_and_pre_restore_recovery() -> Result<()> {
    let destination = tempfile::tempdir()?;
    let (archive_name, task, original, updated, hash) = {
        let source = tempfile::tempdir()?;
        let app = Store::open(source.path())?;
        write(&app, "set_preferences", json!({"assistant":true}))?;
        let task = deadline(&app, "Field research")?;
        let file = attach(&app, "notes.pdf")?;
        let hash = file["id"]
            .as_str()
            .context("missing attachment ID")?
            .to_owned();
        assert_eq!(attach(&app, "copy.pdf")?["id"], hash);

        let original = write(
            &app,
            "save_research_note",
            json!({
                "deadline_id":task,"title":"Observations","quote":"Original quotation",
                "locator":"p. 12","attachment":file
            }),
        )?;
        write(
            &app,
            "save_document",
            json!({
                "deadline_id":task,"revision":1,"order":["paragraph"],
                "blocks":[{"type":"paragraph","attrs":{"id":"paragraph"},"content":[
                    {"type":"text","text":"Evidence for my claim "},
                    {"type":"citation","attrs":{"evidence_id":original["evidence_id"],"label":"Observations"}}
                ]}]
            }),
        )?;
        // Only the older, cited snapshot retains a link to the attachment.
        let updated = write(
            &app,
            "save_research_note",
            json!({
                "deadline_id":task,"id":original["id"],"revision":original["revision"],
                "title":"Revised observations","quote":"Updated excerpt","attachment":null
            }),
        )?;

        let archive = app.call("create_backup", json!({}), "user")?;
        let src = Path::new(archive["path"].as_str().context("missing backup path")?);
        let name = archive["name"].as_str().context("missing backup name")?;
        let dst = destination.path().join("backups").join(name);
        fs::create_dir_all(dst.join("attachments"))?;
        for filename in ["manifest.json", "tauris.db"] {
            fs::copy(src.join(filename), dst.join(filename))?;
        }
        let relative = Path::new("attachments").join(&hash);
        fs::copy(src.join(&relative), dst.join(&relative))?;
        let manifest: Value = serde_json::from_slice(&fs::read(dst.join("manifest.json"))?)?;
        assert_eq!(manifest["attachments"], json!([hash]));
        (archive["name"].clone(), task, original, updated, hash)
    };

    // The source is gone. Restoring must work with the portable files alone.
    let app = Store::open(destination.path())?;
    let prior = deadline(&app, "Existing work")?;
    let receipt = restore(&app, &archive_name)?;
    // Simulate an old upload. Startup cleanup must keep files used only by
    // historical evidence even when the newest note dropped its attachment.
    fs::File::options()
        .write(true)
        .open(destination.path().join("attachments").join(&hash))?
        .set_modified(SystemTime::now() - Duration::from_secs(40 * 86_400))?;
    drop(app);

    let app = Store::open(destination.path())?;
    assert_eq!(
        app.call("get_settings", json!({}), "user")?["assistant"],
        false
    );
    assert!(app
        .call("read_document", json!({"deadline_id":task}), "assistant")
        .is_err());
    let trail = app.call("get_research_trail", json!({"deadline_id":task}), "user")?;
    assert_eq!(trail["notes"], json!([updated]));
    assert_eq!(trail["citations"][0]["evidence"], original);
    assert_eq!(trail["citations"][0]["block_id"], "paragraph");
    assert_eq!(
        app.call("read_file", json!({"id":hash}), "user")?["data"],
        STANDARD.encode(FILE)
    );
    let matches = app.call("search_workspace", json!({"query":"claim"}), "user")?;
    assert_eq!(matches[0]["deadline_id"], task);

    restore(&app, &receipt["previous"]["name"])?;
    let restored = app.call("list_deadlines", json!({}), "user")?;
    assert_eq!(restored.as_array().unwrap().len(), 1);
    assert_eq!(restored[0]["id"], prior);
    Ok(())
}

#[test]
fn invalid_snapshot_is_rejected_before_changing_live_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Store::open(dir.path())?;
    let file = attach(&app, "source.pdf")?;
    let archive = app.call("create_backup", json!({}), "user")?;
    let snapshot = Path::new(archive["path"].as_str().context("missing backup path")?);
    let saved = snapshot
        .join("attachments")
        .join(file["id"].as_str().unwrap());
    let task = deadline(&app, "Newer than backup")?;
    let before = app.call("get_activity", json!({}), "user")?;

    let rejected = || -> Result<()> {
        assert!(restore(&app, &archive["name"]).is_err());
        assert_eq!(app.call("get_activity", json!({}), "user")?, before);
        assert_eq!(
            app.call("get_deadline", json!({"id":task}), "user")?["title"],
            "Newer than backup"
        );
        assert_eq!(
            app.call("read_file", json!({"id":file["id"]}), "user")?["data"],
            STANDARD.encode(FILE)
        );
        Ok(())
    };
    fs::write(&saved, b"corrupt")?;
    rejected()?;
    fs::write(&saved, FILE)?;
    let path = snapshot.join("manifest.json");
    let manifest = fs::read(&path)?;
    let mut wrong: Value = serde_json::from_slice(&manifest)?;
    wrong["attachments"] = json!([]);
    fs::write(&path, serde_json::to_vec(&wrong)?)?;
    rejected()?;
    fs::write(&path, manifest)?;
    fs::write(snapshot.join("tauris.db"), b"partial database")?;
    rejected()?;
    Ok(())
}

#[test]
fn concurrent_saves_commit_only_one_version_and_survive_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Arc::new(Store::open(dir.path())?);
    assert!(
        Store::open(dir.path()).is_err(),
        "Two hosts must not share the writer"
    );
    let task = deadline(&app, "Essay")?;
    let barrier = Arc::new(Barrier::new(2));
    let workers = ["Orchid", "Maple"].map(|text| {
        let store = Arc::clone(&app);
        let barrier = Arc::clone(&barrier);
        let task = task.clone();
        thread::spawn(move || {
            barrier.wait();
            let result = write(
                &store,
                "save_document",
                json!({
                    "deadline_id":task,"revision":1,"order":["P"],
                    "blocks":[{"type":"paragraph","attrs":{"id":"P"},
                               "content":[{"type":"text","text":text}]}]
                }),
            );
            (text, result)
        })
    });
    let mut outcomes = workers.map(|w| w.join().expect("save worker panicked"));
    outcomes.sort_by_key(|(_, r)| r.is_err());
    let [(winner, committed), (loser, rejected)] = outcomes;
    assert_eq!(committed?["revision"], 2);
    assert!(rejected.unwrap_err().to_string().contains("conflict"));
    drop(app);
    let app = Store::open(dir.path())?;
    let draft = app.call("read_document", json!({"deadline_id":task}), "user")?;
    assert_eq!(draft["revision"], 2);
    assert_eq!(draft["content"]["content"][0]["content"][0]["text"], winner);
    assert_eq!(
        app.call("search_workspace", json!({"query":loser}), "user")?,
        json!([])
    );
    Ok(())
}

#[test]
fn assistant_receipt_is_durable_and_bound_to_original_request() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Store::open(dir.path())?;
    write(&app, "set_preferences", json!({"assistant":true}))?;
    let mut args =
        json!({"operation_id":"retry-after-launch","title":"Review","due_local":"2098-06-11"});
    let receipt = app.call("create_deadline", args.clone(), "assistant")?;
    drop(app);
    let app = Store::open(dir.path())?;
    assert_eq!(
        app.call("create_deadline", args.clone(), "assistant")?,
        receipt
    );
    args["title"] = json!("Different request");
    assert!(app.call("create_deadline", args, "assistant").is_err());
    assert_eq!(
        app.call("list_deadlines", json!({}), "user")?,
        json!([receipt])
    );
    Ok(())
}
