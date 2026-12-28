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
    let response = client
        .post(config.endpoint.clone())
        .timeout(Duration::from_secs(35))
        .bearer_auth(&config.token)
        .header("Content-Type", "application/json")
        .header("X-Tauris-Tools", "1")
        .body(body)
        .send()?;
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
            READ.contains(&name) || name == "import_source",
            "Not a live tool"
        );
        let (mut args, page) = catalog().prepare(name, self.args)?;
        let value = if name == "import_source" {
            namespace(&mut args)?;
            sources::import_cloud_source(store, args, epoch)?
        } else {
            if name == "get_operation_status" && valid_id(&args["operation_id"]) {
                namespace(&mut args)?;
            }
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
