//! A paired desktop makes a single outstanding HTTPS long poll. No listening
//! socket and no durable reply queue. Drop unsent replies on pause or restore.
use super::*;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

const MAX_RESULT: usize = 8 * 1024 * 1024;
const UNAVAILABLE: &str = "Live tools cannot reach the Worker. Check the connection and setup.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    action: String,
    args: Value,
}

pub(super) fn start(
    store: Arc<Store>,
    mut config: Config,
    client: Client,
) -> Result<Receiver<()>, &'static str> {
    let (wake, receiver) = sync_channel(1);
    config.endpoint.set_path("/live");
    thread::Builder::new()
        .name("cloud-tools".into())
        .spawn(move || run(&store, &config, &client, wake))
        .map_err(|_| "Could not start live cloud tools. Restart Tauris.")?;
    Ok(receiver)
}

fn identity(store: &Store) -> Result<(String, String)> {
    ensure!(store.cloud_enabled(), "Paused");
    let db = store.read_lock()?;
    let id = setting(&db, "workspace_id")?;
    let epoch = setting(&db, "workspace_epoch")?;
    let pair = (
        id.as_str().context("Missing workspace")?,
        epoch.as_str().context("Missing epoch")?,
    );
    bind(&store.dir, pair.0, pair.1)?;
    Ok((pair.0.into(), pair.1.into()))
}

fn run(store: &Store, config: &Config, client: &Client, wake: SyncSender<()>) {
    let mut retry = 1;
    let mut reply = None;
    loop {
        let Ok((id, epoch)) = identity(store) else {
            reply = None;
            thread::sleep(Duration::from_secs(2));
            continue;
        };
        let body = match reply.take() {
            Some((previous, bytes)) if previous == epoch => bytes,
            _ => serde_json::to_vec(&json!({"workspace_id":id})).unwrap(),
        };
        let request = match poll(client, config, body) {
            Ok(request) => {
                store.cloud.lock().unwrap().live_error = None;
                retry = 1;
                request
            }
            Err(_) => {
                store.cloud.lock().unwrap().live_error = Some(UNAVAILABLE);
                thread::sleep(Duration::from_secs(retry));
                retry = (retry * 2).min(30);
                continue;
            }
        };
        let Some(request) = request else {
            continue;
        };
        if !store.cloud_enabled() {
            continue;
        }
        if request.action == "ping" {
            // A fresh poll lets the Worker distinguish a live app from a
            // disconnected client whose previous request has not expired.
            continue;
        }
        if request.action == "sync" {
            let _ = wake.try_send(());
            continue;
        }
        let bytes = request.reply(store, &id, &epoch);
        reply = Some((epoch, bytes));
    }
}

fn poll(client: &Client, config: &Config, body: Vec<u8>) -> Result<Option<Request>> {
    let request = client
        .post(config.endpoint.clone())
        .timeout(Duration::from_secs(35))
        .bearer_auth(&config.token)
        .header("Content-Type", "application/json")
        .header("X-Tauris-Tools", "1")
        .header("X-Tauris-Bulk", "1");
    let request = if config.workspace {
        request.header("X-Tauris-Workspace", "1")
    } else {
        request
    };
    let response = request.body(body).send()?;
    if response.status().as_u16() == 204 {
        return Ok(None);
    }
    ensure!(response.status().as_u16() == 200, "Live tools unavailable");
    let mut bytes = Vec::new();
    response
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_BYTES, BAD_REPLY);
    let req: Request = serde_json::from_slice(&bytes)?;
    ensure!(uuid::Uuid::parse_str(&req.id).is_ok(), BAD_REPLY);
    Ok(Some(req))
}

impl Request {
    fn execute(self, store: &Store, epoch: &str) -> Result<Value> {
        let name = self.action.as_str();
        ensure!(
            READ.contains(&name)
                || name == "import_source"
                || workspace::LIVE_WRITES.contains(&name),
            "Not a live tool"
        );
        let (mut args, page) = catalog().prepare(name, self.args)?;
        if workspace::LIVE_WRITES.contains(&name) {
            namespace(&mut args)?;
        }
        let value = if name == "import_source" {
            namespace(&mut args)?;
            sources::import_cloud_source(store, args, epoch)?
        } else {
            bridge::assistant_call(store, name, &args, Some(epoch))?
        };
        Ok(mcp::structured(value, page))
    }

