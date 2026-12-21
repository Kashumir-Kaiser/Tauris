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
fn patched_sqlite_restores_a_v3_workspace_with_searchable_notes() -> Result<()> {
    // Guard the actual runtime library, including builds where the linker
    // could substitute an older system SQLite for the bundled copy.
    assert!(
        rusqlite::version_number() >= 3_054_001,
        "SQLite {}",
        rusqlite::version()
    );
    let dir = tempfile::tempdir()?;
    let database = dir.path().join("tauris.db");
    rusqlite::Connection::open(&database)?
        .execute_batch(include_str!("fixtures/workspace-v3.sql"))?;
    let store = Store::open(dir.path())?;
    let backups = store.call("list_backups", json!({}), "user")?;
    let name = &backups[0];
    let snapshot = dir
        .path()
        .join("backups")
        .join(name.as_str().context("missing snapshot")?)
        .join("tauris.db");
    let before = fs::read(&snapshot)?;
    deadline(&store, "After upgrade")?;
    restore(&store, name)?;
    assert_eq!(fs::read(&snapshot)?, before);
    drop(store);

    let store = Store::open(dir.path())?;
    let tasks = store.call("list_deadlines", json!({}), "user")?;
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["title"], "Results $ACME");
    let notes = store.call("list_notes", json!({"query":"margins"}), "user")?;
    assert_eq!(notes[0]["title"], "Annual report");
    assert_eq!(notes[0]["document_id"], tasks[0]["document_id"]);
    let search = store.call("search_workspace", json!({"query":"revenue"}), "user")?;
    assert_eq!(search[0]["deadline_id"], tasks[0]["id"]);
    let point = store.call("protect_now", json!({}), "user")?;
    let preview = store.call(
        "preview_point",
        json!({"sequence":point["sequence"]}),
        "user",
    )?;
    assert_eq!(preview["counts"]["notes"], 1);
    Ok(())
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
    // Simulate an old upload. Scheduled cleanup must keep files used only by
    // historical evidence even when the newest note dropped its attachment.
    fs::File::options()
        .write(true)
        .open(destination.path().join("attachments").join(&hash))?
        .set_modified(SystemTime::now() - Duration::from_secs(40 * 86_400))?;
    drop(app);

    let app = Store::open(destination.path())?;
    app.run_maintenance()?;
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

#[test]
fn startup_and_reminders_never_copy_and_a_failed_backup_never_purges() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Store::open(dir.path())?;
    let task = deadline(&app, "Old draft")?;
    write(
        &app,
        "update_deadline",
        json!({"id":task,"revision":1,"status":"trashed"}),
    )?;
    let attachment = attach(&app, "notes.pdf")?;
    let file = dir
        .path()
        .join("attachments")
        .join(attachment["id"].as_str().unwrap());
    drop(app);
    let path = dir.path().join("tauris.db");
    rusqlite::Connection::open(&path)?.execute_batch(
        "UPDATE deadlines SET trashed_at=1;
         INSERT INTO operation_receipts VALUES('old','old','{}','2001-01-01');",
    )?;
    let rows = |db: &Path| -> Result<i64> {
        let read =
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(read.query_row(
            "SELECT (SELECT count(*) FROM deadlines) +
            (SELECT count(*) FROM operation_receipts) + (SELECT count(*) FROM attachments)",
            [],
            |r| r.get(0),
        )?)
    };
    fs::write(&file, b"Damaged file")?;
    let app = Store::open(dir.path())?;
    app.dispatch(&|_, _| true)?;
    let settings = || app.call("get_settings", json!({}), "user");
    let backups = || app.call("list_backups", json!({}), "user");
    let mut events = app.subscribe();
    assert!(settings()?["backup_error"].is_null());
    assert_eq!(rows(&path)?, 3);
    assert_eq!(backups()?, json!([]));
    assert!(app.run_maintenance().is_err());
    assert_eq!(events.try_recv()?["action"], "backup_changed");
    assert!(settings()?["backup_error"]
        .as_str()
        .unwrap()
        .contains("attachment"));
    assert_eq!(rows(&path)?, 3);
    assert_eq!(backups()?, json!([]));
    fs::write(&file, FILE)?;
    fs::File::options()
        .write(true)
        .open(&file)?
        .set_modified(SystemTime::now() - Duration::from_secs(31 * 86_400))?;
    app.run_maintenance()?;
    app.run_maintenance()?;
    assert_eq!(events.try_recv()?["action"], "backup_changed");
    assert_eq!(events.try_recv()?["action"], "refresh");
    assert!(events.try_recv().is_err());
    assert!(settings()?["backup_error"].is_null());
    assert_eq!(rows(&path)?, 0);
    assert!(!file.exists());
    let saved = backups()?;
    assert_eq!(saved.as_array().unwrap().len(), 1);
    let archive = dir.path().join("backups").join(saved[0].as_str().unwrap());
    assert_eq!(rows(&archive.join("tauris.db"))?, 3);
    assert_eq!(
        fs::read(
            archive
                .join("attachments")
                .join(attachment["id"].as_str().unwrap())
        )?,
        FILE
    );
    Ok(())
}

#[test]
fn host_worker_backs_up_without_foreground_or_notification_traffic() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Arc::new(Store::open(dir.path())?);
    let _ = deadline(&app, "Worker test")?;
    app.start_maintenance()?;
    let until = std::time::Instant::now() + Duration::from_secs(15);
    let path = dir.path().join("tauris.db");
    let observer =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    while !observer
        .prepare_cached("SELECT 1 FROM settings WHERE key='last_maintenance'")?
        .exists([])?
    {
        assert!(
            std::time::Instant::now() < until,
            "Background maintenance did not finish"
        );
        thread::sleep(Duration::from_millis(25));
    }
    let backups = app.call("list_backups", json!({}), "user")?;
    assert!(backups[0].as_str().unwrap().ends_with("-auto"));
    let weak = Arc::downgrade(&app);
    drop(app);
    while weak.strong_count() > 0 {
        assert!(
            std::time::Instant::now() < until,
            "Sleeping worker retained the workspace"
        );
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[test]
fn online_snapshots_match_their_manifests_during_uploads() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = Arc::new(Store::open(dir.path())?);
    deadline(&app, "Concurrent uploads")?;
    let barrier = Arc::new(Barrier::new(2));
    let uploader = thread::spawn({
        let store = app.clone();
        let barrier = barrier.clone();
        move || -> Result<()> {
            barrier.wait();
            for i in 0..48 {
                let bytes = format!("Research note {i}");
                write(
                    &store,
                    "load_file",
                    json!({"name":"note.txt","data":STANDARD.encode(bytes)}),
                )?;
            }
            Ok(())
        }
    });
    barrier.wait();
    app.run_maintenance()?;
    for _ in 0..3 {
        app.call("create_backup", json!({}), "user")?;
    }
    uploader.join().unwrap()?;
    let all = app.call("list_backups", json!({}), "user")?;
    assert_eq!(all.as_array().unwrap().len(), 4);
    for backup in all.as_array().unwrap() {
        let root = dir.path().join("backups").join(backup.as_str().unwrap());
        let manifest: Value = serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
        let reader = rusqlite::Connection::open_with_flags(
            root.join("tauris.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let names = reader
            .prepare("SELECT id FROM attachments ORDER BY id")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(manifest["attachments"], json!(names));
        for name in names {
            assert_eq!(
                fs::read(root.join("attachments").join(&name))?,
                fs::read(dir.path().join("attachments").join(&name))?
            );
        }
    }
    Ok(())
}
