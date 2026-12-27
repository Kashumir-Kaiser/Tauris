//! Optional outbound-only Cloudflare sync. Nothing from a local file, draft,
//! sheet or tool response belongs in the wire format, even on errors.
use super::*;
#[cfg(windows)]
mod windows;
use reqwest::{blocking::Client, redirect::Policy, Url};
use serde::Deserialize;
use std::{env, io::Read, sync::Arc, thread, time::Duration};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 5000;
const CONFIG_ERROR: &str = "Check TAURIS_CLOUD_URL and TAURIS_CLOUD_TOKEN, then restart Tauris.";
const NETWORK_ERROR: &str = "Could not reach the Tauris Worker. Check its URL and connection.";
const BAD_REPLY: &str = "Unexpected sync response. Check the deployed Worker version.";
const TOO_LARGE: &str =
    "Cloud sync exceeds 5,000 deadlines or 2 MiB. No partial snapshot was sent.";
const RESTORED: &str =
    "Workspace changed. Review the remote queue before pairing this workspace again.";

#[derive(Default)]
pub(super) struct Status {
    pub(super) configured: bool,
    last_sync: Option<i64>,
    error: Option<&'static str>,
}

pub(super) fn status(store: &Store) -> Value {
    let s = store.cloud.lock().unwrap();
    json!({"configured":s.configured, "enabled":s.configured && store.cloud_enabled(),
           "last_sync":s.last_sync, "error":s.error})
}

struct Config {
    endpoint: Url,
    token: String,
}

impl Config {
    fn new(url: &str, token: String) -> Option<Self> {
        let mut endpoint = Url::parse(url).ok()?;
        if endpoint.scheme() != "https"
            || endpoint.host().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.path() != "/"
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !(32..=512).contains(&token.len())
            || !token.bytes().all(|b| b.is_ascii_graphic())
        {
            return None;
        }
        endpoint.set_path("/sync");
        Some(Self { endpoint, token })
    }

    fn send(&self, client: &Client, body: Vec<u8>) -> Result<Reply, &'static str> {
        let reply = client
            .post(self.endpoint.clone())
            .bearer_auth(&self.token)
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .map_err(|_| NETWORK_ERROR)?;
        match reply.status().as_u16() {
            200 => {}
            400 => {
                return Err("The Worker rejected the sync data. Check its version and migrations.")
            }
            401 | 403 => return Err("The Worker rejected the desktop sync token."),
            409 => {
                return Err("The Worker needs a full snapshot or is paired with another workspace.")
            }
            413 => return Err(TOO_LARGE),
            _ => return Err(NETWORK_ERROR),
        }
        let mut bytes = Vec::new();
        reply
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| NETWORK_ERROR)?;
        if bytes.len() > MAX_BYTES {
            return Err(BAD_REPLY);
        }
        serde_json::from_slice(&bytes).map_err(|_| BAD_REPLY)
    }
}

pub(super) fn start(store: Arc<Store>) -> bool {
    // A user-wide variable must never silently enroll test or alternate workspaces.
    let target = env::var_os("TAURIS_CLOUD_WORKSPACE").map(PathBuf::from);
    if target
        .as_ref()
        .is_some_and(|p| !p.is_absolute() || *p != store.dir)
        || (target.is_none() && env::var_os("TAURIS_DATA_DIR").is_some())
    {
        return false;
    }
    let (url, token) = (env::var("TAURIS_CLOUD_URL"), env::var("TAURIS_CLOUD_TOKEN"));
    let (config, report) = if url.is_err() && token.is_err() {
        #[cfg(not(windows))]
        return false;
        #[cfg(windows)]
        match windows::load(&store) {
            Ok(Some((config, path))) => (config, Some(path)),
            Ok(None) => return false,
            Err(_) => {
                store.cloud.lock().unwrap().error = Some(
                    "Could not load your Windows pairing. Check the workspace and rerun setup.",
                );
                return false;
            }
        }
    } else {
        let Some(config) = Config::new(&url.unwrap_or_default(), token.unwrap_or_default()) else {
            store.cloud.lock().unwrap().error = Some(CONFIG_ERROR);
            return false;
        };
        (config, None)
    };
    store.cloud.lock().unwrap().configured = true;
    let enroll = report.is_some() && env::var("TAURIS_CLOUD_ENROLL").as_deref() == Ok("1");
    let Ok(start_at_login) = prepare_access(&store, enroll) else {
        store.cloud.lock().unwrap().error = Some(RESTORED);
        return false;
    };
    let worker = store.clone();
    if thread::Builder::new()
        .name("cloud-sync".into())
        .spawn(move || run(&worker, config, report))
        .is_err()
    {
        store.cloud.lock().unwrap().error = Some("Could not start desktop sync. Restart Tauris.");
        return false;
    }
    start_at_login
}

