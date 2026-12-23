use super::{
    projection::{Projection, Read},
    *,
};
use std::time::Duration;

fn read(p: &mut Projection, store: &Store, request: Read) -> Result<Value> {
    Ok(serde_json::from_slice(&p.read(store, request)?.unwrap().1)?)
}

#[test]
fn only_current_active_items_and_their_pictures_are_servable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let user = |action: &str, v: Value| store.call(action, v, "user");
    let deadline = user(
        "create_deadline",
        json!({"title":"Sales","due_local":"2040-02-10"}),
    )?;
    let id = deadline["id"].as_str().unwrap().to_owned();
    let img = user(
        "load_file",
        json!({"name":"Sales.png","data":STANDARD.encode(include_bytes!("../../icons/icon.png"))}),
    )?;
    let source = user(
        "load_file",
        json!({"name":"not-public.pdf","data":STANDARD.encode("Private")}),
    )?;
    let picture = img["id"].as_str().unwrap().to_owned();
    user(
        "save_document",
        json!({
            "deadline_id":id,"revision":1,
            "content":{"type":"doc","content":[{"type":"figure","attrs":{
                "id":"figure","kind":"image","title":"Sales","image":img,"data":[],"formulas":[]
            }}]}
        }),
    )?;
    user(
        "save_research_note",
        json!({"document_id":id,"title":"Unaired","body":"Hidden figures"}),
    )?;
    let sheet = user(
        "create_sheet",
        json!({"title":"Costs","deadline_id":id,"cells":{"A1":{"raw":"=2+2","format":"currency"}},"widths":{"0":198}}),
    )?;
    let sid = sheet["id"].as_str().unwrap().to_owned();
    let mut p = Projection::new(&store)?;
    let before = store.lock()?.total_changes();
    let m = read(&mut p, &store, Read::Manifest)?;
    assert_eq!(m["images"], json!([picture]));
    assert_eq!(m["documents"][0]["id"], id);
    let doc = p.read(&store, Read::Document(id.clone()))?.unwrap().1;
    assert_eq!(m["documents"][0]["hash"], digest(&doc));
    assert!(!String::from_utf8(doc)?.contains("Hidden figures"));
    assert!(p
        .read(
            &store,
            Read::Image(source["id"].as_str().unwrap().to_owned())
        )?
        .is_none());
    assert_eq!(
        digest(&p.read(&store, Read::Image(picture.clone()))?.unwrap().1),
        picture
    );
    assert_eq!(
        m["deadlines"],
        digest(&p.read(&store, Read::Deadlines)?.unwrap().1)
    );
    let missing = read(&mut p, &store, Read::Sheet(sid.clone()))?;
    assert!(missing["cells"]["A1"].get("value").is_none());
    assert_eq!(missing["widths"]["0"], 198);
    assert_eq!(before, store.lock()?.total_changes());
    user(
        "cache_sheet_values",
        json!({"id":sid,"revision":1,"values":{"A1":4}}),
    )?;
    let cached = read(&mut p, &store, Read::Manifest)?;
    let values = p.read(&store, Read::Sheet(sid.clone()))?.unwrap().1;
    assert_eq!(cached["sheets"][0]["hash"], digest(&values));
    assert_ne!(m["sheets"][0]["hash"], cached["sheets"][0]["hash"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&values)?["cells"]["A1"]["value"],
        4
    );

    let standalone = user("create_document", json!({"title":"Standalone"}))?;
    user(
        "update_deadline",
        json!({"id":id,"revision":deadline["revision"],"status":"completed"}),
    )?;
    assert!(p.read(&store, Read::Image(picture))?.is_none());
    assert!(p.read(&store, Read::Sheet(sid))?.is_none());
    assert!(p.read(&store, Read::Document(id))?.is_none());
    let final_state = read(&mut p, &store, Read::Manifest)?;
    assert_eq!(final_state["documents"][0]["id"], standalone["id"]);
    assert_eq!(final_state["documents"].as_array().unwrap().len(), 1);
    assert_eq!(final_state["sheets"], json!([]));
    assert_eq!(read(&mut p, &store, Read::Deadlines)?, json!([]));
    Ok(())
}

