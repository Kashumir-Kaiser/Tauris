use super::*;
use std::cell::Cell;

fn setup() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA foreign_keys=ON")?;
    init(&db)?;
    crate::writing::init(&db)?;
    Ok(db)
}

fn command(db: &Connection, action: &str, args: Value) -> Result<Value> {
    let tx = db.unchecked_transaction()?;
    let result = handle(&tx, action, &args, "user")?;
    tx.commit()?;
    Ok(result)
}

fn example(db: &Connection) -> Result<Value> {
    command(
        db,
        "create_deadline",
        json!({
            "title":"Thesis", "description":"Check appendix", "project":"Research",
            "due_local":"2099-06-28T17:00","timezone":"America/New_York"
        }),
    )
}

#[test]
fn only_the_owner_can_reopen_a_completed_deadline() -> Result<()> {
    let db = setup()?;
    let task = example(&db)?;
    let id = &task["id"];
    let update = |args: Value| handle(&db, "update_deadline", &args, "assistant");
    let completed = update(json!({"id":id,"revision":1,"status":"completed"}))?;
    for status in [
        json!("open"),
        json!("trashed"),
        json!("archived"),
        Value::Null,
    ] {
        assert!(update(json!({"id":id,"revision":2,"status":status})).is_err());
    }
    assert_eq!(get(&db, id.as_str().unwrap())?, completed);
    let reopened = command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":2,"status":"open"}),
    )?;
    assert_eq!(reopened["status"], "open");
    Ok(())
}

#[test]
fn date_only_uses_local_morning_without_a_fake_due_instant() -> Result<()> {
    let db = setup()?;
    let item = command(
        &db,
        "create_deadline",
        json!({
            "title":"Essay","due_local":"2099-01-05","timezone":"Asia/Kathmandu"
        }),
    )?;
    assert!(item["due_utc"].is_null());
    assert_eq!(item["project"], "Personal");
    assert_eq!(item["document_id"], item["id"]);
    assert_eq!(item["word_count"], 0);
    let alerts = reminders(&db, &Value::Null)?;
    assert_eq!(alerts[0]["at"], "2099-01-04T03:15:00Z");
    assert_eq!(alerts[1]["at"], "2099-01-05T03:15:00Z");
    assert_eq!(
        list(&db, &json!({"from":"2099-01-05","to":"2099-01-05"}))?,
        json!([item])
    );
    Ok(())
}