    fn reply(self, store: &Store, workspace: &str, epoch: &str) -> Vec<u8> {
        let id = self.id.clone();
        // Do not forward file-system or database diagnostics, or signed URLs.
        let error = match self.execute(store, epoch) {
            Ok(result) => {
                let mut reply = json!({"workspace_id":workspace,"reply":{"id":id}});
                reply["reply"]["result"] = result;
                let bytes = serde_json::to_vec(&reply).unwrap();
                if bytes.len() <= MAX_RESULT {
                    return bytes;
                }
                "Requested result exceeds 8 MiB. Request a smaller range or fewer items."
            }
            Err(_) => {
                "Tauris could not complete the request. Check the item, arguments and access."
            }
        };
        serde_json::to_vec(&json!({"workspace_id":workspace,"reply":{"id":id,"error":error}}))
            .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(action: &str, args: Value) -> Request {
        Request {
            id: uuid::Uuid::new_v4().to_string(),
            action: action.into(),
            args,
        }
    }

    #[test]
    fn live_requires_current_permission_epoch_and_typed_tool() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        assert!(identity(&store).is_err());
        store.call("set_preferences", json!({"cloud_sync":true}), "user")?;
        let (id, epoch) = identity(&store)?;
        assert!(!store.assistant_enabled());
        let read = || request("get_context", json!({}));
        assert!(read().execute(&store, "other-epoch").is_err());
        assert_eq!(
            read().execute(&store, &epoch)?["projects"][0]["id"],
            "personal"
        );
        for bad in [
            request("get_settings", json!({})),
            request("get_context", json!({"extra":true})),
            request(
                "create_entity",
                json!({"operation_id":uuid::Uuid::new_v4().to_string(),"name":"Unqueued","kind":"topic"}),
            ),
            request("read_file", json!({"path":"secret"})),
            request(
                "import_source",
                json!({"operation_id":uuid::Uuid::new_v4().to_string(),"project_id":"personal","file":{"file_id":"file","download_url":"https://bad.example/secret"}}),
            ),
        ] {
            let reply: Value = serde_json::from_slice(&bad.reply(&store, &id, &epoch))?;
            assert!(reply["reply"]["error"].is_string());
            assert!(!reply.to_string().contains("secret"));
        }
        store.call(
            "set_preferences",
            json!({"cloud_sync":false,"assistant":true}),
            "user",
        )?;
        assert!(read().execute(&store, &epoch).is_err());
        assert!(identity(&store).is_err());
        Ok(())
    }