#[test]
fn snapshot_identity_changes_after_restore() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(dir.path())?;
    let mut p = Projection::new(&store)?;
    let before = read(&mut p, &store, Read::Manifest)?;
    let backup = store.call("create_backup", json!({}), "user")?;
    store.call("create_sheet", json!({"title":"Transient"}), "user")?;
    assert_eq!(
        read(&mut p, &store, Read::Manifest)?["sheets"][0]["title"],
        "Transient"
    );
    store.call("restore_backup", json!({"name":backup["name"]}), "user")?;
    let restored = read(&mut p, &store, Read::Manifest)?;
    assert_ne!(restored["workspace_epoch"], before["workspace_epoch"]);
    assert_eq!(restored["sheets"], json!([]));
    Ok(())
}

// A loopback-only server under cfg(test) exercises the same TLS, pairing,
// authentication, expiry, persistence and revocation paths as the desktop.
#[test]
fn tls_access_requires_approval_and_survives_restart_until_revoked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::open(dir.path())?);
    let phone = Phone::new(store.clone());
    assert_eq!(phone.command("phone_status", &json!({}))?["enabled"], false);
    assert!(store.call("phone_status", json!({}), "user").is_err());
    let before = store.lock()?.total_changes();
    let enabled = phone.command("phone_enable", &json!({"enabled":true}))?;
    ensure!(enabled["error"].is_null(), "{}", enabled["error"]);
    let invitation = phone.command("phone_pair", &json!({}))?;
    let cert = lock(&phone.access)?.config.cert.clone();
    assert_eq!(invitation["pairing"]["pin"], digest(&cert));
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .resolve("tauris.local", ([127, 0, 0, 1], PORT).into())
        .tls_certs_merge([reqwest::Certificate::from_der(&cert)?])
        .build()?;
    let base = format!("https://tauris.local:{PORT}/phone/v1");
    let token = "a".repeat(64);
    let post = |code: &Value| {
        client
            .post(format!("{base}/pair"))
            .header("content-type", "application/json")
            .body(json!({"code":code,"name":"Android","token":token}).to_string())
            .send()
            .map(|r| r.status().as_u16())
    };
    let get = |path: &str| client.get(format!("{base}/{path}")).bearer_auth(&token);
    let code = &invitation["pairing"]["code"];
    assert_eq!(post(code)?, 202);
    lock(&phone.access)?.invitation.as_mut().unwrap().expires = 0;
    assert_eq!(post(code)?, 403);
    let next = phone.command("phone_pair", &json!({}))?;
    let code = &next["pairing"]["code"];
    assert_eq!(post(code)?, 202);
    assert_eq!(get("manifest").send()?.status(), 401);
    let status = phone.command("phone_status", &json!({}))?;
    assert_eq!(status["pending"]["name"], "Android");
    let args = json!({"id":status["pending"]["id"]});
    phone.command("phone_approve", &args)?;
    assert_eq!(post(code)?, 200);
    assert_eq!(get("manifest").send()?.status(), 200);
    assert_eq!(
        get("manifest")
            .header("origin", "https://example.org")
            .send()?
            .status(),
        403
    );
    assert_eq!(get("settings").send()?.status(), 404);
    assert_eq!(
        client
            .post(format!("{base}/deadlines"))
            .bearer_auth(&token)
            .send()?
            .status(),
        405
    );
    assert!(!fs::read_to_string(dir.path().join(ACCESS_FILE))?.contains(&token));
    drop(phone);
    let phone = Phone::new(store.clone());
    assert_eq!(get("deadlines").send()?.status(), 200);
    phone.command("phone_revoke", &args)?;
    assert_eq!(get("manifest").send()?.status(), 401);
    phone.command("phone_enable", &json!({"enabled":false}))?;
    assert!(get("manifest").send().is_err());
    assert_eq!(before, store.lock()?.total_changes());
    Ok(())
}
