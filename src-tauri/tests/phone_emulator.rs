// Only the explicit emulator workflow runs this test. No real user data or
// access files are used. The Android emulator maps its 10.0.2.2 to host loopback.
#![cfg(all(feature = "phone", debug_assertions))]
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::{
    env, fs,
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tauris::{phone::Phone, Store};

#[test]
#[ignore = "requires an isolated Android emulator with adb"]
fn sync_fixture() -> Result<()> {
    let control = PathBuf::from(env::var("TAURIS_EMULATOR_DIR")?);
    let temp = tempfile::tempdir()?;
    let store = Arc::new(Store::open(temp.path())?);
    let save = |op: &str, data| store.call(op, data, "user");
    let task = save(
        "create_deadline",
        json!({"title":"Quarterly review","due_local":"2040-12-31"}),
    )?;
    let image = save(
        "load_file",
        json!({"name":"Logo.png","data":STANDARD.encode(include_bytes!("../icons/icon.png"))}),
    )?;
    save(
        "save_document",
        json!({"deadline_id":task["id"],"revision":1,"content":{"type":"doc","content":[
            {"type":"paragraph","attrs":{"id":"paragraph"},"content":[{"type":"text","text":"Read the forecast."}]},
            {"type":"figure","attrs":{"id":"picture","kind":"image","title":"Logo","image":image,"data":[],"formulas":[]}}
        ]}}),
    )?;
    let sheet = save(
        "create_sheet",
        json!({"title":"Forecast","deadline_id":task["id"]}),
    )?;
    save(
        "save_sheet",
        json!({"id":sheet["id"], "deadline_id":task["id"],"title":"Forecast","revision":1,
        "cells":{"A1":{"raw":"21"},"B1":{"raw":"=A1*2","format":"currency"}},
        "values":{"A1":21,"B1":42},"widths":{"1":130}}),
    )?;
    let phone = Phone::new(store);
    let status = phone.command("phone_enable", &json!({"enabled":true}))?;
    ensure!(
        status["error"].is_null(),
        "Cannot start test server: {}",
        status["error"]
    );
    let mut pairing = phone.command("phone_pair", &json!({}))?["pairing"].take();
    pairing["host"] = json!("10.0.2.2");
    fs::write(control.join("pair.tmp"), serde_json::to_vec(&pairing)?)?;
    fs::rename(control.join("pair.tmp"), control.join("pair.json"))?;
    let start = Instant::now();
    let mut approved = false;
    while start.elapsed() < Duration::from_secs(240) {
        if control.join("done").exists() {
            break;
        }
        if !approved {
            let status = phone.command("phone_status", &json!({}))?;
            if let Some(id) = status["pending"]["id"].as_str() {
                phone.command("phone_approve", &json!({"id":id}))?;
                approved = true;
            }
        }
        thread::sleep(Duration::from_millis(150));
    }
    ensure!(approved, "No Android connection was approved");
    Ok(())
}