#[test]
fn reject_impossible_or_ambiguous_times_and_invalid_rules_atomically() -> Result<()> {
    let db = setup()?;
    for due in [
        "2026-03-08T02:30",
        "2026-11-01T01:30",
        "2026-02-29",
        "2026-04-09T1:30",
        "2026-04-09T00:00Z",
    ] {
        let result = command(
            &db,
            "create_deadline",
            json!({"title":"Test","due_local":due,"timezone":"America/New_York"}),
        );
        assert!(result.is_err(), "{due}");
    }
    for rule in [
        json!({"before_minutes":-1}),
        json!({"before_minutes":0,"at":"2099-01-01T00:00:00Z"}),
        json!({"at":"2099-01-01T09:00"}),
        json!({"before_minutes":i64::MAX}),
    ] {
        assert!(command(
            &db,
            "create_deadline",
            json!({"title":"Test","due_local":"2099-01-01","reminders":[rule]})
        )
        .is_err());
    }
    assert!(command(
        &db,
        "create_deadline",
        json!({"title":"Test","due_local":"2099-01-01","timezone":"Bogus"})
    )
    .is_err());
    assert_eq!(list(&db, &json!({}))?, json!([]));
    // A failure after the deadline row is inserted cannot leave orphan calendar data.
    db.execute_batch("CREATE TRIGGER fail_doc BEFORE INSERT ON documents BEGIN SELECT RAISE(ABORT,'failed'); END")?;
    assert!(example(&db).is_err());
    assert!(search(&db, "Thesis")?.is_empty());
    assert_eq!(projects(&db)?.as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn search_filter_pagination_and_revision_guard() -> Result<()> {
    let db = setup()?;
    let item = example(&db)?;
    assert_eq!(item["due_utc"], "2099-06-28T21:00:00Z");
    let id = item["id"].as_str().unwrap();
    let other = command(
        &db,
        "create_deadline",
        json!({
            "title":"The \"ore\" sample","due_local":"2099-06-28T23:59","timezone":"UTC"
        }),
    )?;
    assert_eq!(search(&db, "appendix")?[0]["deadline_id"], id);
    assert_eq!(search(&db, "\"ore\"")?[0]["deadline_id"], other["id"]);
    assert_eq!(list(&db, &json!({"query":"appendix"}))?, json!([]));
    assert_eq!(
        list(
            &db,
            &json!({"query":"esI","project":"RESEARCH","to":"2099-06-28"})
        )?,
        json!([item])
    );
    assert_eq!(
        list(
            &db,
            &json!({"query":"th","limit":1,"offset":1,"to":"2099-06-28"})
        )?,
        json!([other])
    );
    let edited = command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":1,"title":"Dissertation"}),
    )?;
    assert!(search(&db, "Thesis")?.is_empty());
    assert_eq!(search(&db, "dissert")?.len(), 1);
    assert!(command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":1,"title":"Old"})
    )
    .is_err());
    assert!(undo(&db, id, 1).is_err());
    assert_eq!(get(&db, id)?, edited);
    let project_id = projects(&db)?[1]["id"].clone();
    command(
        &db,
        "save_project",
        json!({"id":project_id,"name":"Lab","color":"#543234"}),
    )?;
    let restored = undo(&db, id, 2)?;
    assert_eq!(restored["title"], "Thesis");
    assert_eq!(restored["project"], "Lab");
    assert_eq!(restored["revision"], 3);
    assert_eq!(restored["color"], "#543234");
    Ok(())
}

#[test]
fn reschedule_replaces_relative_alerts_keeps_absolute_and_preserves_delivery() -> Result<()> {
    let db = setup()?;
    let item = example(&db)?;
    let id = &item["id"];
    let alerts = reminders(&db, &Value::Null)?;
    assert_eq!(alerts[0]["at"], "2099-06-27T21:00:00Z");
    assert_eq!(alerts[1]["at"], "2099-06-28T19:00:00Z");
    assert_eq!(
        reminders(&db, &json!({"deadline_id":id,"limit":1,"offset":1}))?,
        json!([alerts[1]])
    );
    assert_eq!(reminders(&db, &json!({"deadline_id":"absent"}))?, json!([]));
    command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":1,
        "reminders":[{"before_minutes":60},{"at":"2099-06-28T15:00:00-05:00"}]}),
    )?;
    assert_eq!(reminders(&db, &Value::Null)?.as_array().unwrap().len(), 1);
    command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":2,"due_local":"2099-06-30T17:00"}),
    )?;
    let alerts = reminders(&db, &Value::Null)?;
    assert_eq!(alerts[0]["at"], "2099-06-28T20:00:00Z");
    assert_eq!(alerts[1]["at"], "2099-06-30T20:00:00Z");
    let fired = Cell::new(0);
    let notify = |title: &str, body: &str| {
        assert_eq!(title, "Thesis");
        assert!(body.contains("2099-06-30"));
        fired.set(fired.get() + 1);
        true
    };
    let first = instant("2099-06-28T20:00:00Z")?;
    assert_eq!(dispatch_at(&db, &notify, first - 1)?, 1);
    assert_eq!(fired.get(), 0);
    assert_eq!(dispatch_at(&db, &notify, first)?, 172800);
    command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":3,"priority":"high"}),
    )?;
    dispatch_at(&db, &notify, first)?;
    assert_eq!(fired.get(), 1);
    command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":4,"status":"completed"}),
    )?;
    assert_eq!(reminders(&db, &Value::Null)?, json!([]));
    dispatch_at(&db, &notify, first + 172800000)?;
    assert_eq!(fired.get(), 1);
    Ok(())
}

