//! Exercise the cold-start and dashboard reads through the app's store.
use anyhow::Result;
use serde_json::{json, Value};
use tauris::Store;

#[test]
fn bootstrap_respects_theme_focus_counts_visibility_and_mcp_boundaries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let call = |action: &str, args: Value| db.call(action, args, "user");
    let shell = call("get_bootstrap", json!({}))?;
    assert!(shell["theme"].is_null() && shell["focus"].is_null() && shell["today"].is_null());
    assert!(shell["projects"][0].get("item_count").is_none());
    assert!(shell.get("path").is_none());
    let empty = call("get_today", json!({"today":"2096-02-29"}))?;
    assert_eq!(empty["initialized"], false);
    assert_eq!(empty["items"], json!([]));
    assert!(empty["recent"].is_null());
    assert!(call("get_today", json!({"today":"2099-02-29"})).is_err());

    call("set_preferences", json!({"theme":"dark","assistant":true}))?;
    for action in ["get_bootstrap", "get_today"] {
        assert!(db
            .call(action, json!({"today":"2096-02-29"}), "assistant")
            .is_err());
    }
    let observer = call("save_project", json!({"name":"Observer","color":"#263441"}))?;
    call("save_project", json!({"name":"Spare","color":"#112233"}))?;
    let task = call(
        "create_deadline",
        json!({"title":"Thesis","due_local":"2096-02-29"}),
    )?;
    call(
        "save_research_note",
        json!({"document_id":task["id"],"title":"Sources"}),
    )?;
    call(
        "add_project_item",
        json!({"project_id":observer["id"],"kind":"document","id":task["id"]}),
    )?;
    let sheet = call(
        "create_sheet",
        json!({"title":"Survey","deadline_id":task["id"]}),
    )?;
    for (kind, id) in [("document", &task["id"]), ("sheet", &sheet["id"])] {
        call(
            "create_issue",
            json!({
                "kind":kind,"file_id":id,"file_revision":1,"body":"Review the estimates."
            }),
        )?;
    }
    call("set_focus", json!({"kind":"document","id":task["id"]}))?;
    let check_counts = || -> Result<Value> {
        let boot = call("get_bootstrap", json!({"counts":true}))?;
        assert_eq!(boot["theme"], "dark");
        assert_eq!(
            boot["projects"],
            call("get_context", json!({}))?["projects"]
        );
        for p in boot["projects"].as_array().unwrap() {
            let project = call("read_project", json!({"project_id":p["id"]}))?;
            assert_eq!(p["item_count"], project["total"]);
        }
        Ok(boot["focus"].clone())
    };
    assert_eq!(check_counts()?["id"], task["id"]);
    call(
        "update_deadline",
        json!({"id":task["id"],"revision":1,"status":"trashed"}),
    )?;
    assert!(check_counts()?.is_null());
    let after = call(
        "get_today",
        json!({"today":"2096-02-29","resume":task["id"]}),
    )?;
    assert_eq!(after["initialized"], false);
    assert!(after["recent"].is_null());
    assert!(
        db.call("get_context", json!({}), "assistant")?["projects"][0]
            .get("item_count")
            .is_none()
    );
    Ok(())
}

#[test]
fn today_matches_calendar_reminders_sessions_and_the_visible_month() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Store::open(dir.path())?;
    let call = |action: &str, args: Value| db.call(action, args, "user");
    call("save_project", json!({"name":"Field","color":"#263441"}))?;
    let deadline = |due: &str, project: &str| {
        call(
            "create_deadline",
            json!({
                "title":format!("Study {due}"),"due_local":due,"project":project,"timezone":"UTC"
            }),
        )
    };
    // Leap February 2096 spans Monday Jan 30 through Sunday Mar 4.
    for day in [
        "2096-01-29",
        "2096-01-30",
        "2096-02-01",
        "2096-02-02",
        "2096-02-03",
        "2096-02-04",
        "2096-02-29",
        "2096-03-04",
        "2096-03-05",
    ] {
        deadline(day, "Personal")?;
    }
    let selected = deadline("2096-02-29T23:59", "Field")?;
    let session = call(
        "schedule_work_session",
        json!({
            "deadline_id":selected["id"],"start":"2096-02-27T23:00:00Z","end":"2096-03-01T21:00:00Z"
        }),
    )?;
    let args = json!({"today":"2096-02-29","resume":selected["id"]});
    let result = call("get_bootstrap", args.clone())?;
    let today = &result["today"];
    assert_eq!(*today, call("get_today", args.clone())?);
    assert_eq!(today["initialized"], true);
    assert_eq!(today["month"], "2096-02-01");
    assert_eq!(today["recent"], selected);
    assert_eq!(today["items"], call("list_deadlines", json!({"limit":8}))?);
    assert_eq!(today["alarms"], call("list_reminders", json!({"limit":4}))?);
    assert_eq!(today["sessions"], json!([session]));
    assert_eq!(today["dots"]["2096-02-29"], "#263441");
    assert_eq!(today["dots"]["2096-01-30"], "#167768");
    assert_eq!(today["dots"]["2096-03-04"], "#167768");
    assert!(today["dots"].get("2096-01-29").is_none());
    assert!(today["dots"].get("2096-03-05").is_none());

    let march = call(
        "get_today",
        json!({"today":"2096-02-29","month":"2096-03-01","dots_only":true}),
    )?;
    assert_eq!(march["dots"]["2096-03-05"], "#167768");
    assert!(march.get("items").is_none());
    call(
        "update_deadline",
        json!({"id":selected["id"],"status":"completed","revision":1}),
    )?;
    let fallback = call("get_today", args)?;
    assert_eq!(fallback["dots"]["2096-02-29"], "#167768");
    assert_eq!(
        fallback["recent"],
        call("list_deadlines", json!({"sort":"recent","limit":1}))?[0]
    );
    Ok(())
}