// An existing v1 binding used the local MCP switch for both permissions.
// Copy that choice once, before any local switch changes can affect it.
// Only an explicit Windows setup switches a workspace to cloud-only mode.
fn prepare_access(store: &Store, enroll: bool) -> Result<bool> {
    let bound = store.dir.join("cloud-binding.json").try_exists()?;
    if !bound && !enroll {
        return Ok(false);
    }
    let db = store.read_lock()?;
    let previous = setting(&db, "cloud_sync")?.as_bool();
    let workspace = setting(&db, "workspace_id")?;
    let epoch = setting(&db, "workspace_epoch")?;
    drop(db);
    let id = workspace.as_str().context("Missing workspace")?;
    let epoch = epoch.as_str().context("Missing workspace epoch")?;
    if bound {
        // Never adjust preferences or adopt a previous queue after a restore.
        bind(&store.dir, id, epoch)?;
        if previous.is_some() && (!enroll || !store.assistant_enabled()) {
            return Ok(false);
        }
    }
    let enabled = previous.unwrap_or(!bound || store.assistant_enabled());
    let mut prefs = json!({"cloud_sync":enabled,"workspace_epoch":epoch});
    if enroll {
        prefs["assistant"] = json!(false);
    }
    store.call("set_preferences", prefs, "user")?;
    if !bound {
        bind(&store.dir, id, epoch)?;
    }
    Ok(enroll && enabled && (!bound || previous.is_none()))
}

fn report_state(path: &Path, state: &str) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Invalid path")?)?;
    serde_json::to_writer(&mut file, &json!({"pid":std::process::id(),"state":state}))?;
    file.persist(path)?;
    Ok(())
}

fn run(store: &Store, config: Config, report: Option<PathBuf>) {
    // The Windows setup helper waits for a response from this exact PID.
    // Failure to write this diagnostic must never interrupt workspace sync.
    let mut previous = "";
    let mut report_change = |state: &'static str| {
        if let Some(path) = &report {
            if previous != state && report_state(path, state).is_ok() {
                previous = state;
            }
        }
    };
    let Ok(client) = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .build()
    else {
        store.cloud.lock().unwrap().error = Some("Could not initialize HTTPS. Restart Tauris.");
        return;
    };
    let mut session = Session::default();
    let mut retry = 15;
    loop {
        if !store.cloud_enabled() {
            report_change("paused");
            session = Session::default();
            thread::sleep(Duration::from_secs(5));
            continue;
        }
        let result = session.exchange(store, |body| config.send(&client, body));
        let mut status = store.cloud.lock().unwrap();
        let delay = match result {
            Ok(()) => {
                status.last_sync = Some(Utc::now().timestamp());
                status.error = None;
                retry = 15;
                if session.receipts.is_empty() {
                    30
                } else {
                    1
                }
            }
            Err(reason) => {
                status.error = Some(reason);
                // Also repairs a missing remote snapshot after a 409 response.
                session.sent = None;
                retry = (retry * 2).min(300);
                retry
            }
        };
        drop(status);
        report_change(if result.is_ok() {
            "connected"
        } else {
            "failed"
        });
        thread::sleep(Duration::from_secs(delay));
    }
}

// Keep the binding outside recovery snapshots. A restored DB has a new epoch,
// so queued commands never silently replay against an older set of receipts.
fn bind(dir: &Path, id: &str, epoch: &str) -> Result<()> {
    let path = dir.join("cloud-binding.json");
    let binding = json!({"workspace_id":id,"workspace_epoch":epoch});
    if !path.try_exists()? {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, &binding)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path)?;
    } else {
        ensure!(
            serde_json::from_slice::<Value>(&fs::read(path)?)? == binding,
            "Pairing mismatch"
        );
    }
    Ok(())
}