    #[test]
    fn live_import_resumes_staged_upload_and_replays_without_signed_url_in_receipt() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.call("set_preferences", json!({"cloud_sync":true}), "user")?;
        let (_, epoch) = identity(&store)?;
        let op = uuid::Uuid::new_v4().to_string();
        let key = format!("personal\0cloud:{op}\0file-1\0");
        let stage = dir
            .path()
            .join("source-imports")
            .join(format!("{:x}", Sha256::digest(key)));
        fs::create_dir_all(&stage)?;
        let bytes = b"%PDF-1.7 test content";
        fs::write(stage.join(format!("{:x}", Sha256::digest(bytes))), bytes)?;
        let upload = |token: &str| {
            request("import_source",json!({
            "operation_id":op,"project_id":"personal","file":{
                "file_name":"sample.pdf","file_id":"file-1",
                "download_url":format!("https://files.oaiusercontent.com/file?token={token}")
            }
        })).execute(&store,&epoch)
        };
        let saved = upload("SECRET")?;
        assert_eq!(saved["name"], "sample.pdf");
        fs::remove_dir_all(stage)?;
        assert_eq!(upload("SECRET_RENEWED")?, saved);
        let receipt =
            request("get_operation_status", json!({"operation_id":op})).execute(&store, &epoch)?;
        assert!(!receipt.to_string().contains("SECRET"));
        assert_eq!(receipt["operations"][0]["result"]["id"], saved["id"]);
        assert!(!store.assistant_enabled());
        Ok(())
    }

    #[test]
    fn live_receipt_uses_bare_uuid_until_cloud_write_then_origin_disambiguates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.call(
            "set_preferences",
            json!({"cloud_sync":true,"assistant":true}),
            "user",
        )?;
        let (_, epoch) = identity(&store)?;
        let op = uuid::Uuid::new_v4().to_string();
        let input = json!({"operation_id":op,"kind":"topic","name":"Local topic"});
        let local = store.call("create_entity", input, "assistant")?;
        store.call("set_preferences", json!({"assistant":false}), "user")?;
        let read = |args| request("get_operation_status", args).execute(&store, &epoch);
        let by_id = |origin| read(json!({"operation_id":op,"origin":origin}));
        assert_eq!(by_id(None)?["operations"][0]["result"], local);
        assert_eq!(by_id(Some("cloud"))?["operations"], json!([]));
        let remote = Operation {
            action: "create_entity".into(),
            args: json!({"operation_id":op,"kind":"topic","name":"Remote topic"}),
        }
        .apply_tool(&store, &epoch)?;
        assert_eq!(by_id(None)?["operations"][0]["result"], remote);
        assert_eq!(by_id(Some("cloud"))?["operations"][0]["result"], remote);
        assert_eq!(by_id(Some("local"))?["operations"][0]["result"], local);
        assert_eq!(
            read(json!({"operation_id":format!("cloud:{op}")}))?["operations"][0]["result"],
            remote
        );
        assert!(read(json!({"group_id":"x","origin":"local"})).is_err());
        assert!(read(json!({"operation_id":op,"origin":"other"})).is_err());
        Ok(())
    }

    #[test]
    fn bulk_import_saves_linked_notes_and_replays_a_single_receipt() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.call("set_preferences", json!({"cloud_sync":true}), "user")?;
        let (_, epoch) = identity(&store)?;
        let read = |name, args| request(name, args).execute(&store, &epoch);
        let op = uuid::Uuid::new_v4().to_string();
        let input = json!({"operation_id":op,"group_id":"research","entities":[
            {"kind":"sector","name":"Industrials","project_id":"personal","note":{
                "title":"Suppliers","summary":"Follow $WIDG","tags":["watch"],
                "url":"https://example.org/filing","author":"Analyst","published":"2026-01-01",
                "locator":"Section 1","quote":"Sales grew"}},
            {"kind":"ticker","name":"Widgets","symbol":"WIDG","exchange":"NYSE",
             "aliases":["Widget Company"],"note":{"title":"Forecast","summary":"Private research"}},
            {"kind":"macro_indicator","name":"CPI"},
            {"kind":"counterparty","name":"Broker"},
            {"kind":"topic","name":"Future orders"}
        ]});
        let save = |args| {
            Operation {
                action: "bulk_create_entities".into(),
                args,
            }
            .apply_tool(&store, &epoch)
        };
        let saved = save(input.clone())?;
        assert_eq!(saved["count"], 5);
        assert_eq!(saved["items"].as_array().unwrap().len(), 5);
        assert_eq!(saved["items"][1]["name"], "Widgets");
        assert!(saved["items"][2].get("note_id").is_none());
        assert!(!saved.to_string().contains("Private research"));
        assert_eq!(save(input.clone())?, saved);
        let mut different = input;
        different["entities"][0]["name"] = json!("Other");
        assert!(save(different).is_err());
        assert_eq!(
            read("get_operation_status", json!({"operation_id":op}))?["operations"][0]["result"],
            saved
        );
        let group = read("get_operation_status", json!({"group_id":"research"}))?;
        assert_eq!(group["operations"].as_array().unwrap().len(), 1);
        assert_eq!(group["operations"][0]["action"], "bulk_create_entities");
        let rows = read("search_entities", json!({}))?;
        assert_eq!(rows["items"].as_array().unwrap().len(), 5);
        assert_eq!(
            read("search_entities", json!({"query":"Widget Company"}))?["items"][0]["id"],
            saved["items"][1]["id"]
        );
        for i in 0..2 {
            let item = &saved["items"][i];
            let tags = read(
                "list_entity_tags",
                json!({"kind":"note","id":item["note_id"]}),
            )?;
            assert!(tags["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tag| tag["id"] == item["id"] && tag["manual"] == true));
            let context = read(
                "get_entity_context",
                json!({"id":item["id"],"kind":"note","project_id":"personal"}),
            )?;
            assert!(context["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|note| note["id"] == item["note_id"]));
        }
        let note = &read("search_research", json!({"query":"Suppliers"}))?["items"][0];
        assert_eq!(note["tags"], json!(["watch"]));
        assert_eq!(note["quote"], "Sales grew");
        assert_eq!(note["summary"], "Follow $WIDG");
        assert_eq!(note["url"], "https://example.org/filing");
        assert!(!store.assistant_enabled());
        Ok(())
    }

    #[test]
    fn bulk_failure_rolls_back_prior_rows_notes_and_receipts_and_allows_corrected_retry(
    ) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.call("set_preferences", json!({"assistant":true}), "user")?;
        let run = |entities| {
            store.call(
                "bulk_create_entities",
                json!({"operation_id":"batch","entities":entities}),
                "assistant",
            )
        };
        let good =
            json!({"kind":"topic","name":"First","note":{"title":"Watch","summary":"Important"}});
        for invalid in [
            json!({"kind":"topic","name":" FIRST "}),
            json!({"kind":"ticker","name":"No symbol"}),
            json!({"kind":"sector","name":"Second","project_id":"absent"}),
            json!({"kind":"topic","name":"Second","note":{"title":"Two","summary":"  "}}),
            json!({"kind":"topic","name":"Second","note":{"title":"Two","summary":"Valid","url":"file:///bad"}}),
            json!({"kind":"topic","name":"Second","note":{"title":"Two","summary":"Valid","body":"Blocked"}}),
            json!({"kind":"topic","name":"Second","note":{"title":"Two","summary":"Valid","entity_ids":[]}}),
        ] {
            assert!(run(json!([good, invalid])).is_err(), "{invalid}");
            for action in ["search_entities", "search_research"] {
                assert_eq!(store.call(action, json!({}), "assistant")?, json!([]));
            }
            assert_eq!(
                store.call(
                    "get_operation_status",
                    json!({"operation_id":"batch"}),
                    "assistant"
                )?["operations"],
                json!([])
            );
        }
        let mut rows: Vec<Value> = (0..101)
            .map(|i| json!({"kind":"topic","name":format!("Row {i}")}))
            .collect();
        assert!(run(json!([])).is_err());
        assert!(run(json!(rows)).is_err());
        rows.pop();
        let saved = run(json!(rows))?;
        assert_eq!(saved["count"], 100);
        assert_eq!(run(json!(rows))?, saved);
        assert_eq!(
            store
                .call("search_entities", json!({"limit":100}), "assistant")?
                .as_array()
                .unwrap()
                .len(),
            100
        );
        Ok(())
    }

    #[test]
    fn offline_parent_refs_then_live_receipt_and_pagination() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.call("set_preferences", json!({"cloud_sync":true}), "user")?;
        let (_, epoch) = identity(&store)?;
        let read = |name, args| request(name, args).execute(&store, &epoch);
        let entity = uuid::Uuid::new_v4().to_string();
        let save = |action: &str, args: Value| {
            Operation {
                action: action.into(),
                args,
            }
            .apply_tool(&store, &epoch)
        };
        let e = save(
            "create_entity",
            json!({"operation_id":entity,"kind":"topic","name":"Cash"}),
        )?;
        for title in ["A", "B"] {
            save(
                "save_research_note",
                json!({"operation_id":uuid::Uuid::new_v4().to_string(),
                "title":title,"summary":"Private","entity_ids":[format!("pending:{entity}")]}),
            )?;
        }
        let page = read("search_research", json!({"limit":1}))?;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["next_offset"], 1);
        assert_eq!(page["items"][0]["summary"], "Private");
        let context = read(
            "get_entity_context",
            json!({"id":format!("pending:{entity}")}),
        )?;
        assert_eq!(context["items"].as_array().unwrap().len(), 2);
        let receipt = read("get_operation_status", json!({"operation_id":entity}))?;
        assert_eq!(receipt["operations"][0]["result"]["id"], e["id"]);
        Ok(())
    }
}