// Reproduce locally with cargo test --test startup -- --ignored --nocapture.
// Timings cover the store and JSON construction, excluding IPC and WebView.
#[test]
#[ignore = "large workspace startup timings"]
fn dashboard_cost_with_many_projects_and_a_dense_month() -> Result<()> {
    use std::time::Instant;
    let dir = tempfile::tempdir()?;
    drop(Store::open(dir.path())?);
    let db = rusqlite::Connection::open(dir.path().join("tauris.db"))?;
    db.execute_batch(
        "BEGIN;
        CREATE TEMP TABLE ids(n INTEGER PRIMARY KEY);
        INSERT INTO ids WITH RECURSIVE numbers(i) AS (
            VALUES(0) UNION ALL SELECT i+1 FROM numbers WHERE i<49999
        ) SELECT i FROM numbers;
        INSERT INTO projects SELECT 'p'||n,'Fieldwork '||n,'#265838' FROM ids WHERE n<1000;
        INSERT INTO deadlines(id,title,description,project_id,due_local,timezone,status,priority,
            word_target,revision,reminders,updated_at)
        SELECT 'd'||n,'Study '||n,'','p'||(n%1000),date('2096-02-01','+'||(n%29)||' days'),
            'UTC','open','normal',0,1,'[]','2026-03-25T00:00:00Z' FROM ids WHERE n<10000;
        INSERT INTO documents(id,deadline_id,revision,updated_at,title,project_id)
        SELECT id,id,1,updated_at,title,project_id FROM deadlines;
        INSERT INTO research_notes(seq,id,deadline_id,revision,evidence_id,updated_at,document_id,project_id)
        SELECT n,'n'||n,'d'||(n%10000),1,'e'||n,'2026-03-25T00:00:00Z','d'||(n%10000),'p'||(n%1000) FROM ids;
        INSERT INTO evidence_revisions(id,note_id,snapshot)
        SELECT evidence_id,id,json_object('id',id,'revision',1,'title','Observation') FROM research_notes;
        INSERT INTO research_fts(rowid,title,details) SELECT seq,'Observation','Field data' FROM research_notes;
        COMMIT;"
    )?;
    drop(db);
    let db = Store::open(dir.path())?;
    let sample = |label: &str, args: Value| -> Result<Value> {
        let mut elapsed = [0.; 20];
        let mut data = Value::Null;
        for duration in &mut elapsed {
            let start = Instant::now();
            data = db.call("get_bootstrap", args.clone(), "user")?;
            *duration = start.elapsed().as_secs_f64() * 1000.;
        }
        elapsed.sort_by(f64::total_cmp);
        println!(
            "{label:24} p50 {:6.2} ms, p95 {:6.2} ms",
            elapsed[9], elapsed[18]
        );
        Ok(data)
    };
    let first = sample("Today, no prior draft", json!({"today":"2096-02-02"}))?;
    assert_eq!(first["today"]["dots"].as_object().unwrap().len(), 29);
    assert_eq!(first["projects"].as_array().unwrap().len(), 1001);
    let resume = sample(
        "Today, saved position",
        json!({"today":"2096-02-02","resume":"d8888"}),
    )?;
    assert_eq!(resume["today"]["recent"]["id"], "d8888");
    let total = |data: &Value| {
        data["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["item_count"].as_i64().unwrap())
            .sum::<i64>()
    };
    assert_eq!(
        total(&sample("Project counts", json!({"counts":true}))?),
        70000
    );
    db.call(
        "update_deadline",
        json!({"id":"d8888","status":"trashed","revision":1}),
        "user",
    )?;
    assert_eq!(
        total(&sample("Counts excluding trash", json!({"counts":true}))?),
        69993
    );
    Ok(())
}