#[derive(Default)]
struct Session {
    sent: Option<(i64, [u8; 32])>,
    receipts: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    action: String,
    args: Value,
}

// Include only the schedule projection. In particular, never serialize a full
// get_deadline result, document, operation receipt, or error from SQLite.
fn snapshot(db: &Connection) -> Result<Option<Vec<Value>>> {
    let mut stmt = db.prepare_cached(
        "SELECT json_object('id',d.id,'title',d.title,'due_local',d.due_local,
          'timezone',d.timezone,'project',p.name,'status',d.status,'priority',d.priority,
          'revision',d.revision,'reminders',json(d.reminders),'document_revision',doc.revision)
         FROM deadlines d JOIN projects p ON p.id=d.project_id
         JOIN documents doc ON doc.deadline_id=d.id WHERE d.status<>'trashed' ORDER BY d.id",
    )?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    let mut bytes = 0;
    while let Some(row) = rows.next()? {
        let item = row.get_ref(0)?.as_str()?;
        bytes += item.len();
        if out.len() == MAX_ROWS || bytes > MAX_BYTES {
            return Ok(None);
        }
        out.push(serde_json::from_str(item)?);
    }
    Ok(Some(out))
}

impl Session {
    fn exchange(
        &mut self,
        store: &Store,
        send: impl FnOnce(Vec<u8>) -> Result<Reply, &'static str>,
    ) -> Result<(), &'static str> {
        const LOCAL_ERROR: &str = "Unable to read local schedule data.";
        const PAUSED: &str = "Cloud sync is paused.";
        if !store.cloud_enabled() {
            return Err(PAUSED);
        }
        let (body, epoch, current) = {
            let db = store.read_lock().map_err(|_| LOCAL_ERROR)?;
            let tx = db.unchecked_transaction().map_err(|_| LOCAL_ERROR)?;
            let get = |key| {
                setting(&tx, key)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .ok_or(LOCAL_ERROR)
            };
            let id = get("workspace_id")?;
            let epoch = get("workspace_epoch")?;
            bind(&store.dir, &id, &epoch).map_err(|_| RESTORED)?;
            let seq = journal::head(&tx).map_err(|_| LOCAL_ERROR)?;
            let mut body = json!({"workspace_id":id,"receipts":self.receipts});
            let digest = match self.sent {
                Some((previous, digest)) if seq == previous && self.receipts.is_empty() => digest,
                _ => {
                    let rows = snapshot(&tx).map_err(|_| LOCAL_ERROR)?.ok_or(TOO_LARGE)?;
                    let digest: [u8; 32] =
                        Sha256::digest(serde_json::to_vec(&rows).map_err(|_| LOCAL_ERROR)?).into();
                    if self.sent.is_none_or(|(_, hash)| hash != digest) || !self.receipts.is_empty()
                    {
                        body["deadlines"] = Value::Array(rows);
                    }
                    digest
                }
            };
            (body, epoch, (seq, digest))
        };
        // Never hold either database lock over a network round-trip.
        let bytes = serde_json::to_vec(&body).map_err(|_| LOCAL_ERROR)?;
        if bytes.len() > MAX_BYTES {
            return Err(TOO_LARGE);
        }
        if !store.cloud_enabled() {
            return Err(PAUSED);
        }
        let reply = send(bytes)?;
        if !store.cloud_enabled() {
            return Err(PAUSED);
        }
        if reply.operations.len() > 10
            || reply
                .operations
                .iter()
                .any(|op| !valid_id(&op.args["operation_id"]))
        {
            return Err(BAD_REPLY);
        }
        self.sent = Some(current);
        self.receipts.clear();
        for op in reply.operations {
            if !store.cloud_enabled() {
                return Err(PAUSED);
            }
            let mut receipt = json!({"operation_id":op.args["operation_id"],"status":"conflict"});
            match op.apply(store, &epoch) {
                Ok(result) => {
                    receipt["status"] = json!("applied");
                    receipt["id"] = result["id"].clone();
                }
                // Leave the request pending for retry on a busy, read-only or
                // unavailable local database. Never expose raw SQLite errors.
                Err(e)
                    if e.downcast_ref::<rusqlite::Error>()
                        .and_then(rusqlite::Error::sqlite_error_code)
                        .is_some_and(|code| code != rusqlite::ErrorCode::ConstraintViolation) =>
                {
                    return Err("Cannot save cloud changes. Check local storage, then retry.");
                }
                Err(_) => {}
            }
            self.receipts.push(receipt);
        }
        Ok(())
    }
}

