//! Opt in with `cargo test --test performance -- --ignored --nocapture`.
//! Set TAURIS_PERF_QUICK=1 for a smaller fixture. All samples use the real
//! command service in an isolated temporary directory, excluding UI and IPC.
use anyhow::Result;
use chrono::{Duration, NaiveDate};
use serde_json::{json, Value};
use std::time::Instant;
use tauris::Store;

fn sample(label: &str, budget_ms: f64, mut run: impl FnMut(usize) -> Result<()>) -> Result<bool> {
    let mut times = Vec::with_capacity(40);
    for i in 0..40 {
        let start = Instant::now();
        run(i)?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let p95 = times[37]; // nearest rank of 40 samples
    println!(
        "{label:25} p50 {:7.2} ms, p95 {p95:7.2} ms (target < {budget_ms} ms)",
        times[19]
    );
    Ok(p95 < budget_ms)
}

#[test]
#[ignore = "full local workspace latency benchmark"]
fn workspace_latency() -> Result<()> {
    let quick = std::env::var("TAURIS_PERF_QUICK").as_deref() == Ok("1");
    let count = if quick { 100 } else { 10_000 };
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let call = |action: &str, args: Value| store.call(action, args, "user");
    let day = NaiveDate::from_ymd_opt(2091, 1, 1).unwrap();
    let start = Instant::now();
    let mut ids = Vec::with_capacity(count);
    let mut create = |i: usize| -> Result<()> {
        let date = day + Duration::days((i % 1825) as i64);
        let record = call(
            "create_deadline",
            json!({
                "operation_id":format!("deadline-{i}"),"title":format!("Study {i} on region{}",i%50),
                "project":format!("Course {}",i%12),"due_local":format!("{date}T16:30"),"timezone":"UTC"
            }),
        )?;
        ids.push(record["id"].as_str().unwrap().to_owned());
        Ok(())
    };
    for i in 0..count - 40 {
        create(i)?;
    }
    let mut passed = sample("Create deadline", 100.0, |i| create(count - 40 + i))?;
    println!(
        "Created {count} deadlines in {:.2}s",
        start.elapsed().as_secs_f64()
    );
    for i in 0..count * 5 {
        call(
            "save_research_note",
            json!({
                "operation_id":format!("note-{i}"),"title":format!("Field notes {i} for region{}",i%50),
                "deadline_id":ids[i%count],"body":"Observations gathered along the seasonal shoreline.",
                "quote":"We observed a small decline in the water level.","locator":format!("page {i}")
            }),
        )?;
    }

    let order: Vec<_> = (0..300).map(|i| format!("p{i}")).collect();
    let block = |i: usize, serial: usize| {
        json!({
            "type":"paragraph","attrs":{"id":order[i]},
            "content":[{"type":"text","text":format!("{}result{serial}","observation ".repeat(99))}]
        })
    };
    let blocks: Vec<_> = (0..300).map(|i| block(i, 0)).collect();
    let mut saved = call(
        "save_document",
        json!({
            "operation_id":"full-draft","deadline_id":ids[0],"revision":1,
            "content":{"type":"doc","content":blocks}
        }),
    )?;
    assert_eq!(saved["word_count"], 30_000);
    println!(
        "Ready with {} notes and 30,000 words in {:.2}s",
        count * 5,
        start.elapsed().as_secs_f64()
    );
    passed &= sample("Calendar (42 days)", 100.0, |i| {
        let from = day + Duration::days((if quick { i } else { i * 31 }) as i64);
        let to = from + Duration::days(41);
        let rows = call(
            "list_deadlines",
            json!({"from":from.to_string(),"to":to.to_string(),"limit":1000}),
        )?;
        assert!(rows[0]["id"].is_string());
        Ok(())
    })?;
    passed &= sample("Read deadline", 100.0, |i| {
        let id = &ids[(i * 113) % count];
        assert_eq!(call("get_deadline", json!({"id":id}))?["id"], *id);
        Ok(())
    })?;
    passed &= sample("Workspace search", 150.0, |i| {
        let hits = call(
            "search_workspace",
            json!({"query":format!("region{}",i+10)}),
        )?;
        assert!(hits.as_array().unwrap().iter().any(|r| r["kind"] == "note"));
        Ok(())
    })?;
    passed &= sample("Notes per deadline", 100.0, |i| {
        let notes = call("list_notes", json!({"deadline_id":ids[i]}))?;
        assert_eq!(notes.as_array().unwrap().len(), 5);
        Ok(())
    })?;
    passed &= sample("Read 30k-word draft", 100.0, |_| {
        let doc = call("read_document", json!({"deadline_id":ids[0]}))?;
        assert_eq!(doc["word_count"], 30_000);
        Ok(())
    })?;
    passed &= sample("Save changed paragraph", 100.0, |i| {
        saved = call(
            "save_document",
            json!({
                "operation_id":format!("edit-{i}"),"deadline_id":ids[0],"revision":saved["revision"],
                "order":order,"blocks":[block(i,i+1)]
            }),
        )?;
        assert_eq!(saved["word_count"], 30_000);
        Ok(())
    })?;
    assert!(passed, "One or more p95 targets were missed");
    Ok(())
}
