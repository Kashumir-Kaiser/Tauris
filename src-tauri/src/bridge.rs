//! A loopback channel between the stdio child and the single local writer.
//! A random capability in a private per-user directory rotates on every launch.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};

fn socket(stream: &TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(12)))?;
    stream.set_write_timeout(Some(Duration::from_secs(12)))?;
    Ok(())
}
fn decode(stream: &mut TcpStream, limit: u64) -> Result<Value> {
    let mut line = String::new();
    BufReader::new(stream.take(limit)).read_line(&mut line)?;
    ensure!(
        line.ends_with('\n'),
        "Local connection interrupted or message too large"
    );
    Ok(serde_json::from_str(&line)?)
}
fn receive(stream: &mut TcpStream, secret: &str, store: &Store) -> Result<Value> {
    let req = decode(stream, 1024 * 1024)?;
    ensure!(req["token"] == secret, "Unauthorized");
    let action = text(&req, "action")?;
    assistant_call(store, action, &req["args"], None)
}

// Both MCP transports ask the running webview for cell calculations and
// preview rendering. Every read, including retries, rechecks its own grant.
pub(super) fn assistant_call(
    store: &Store,
    action: &str,
    args: &Value,
    epoch: Option<&str>,
) -> Result<Value> {
    let call = || store.call_scoped(action, args.clone(), "assistant", epoch);
    let mut result = call()?;
    // A client can start after a sheet was created. Ask an open app for the
    // same calculation it uses on screen, without holding either DB lock.
    if action == "read_sheet"
        && result["values_available"] == false
        && result["cells"].as_object().is_some_and(|m| !m.is_empty())
    {
        let id = text(&result, "id")?;
        let _ = store
            .changes
            .send(json!({"action":"calculate_sheet","sheet_id":id}));
        for delay in [45, 110, 220, 400] {
            std::thread::sleep(Duration::from_millis(delay));
            let ready: bool = store.read_lock()?.query_row(
                "SELECT EXISTS(SELECT 1 FROM sheet_values v JOIN sheets s
                  ON v.sheet_id=s.id AND v.revision=s.revision WHERE s.id=?)",
                [id],
                |row| row.get(0),
            )?;
            if ready {
                break;
            }
        }
        result = call()?;
    }
    if action == "read_source_image" && result["ready"] == false && !result["error"].is_string() {
        let _=store.changes.send(json!({"action":"render_source_image","id":result["id"],"page":result["page"],"image":result["image"]}));
        // Rendering is in the trusted local webview. Never hold the store lock
        // while waiting for a response, and return a retryable result if closed.
        for delay in [80, 120, 200, 400, 700, 1000, 1500, 2000, 2000] {
            std::thread::sleep(Duration::from_millis(delay));
            result = call()?;
            if result["ready"] == true || result["error"].is_string() {
                break;
            }
        }
    }
    let target = match action {
        "create_deadline" | "get_deadline" | "update_deadline" => Some(("deadline", &result["id"])),
        "read_document" => Some(("document", &result["id"])),
        "get_issue_context" | "create_issue" | "reply_to_issue" => Some(("issue", &result["id"])),
        "read_project" => Some(("project", &result["project"]["id"])),
        "create_entity" => Some(("entity", &result["id"])),
        "get_entity_context" => Some(("entity", &result["entity"]["id"])),
        "get_evidence" | "save_research_note" => Some(("note", &result["id"])),
        "import_source" | "read_source" | "get_source_passage" => Some(("source", &result["id"])),
        "create_sheet" | "read_sheet" => Some(("sheet", &result["id"])),
        _ => None,
    };
    if let Some((kind, Value::String(id))) = target {
        let mut url = match std::env::var("TAURIS_WEB_ORIGIN") {
            Ok(origin) if epoch.is_none() => format!("{origin}/#{kind}/{id}"),
            _ => format!("tauris://{kind}/{id}"),
        };
        if kind == "source" {
            let anchor = if action == "get_source_passage" {
                &result["source_anchor"]
            } else {
                &result["pages"][0]
            };
            if anchor["page"].as_u64().is_some() {
                let fields = ["page", "paragraph", "start", "end", "start_ms", "end_ms"]
                    .into_iter()
                    .filter_map(|key| anchor[key].as_u64().map(|v| format!("{key}={v}")))
                    .collect::<Vec<_>>()
                    .join("&");
                url.push('?');
                url.push_str(&fields);
            }
        }
        result["workspace_url"] = json!(url);
    }
    Ok(result)
}

/// Return true only on the initial Windows cloud enrollment so the app
/// can register background sync at login without overriding later choices.
pub fn start_bridge(store: Arc<Store>) -> Result<bool> {
    let start_at_login = cloud::start(store.clone());
    if store.cloud.lock().unwrap().configured && !store.assistant_enabled() {
        // Cloud uses outbound HTTPS only. Defer even the loopback listener
        // until the owner explicitly enables a local adapter.
        let _ = fs::remove_file(store.dir.join("bridge.json"));
        *store.pending_bridge.lock().unwrap() = Some(Arc::downgrade(&store));
    } else {
        start_local(store)?;
    }
    Ok(start_at_login)
}

pub(super) fn start_pending(store: &Store) -> Result<()> {
    let mut pending = store.pending_bridge.lock().unwrap();
    if let Some(host) = pending.as_ref() {
        start_local(host.upgrade().context("Tauris is shutting down")?)?;
        *pending = None;
    }
    Ok(())
}

fn start_local(store: Arc<Store>) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let token = uuid::Uuid::new_v4().to_string();
    let mut info = tempfile::NamedTempFile::new_in(&store.dir)?;
    serde_json::to_writer(&mut info, &json!({"port":port,"token":token}))?;
    info.persist(store.dir.join("bridge.json"))?;
    std::thread::Builder::new()
        .name("mcp-bridge".into())
        .spawn(move || {
            let workers = Arc::new(());
            for mut stream in listener.incoming().flatten() {
                // Bound parallel requests so a slow preview cannot stall unrelated work.
                if Arc::strong_count(&workers) > 8 {
                    continue;
                }
                let permit = workers.clone();
                let store = store.clone();
                let token = token.clone();
                std::thread::spawn(move || {
                    let _guard = permit;
                    if socket(&stream).is_err() {
                        return;
                    }
                    let reply = match receive(&mut stream, &token, &store) {
                        Ok(result) => json!({"result":result}),
                        Err(e) => json!({"error":e.to_string()}),
                    };
                    let _ = writeln!(stream, "{reply}");
                });
            }
        })?;
    Ok(())
}

pub fn remote_call(action: &str, args: Value) -> Result<Value> {
    let info: Value = serde_json::from_slice(
        &fs::read(data_dir().join("bridge.json"))
            .context("Start Tauris first and enable MCP access in Settings")?,
    )?;
    let port = u16::try_from(info["port"].as_u64().context("Invalid bridge port")?)?;
    let mut stream =
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).context("Tauris is not running")?;
    socket(&stream)?;
    writeln!(
        stream,
        "{}",
        json!({"token":info["token"],"action":action,"args":args})
    )?;
    let mut response = decode(&mut stream, 32 * 1024 * 1024)?;
    if let Some(err) = response["error"].as_str() {
        bail!("{err}")
    }
    Ok(response["result"].take())
}