fn valid_id(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id))
}

impl Operation {
    fn apply(mut self, store: &Store, epoch: &str) -> Result<Value> {
        let a = &mut self.args;
        let id = text(a, "operation_id")?;
        ensure!(valid_id(&a["operation_id"]), "Invalid operation ID");
        a["operation_id"] = json!(format!("cloud:{id}"));
        let fields: &[&str] = match self.action.as_str() {
            "create_deadline" => &[
                "title",
                "due_local",
                "timezone",
                "project",
                "priority",
                "reminders",
            ],
            "update_deadline" => &["id", "revision", "status"],
            "create_sheet" => &["title", "deadline_id"],
            "propose_document_edit" => &["document_id", "revision", "text"],
            _ => bail!("Unsupported remote action"),
        };
        for key in a.as_object().context("Expected object")?.keys() {
            ensure!(
                key == "operation_id" || fields.contains(&key.as_str()),
                "Unsupported field"
            );
        }
        for key in ["id", "deadline_id", "document_id"] {
            if let Some(value) = a.get(key) {
                ensure!(valid_id(value), "Invalid target");
            }
        }
        for key in ["title", "project"] {
            if a.get(key).is_some() {
                ensure!(text(a, key)?.encode_utf16().count() <= 256, "Too long");
            }
        }
        match self.action.as_str() {
            "create_deadline" => {
                text(a, "timezone")?;
                if let Some(rules) = a["reminders"].as_array() {
                    for rule in rules {
                        if let Some(offset) = rule.get("before_minutes") {
                            ensure!(
                                offset.as_u64().is_some_and(|m| m <= 5_256_000),
                                "Invalid reminder"
                            );
                        }
                    }
                }
            }
            "update_deadline" => {
                ensure!(a["status"] == "completed", "Only completion is supported")
            }
            "create_sheet" => a["cells"] = json!({}),
            "propose_document_edit" => {
                ensure!(text(a, "text")?.encode_utf16().count() <= 4000, "Too long");
                a["mode"] = json!("append");
            }
            _ => unreachable!(),
        }
        store.call_scoped(&self.action, self.args, "assistant", Some(epoch))
    }
}