#[test]
fn resume_groups_missed_alerts_and_bounds_failures() -> Result<()> {
    let db = setup()?;
    example(&db)?;
    let mut now = instant("2099-06-28T23:00:00Z")?;
    let attempts = Cell::new(0u32);
    let fail = |_: &str, _: &str| {
        attempts.set(attempts.get() + 1);
        false
    };
    for wait in [30, 60, 120, 240] {
        assert_eq!(dispatch_at(&db, &fail, now)?, wait);
        assert_eq!(dispatch_at(&db, &fail, now + 1000)?, wait - 1);
        now += wait * 1000;
    }
    dispatch_at(&db, &fail, now)?;
    dispatch_at(&db, &fail, now + 86400000)?;
    assert_eq!(attempts.get(), 5);
    assert_eq!(reminders(&db, &Value::Null)?[0]["status"], "failed");
    assert_eq!(reminders(&db, &Value::Null)?[1]["status"], "failed");
    Ok(())
}

#[test]
fn session_overlap_archive_restore_and_purge() -> Result<()> {
    let db = setup()?;
    let item = example(&db)?;
    let id = item["id"].as_str().unwrap();
    let range = json!({"from":"2099-06-15","to":"2099-06-15"});
    let session = command(
        &db,
        "schedule_work_session",
        json!({"deadline_id":id,
        "start":"2099-06-13T05:00:00Z","end":"2099-06-17T15:00:00Z"}),
    )?;
    assert_eq!(sessions(&db, &range)?, json!([session]));
    assert!(command(
        &db,
        "schedule_work_session",
        json!({"deadline_id":id,
        "start":"2099-06-13T05:00:00Z","end":"2099-06-13T04:00:00Z"})
    )
    .is_err());
    command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":1,"status":"archived"}),
    )?;
    assert_eq!(sessions(&db, &range)?, json!([]));
    assert_eq!(reminders(&db, &Value::Null)?, json!([]));
    let restored = undo(&db, id, 2)?;
    assert_eq!(restored["status"], "open");
    assert_eq!(sessions(&db, &range)?, json!([session]));
    command(
        &db,
        "update_deadline",
        json!({"id":id,"revision":3,"status":"trashed"}),
    )?;
    assert!(search(&db, "Thesis")?.is_empty());
    assert_eq!(list(&db, &json!({"status":"all"}))?, json!([]));
    assert_eq!(purge(&db)?, 0);
    db.execute("UPDATE deadlines SET trashed_at=0", [])?;
    assert_eq!(purge(&db)?, 1);
    for table in [
        "work_sessions",
        "documents",
        "document_blocks",
        "deadline_history",
        "reminder_occurrences",
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                .get::<_, i64>(0))?,
            0
        );
    }
    Ok(())
}

#[test]
fn retry_survives_restart_and_success_is_not_replayed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.db");
    let now = instant("2099-06-28T23:00:00Z")?;
    {
        let db = Connection::open(&path)?;
        init(&db)?;
        crate::writing::init(&db)?;
        example(&db)?;
        let tx = db.unchecked_transaction()?;
        assert_eq!(dispatch_at(&tx, &|_, _| false, now)?, 30);
        tx.commit()?;
    }
    let delivered = Cell::new(0);
    let notify = |_: &str, _: &str| {
        delivered.set(delivered.get() + 1);
        true
    };
    {
        let db = Connection::open(&path)?;
        let tx = db.unchecked_transaction()?;
        assert_eq!(dispatch_at(&tx, &notify, now + 29000)?, 1);
        assert_eq!(delivered.get(), 0);
        dispatch_at(&tx, &notify, now + 30000)?;
        assert_eq!(delivered.get(), 1);
        tx.commit()?;
    }
    let db = Connection::open(&path)?;
    dispatch_at(&db, &notify, now + 60000)?;
    assert_eq!(delivered.get(), 1);
    assert_eq!(reminders(&db, &Value::Null)?, json!([]));
    Ok(())
}