// The writer checks targets *after* receipt replay, so a lost acknowledgement
// of an already completed deadline still resolves to the original receipt.
pub(super) fn check_target(db: &Connection, action: &str, args: &Value) -> Result<()> {
    let id = match action {
        "update_deadline" => text(args, "id")?,
        "propose_document_edit" => text(args, "document_id")?,
        "create_sheet" if args.get("deadline_id").is_some() => text(args, "deadline_id")?,
        _ => return Ok(()),
    };
    let status: String = db.query_row("SELECT status FROM deadlines WHERE id=?", [id], |row| {
        row.get(0)
    })?;
    ensure!(
        status != "trashed" && (action != "update_deadline" || status == "open"),
        "Invalid target"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        user(&store, "set_preferences", json!({"cloud_sync":true}));
        (dir, store)
    }

    fn user(store: &Store, action: &str, args: Value) -> Value {
        store.call(action, args, "user").unwrap()
    }

    fn op(action: &str, mut args: Value) -> Operation {
        args["operation_id"] = json!(uuid::Uuid::new_v4().to_string());
        Operation {
            action: action.into(),
            args,
        }
    }

    fn poll(store: &Store, session: &mut Session, operations: Vec<Operation>) -> Value {
        let mut body = Value::Null;
        session
            .exchange(store, |bytes| {
                body = serde_json::from_slice(&bytes).unwrap();
                Ok(Reply { operations })
            })
            .unwrap();
        body
    }

    #[test]
    fn first_pairing_respects_later_pause_and_restores() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        user(&store, "set_preferences", json!({"assistant":true}));
        assert!(!store.cloud_enabled());
        assert!(prepare_access(&store, true).unwrap());
        assert!(store.cloud_enabled());
        assert!(!store.assistant_enabled());
        assert!(!prepare_access(&store, true).unwrap());
        let path = dir.path().join("cloud-binding.json");
        let initial = fs::read(&path).unwrap();
        let point = user(&store, "protect_now", json!({}));
        user(&store, "set_preferences", json!({"cloud_sync":false}));
        assert!(!prepare_access(&store, true).unwrap());
        assert!(!store.cloud_enabled());
        user(
            &store,
            "set_preferences",
            json!({"cloud_sync":true,"assistant":true}),
        );
        user(
            &store,
            "restore_point",
            json!({"sequence":point["sequence"],"branch":point["branch"]}),
        );
        assert!(!store.assistant_enabled());
        assert!(!store.cloud_enabled());
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        assert!(prepare_access(&store, true).is_err());
        assert!(!store.cloud_enabled());
        assert_eq!(fs::read(path).unwrap(), initial);
        let report = dir.path().join("status.json");
        report_state(&report, "failed").unwrap();
        report_state(&report, "connected").unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(report).unwrap()).unwrap(),
            json!({"pid":std::process::id(),"state":"connected"})
        );
    }

    #[test]
    fn legacy_pairing_migrates_the_previous_permission_only_once() {
        for active in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path()).unwrap();
            user(&store, "set_preferences", json!({"assistant":active}));
            let bootstrap = user(&store, "get_bootstrap", json!({}));
            bind(
                dir.path(),
                text(&bootstrap, "workspace_id").unwrap(),
                text(&bootstrap, "workspace_epoch").unwrap(),
            )
            .unwrap();
            assert!(!prepare_access(&store, false).unwrap());
            assert_eq!(store.cloud_enabled(), active);
            assert_eq!(store.assistant_enabled(), active);
            user(&store, "set_preferences", json!({"assistant":!active}));
            drop(store);
            let store = Store::open(dir.path()).unwrap();
            assert!(!prepare_access(&store, false).unwrap());
            assert_eq!(store.cloud_enabled(), active);
            assert_eq!(store.assistant_enabled(), !active);
            assert!(!prepare_access(&store, true).unwrap());
            assert!(!store.assistant_enabled());
            assert_eq!(store.cloud_enabled(), active);
        }
    }

    #[test]
    fn cloud_only_sync_does_not_grant_local_mcp_access() {
        let (_dir, store) = setup();
        store.cloud.lock().unwrap().configured = true;
        let local = || {
            store.call(
                "list_deadlines",
                json!({"cloud_sync":true,"cloud_epoch":"forged"}),
                "assistant",
            )
        };
        assert!(local().is_err());
        let mut session = Session::default();
        poll(
            &store,
            &mut session,
            vec![op(
                "create_deadline",
                json!({"title":"Cloud","due_local":"2099-01-01","timezone":"UTC"}),
            )],
        );
        assert_eq!(session.receipts[0]["status"], "applied");
        let settings = user(&store, "get_settings", json!({}));
        assert_eq!(settings["assistant"], false);
        assert_eq!(settings["last_call"], 0);
        assert_eq!(settings["cloud_status"]["enabled"], true);
        assert!(local().is_err());

        user(
            &store,
            "set_preferences",
            json!({"assistant":true,"cloud_sync":false}),
        );
        assert!(local().is_ok());
        assert!(session.exchange(&store, |_| unreachable!()).is_err());
        let bootstrap = user(&store, "get_bootstrap", json!({}));
        let epoch = text(&bootstrap, "workspace_epoch").unwrap();
        assert!(op("create_sheet", json!({"title":"Blocked"}))
            .apply(&store, epoch)
            .is_err());
    }

    #[test]
    fn require_https_origin_and_strong_token() {
        let token = "x".repeat(32);
        for url in [
            "http://worker.test",
            "https://worker.test/mcp",
            "https://worker.test/?token=x",
            "https://name@worker.test",
            "https://worker.test/#fragment",
        ] {
            assert!(Config::new(url, token.clone()).is_none());
        }
        assert!(Config::new("https://worker.test", "short".into()).is_none());
        let config = Config::new("https://worker.test/", token).unwrap();
        assert_eq!(config.endpoint.as_str(), "https://worker.test/sync");
    }

    #[test]
    fn disabled_or_restored_workspace_never_sends() {
        let (dir, store) = setup();
        let mut session = Session::default();
        user(&store, "set_preferences", json!({"cloud_sync":false}));
        assert!(session.exchange(&store, |_| unreachable!()).is_err());
        assert!(!dir.path().join("cloud-binding.json").exists());
        user(&store, "set_preferences", json!({"cloud_sync":true}));
        assert!(session
            .exchange(&store, |_| {
                // Pausing sync during the round trip blocks writes.
                user(&store, "set_preferences", json!({"cloud_sync":false}));
                Ok(Reply {
                    operations: vec![op("create_sheet", json!({"title":"Disabled"}))],
                })
            })
            .is_err());
        assert_eq!(user(&store, "list_sheets", json!({})), json!([]));
        user(&store, "set_preferences", json!({"cloud_sync":true}));
        store
            .lock()
            .unwrap()
            .execute(
                r#"UPDATE settings SET value='"rotated"' WHERE key='workspace_epoch'"#,
                [],
            )
            .unwrap();
        assert_eq!(session.exchange(&store, |_| unreachable!()), Err(RESTORED));
    }

    #[test]
    fn reject_oversized_snapshots_and_batches_before_side_effects() {
        let (_dir, store) = setup();
        let mut session = Session::default();
        let operations = (0..11)
            .map(|_| op("create_sheet", json!({"title":"Blocked"})))
            .collect();
        assert_eq!(
            session.exchange(&store, |_| Ok(Reply { operations })),
            Err(BAD_REPLY)
        );
        assert_eq!(user(&store, "list_sheets", json!({})), json!([]));
        user(
            &store,
            "create_deadline",
            json!({"title":"Task","due_local":"2099-01-01"}),
        );
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE projects SET name=? WHERE id='personal'",
                ["X".repeat(MAX_BYTES)],
            )
            .unwrap();
        assert_eq!(session.exchange(&store, |_| unreachable!()), Err(TOO_LARGE));
    }

    #[test]
    fn unavailable_local_storage_does_not_acknowledge_operations() {
        let (_dir, store) = setup();
        let mut session = Session::default();
        store
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        let operations = vec![op("create_sheet", json!({"title":"Waiting"}))];
        assert!(session
            .exchange(&store, |_| Ok(Reply { operations }))
            .is_err());
        assert!(session.receipts.is_empty());
        assert_eq!(user(&store, "list_sheets", json!({})), json!([]));
    }

    #[test]
    fn sync_only_schedule_metadata_and_upload_changes() {
        let (_dir, store) = setup();
        let mut session = Session::default();
        let deadline = user(
            &store,
            "create_deadline",
            json!({
                "title":"Test","due_local":"2099-10-24T08:00","timezone":"Asia/Ho_Chi_Minh",
                "description":"Private","reminders":[{"before_minutes":30}]
            }),
        );
        let id = &deadline["id"];
        user(
            &store,
            "save_document",
            json!({
                "deadline_id":id,"revision":1,"order":["paragraph"],
                "blocks":[{"type":"paragraph","attrs":{"id":"paragraph"},"content":[
                    {"type":"text","text":"Private paragraph"}
                ]}]
            }),
        );
        user(
            &store,
            "create_sheet",
            json!({"deadline_id":id,"title":"Private sheet","cells":{"A1":{"raw":"Private cell"}}}),
        );
        let body = poll(&store, &mut session, vec![]);
        assert_eq!(
            body["deadlines"],
            json!([{
                "id":id,"title":"Test","due_local":"2099-10-24T08:00","timezone":"Asia/Ho_Chi_Minh",
                "project":"Personal","status":"open","priority":"normal","revision":1,
                "document_revision":2,"reminders":[{"before_minutes":30}]
            }])
        );
        assert!(!body.to_string().contains("Private"));
        assert!(poll(&store, &mut session, vec![])
            .get("deadlines")
            .is_none());
        user(
            &store,
            "update_deadline",
            json!({"id":id,"revision":1,"status":"trashed"}),
        );
        assert_eq!(poll(&store, &mut session, vec![])["deadlines"], json!([]));
    }

    #[test]
    fn lost_acknowledgements_replay_once_and_proposals_stay_pending() {
        let (dir, store) = setup();
        let mut session = Session::default();
        let create = op(
            "create_deadline",
            json!({"title":"Test","due_local":"2099-01-01","timezone":"UTC"}),
        );
        let retry = Operation {
            action: create.action.clone(),
            args: create.args.clone(),
        };
        poll(&store, &mut session, vec![create]);
        let receipt = session.receipts[0].clone();
        assert_eq!(receipt["status"], "applied");
        let id = &receipt["id"];
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        let mut session = Session::default();
        poll(&store, &mut session, vec![retry]);
        assert_eq!(session.receipts[0], receipt);
        let completion = op(
            "update_deadline",
            json!({"id":id,"revision":1,"status":"completed"}),
        );
        let repeat = Operation {
            action: completion.action.clone(),
            args: completion.args.clone(),
        };
        let body = poll(
            &store,
            &mut session,
            vec![
                op(
                    "propose_document_edit",
                    json!({"document_id":id,"revision":1,"text":"Private proposal"}),
                ),
                op("create_sheet", json!({"title":"Blank","deadline_id":id})),
                completion,
            ],
        );
        assert_eq!(body["deadlines"].as_array().unwrap().len(), 1);
        let ack = poll(&store, &mut session, vec![repeat]);
        assert!(!ack.to_string().contains("Private proposal"));
        assert_eq!(ack["deadlines"][0]["status"], "completed");
        assert!(ack["receipts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["status"] == "applied"));
        assert_eq!(session.receipts[0]["status"], "applied");
        let pending = user(&store, "list_suggestions", json!({"document_id":id}));
        assert_eq!(pending[0]["text"], "Private proposal");
        assert_eq!(pending[0]["status"], "pending");
        assert_eq!(pending[0]["mode"], "append");
        assert_eq!(user(&store, "list_sheets", json!({}))[0]["title"], "Blank");
    }

    #[test]
    fn stale_and_out_of_scope_operations_cannot_change_local_data() {
        let (_dir, store) = setup();
        let deadline = user(
            &store,
            "create_deadline",
            json!({"title":"Old","due_local":"2099-01-01"}),
        );
        let id = &deadline["id"];
        user(
            &store,
            "update_deadline",
            json!({"id":id,"revision":1,"title":"New"}),
        );
        let mut session = Session::default();
        poll(
            &store,
            &mut session,
            vec![
                op(
                    "update_deadline",
                    json!({"id":id,"revision":1,"status":"completed"}),
                ),
                op(
                    "update_deadline",
                    json!({"id":id,"revision":2,"status":"trashed"}),
                ),
                op(
                    "update_deadline",
                    json!({"id":id,"revision":2,"status":"open"}),
                ),
                op(
                    "update_deadline",
                    json!({"id":id,"revision":2,"status":"completed","title":"Injected"}),
                ),
                op(
                    "propose_document_edit",
                    json!({"document_id":id,"revision":1,"mode":"replace","text":"Oops"}),
                ),
                op(
                    "propose_document_edit",
                    json!({"document_id":id,"revision":2,"text":"Stale"}),
                ),
                op(
                    "create_sheet",
                    json!({"title":"Injected","cells":{"A1":{"raw":"=1"}}}),
                ),
                op("read_document", json!({"document_id":id})),
                op(
                    "set_preferences",
                    json!({"assistant":true,"cloud_sync":false}),
                ),
            ],
        );
        assert!(session
            .receipts
            .iter()
            .all(|r| r["status"] == "conflict" && r.as_object().unwrap().len() == 2));
        assert!(store.cloud_enabled());
        let current = user(&store, "get_deadline", json!({"id":id}));
        assert_eq!(current["title"], "New");
        assert_eq!(current["status"], "open");
        assert_eq!(user(&store, "list_sheets", json!({})), json!([]));
        assert_eq!(
            user(&store, "list_suggestions", json!({"document_id":id})),
            json!([])
        );
    }
}
