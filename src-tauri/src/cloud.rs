//! Outbound-only Cloudflare sync. Only selected schedule and entity columns
//! and minimal receipts enter D1. Opted-in live requests use a separate,
//! transient exchange: no file contents or read results enter the sync queue.
use super::*;
mod live;
#[cfg(windows)]
mod windows;
use reqwest::{blocking::Client, redirect::Policy, Url};
use serde::Deserialize;
use std::{env, io::Read, sync::Arc, thread, time::Duration};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTITIES_BYTES: usize = 1024 * 1024;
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
    tools: bool,
    pub(super) workspace: bool,
    last_sync: Option<i64>,
    error: Option<&'static str>,
    live_error: Option<&'static str>,
}

pub(super) fn status(store: &Store) -> Value {
    let s = store.cloud.lock().unwrap();
    json!({"configured":s.configured, "tools":s.tools,"enabled":s.configured && store.cloud_enabled(),
           "last_sync":s.last_sync, "error":s.error.or(s.live_error)})
}

#[derive(Clone)]
struct Config {
    workspace: bool,
    tools: bool,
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
        Some(Self {
            endpoint,
            token,
            workspace: false,
            tools: false,
        })
    }

    fn send(&self, client: &Client, body: Vec<u8>) -> Result<Reply, &'static str> {
        let mut request = client
            .post(self.endpoint.clone())
            .bearer_auth(&self.token)
            .header("Content-Type", "application/json");
        if self.tools {
            request = request
                .header("X-Tauris-Tools", "1")
                .header("X-Tauris-Bulk", "1");
        }
        if self.workspace {
            request = request.header("X-Tauris-Workspace", "1");
        }
        let reply = request.body(body).send().map_err(|_| NETWORK_ERROR)?;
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
        if self.tools
            && !reply
                .headers()
                .get("X-Tauris-Tools")
                .is_some_and(|v| v == "1")
        {
            return Err(BAD_REPLY);
        }
        let extended = self.tools
            && reply
                .headers()
                .get("X-Tauris-Bulk")
                .is_some_and(|v| v == "1");
        let mut bytes = Vec::new();
        reply
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| NETWORK_ERROR)?;
        if bytes.len() > MAX_BYTES {
            return Err(BAD_REPLY);
        }
        let mut parsed: Reply = serde_json::from_slice(&bytes).map_err(|_| BAD_REPLY)?;
        parsed.extended = extended;
        Ok(parsed)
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
        let Some(mut config) = Config::new(&url.unwrap_or_default(), token.unwrap_or_default())
        else {
            store.cloud.lock().unwrap().error = Some(CONFIG_ERROR);
            return false;
        };
        config.tools = env::var("TAURIS_CLOUD_TOOLS").as_deref() == Ok("1");
        config.workspace =
            config.tools && env::var("TAURIS_CLOUD_WORKSPACE_TOOLS").as_deref() == Ok("1");
        (config, None)
    };
    {
        let mut status = store.cloud.lock().unwrap();
        status.configured = true;
        status.tools = config.tools;
        status.workspace = config.workspace;
    }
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

fn run(store: &Arc<Store>, config: Config, report: Option<PathBuf>) {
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
    let mut live = None;
    let mut session = Session::new(config.tools);
    let mut retry = 15;
    loop {
        if !store.cloud_enabled() {
            report_change("paused");
            session = Session::new(config.tools);
            thread::sleep(Duration::from_secs(5));
            continue;
        }
        let result = session
            .exchange(store, |body| config.send(&client, body))
            .and_then(|()| {
                if config.tools && live.is_none() {
                    live = Some(live::start(store.clone(), config.clone(), client.clone())?);
                }
                Ok(())
            });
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
        let delay = Duration::from_secs(delay);
        if let Some(receiver) = &live {
            if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) =
                receiver.recv_timeout(delay)
            {
                live = None;
            }
        } else {
            thread::sleep(delay);
        }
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
    tools: bool,
    extended: bool,
    sent: Option<(i64, [u8; 32])>,
    receipts: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    #[serde(skip)]
    extended: bool,
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    action: String,
    args: Value,
}

// Use null on overflow to evict stale remote rows and keep the schedule
// running. Live search is still available against the entire catalog.
fn entities(db: &Connection, extended: bool) -> Result<Value> {
    // v3 Workers use a strict allowlist. Send the extra fields only once
    // the Worker has explicitly advertised the upgraded protocol.
    let fields = if extended {
        ",'updated_at',updated_at,'inferred',json(CASE WHEN inferred THEN 'true' ELSE 'false' END)"
    } else {
        ""
    };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT json_object('id',id,'kind',kind,'name',name,'symbol',symbol,
        'exchange',exchange,'aliases',json(aliases),'revision',revision{fields})
        FROM active_entities ORDER BY id",
    ))?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    let mut bytes = 2;
    while let Some(row) = rows.next()? {
        let item = row.get_ref(0)?.as_str()?;
        bytes += item.len() + 1;
        if out.len() == MAX_ROWS || bytes > MAX_ENTITIES_BYTES {
            return Ok(Value::Null);
        }
        out.push(serde_json::from_str(item)?);
    }
    Ok(Value::Array(out))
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
    fn new(tools: bool) -> Self {
        Self {
            tools,
            ..Self::default()
        }
    }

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
                    let mut hash = Sha256::new();
                    serde_json::to_writer(&mut hash, &rows).map_err(|_| LOCAL_ERROR)?;
                    let catalog = if self.tools {
                        let catalog = entities(&tx, self.extended).map_err(|_| LOCAL_ERROR)?;
                        serde_json::to_writer(&mut hash, &catalog).map_err(|_| LOCAL_ERROR)?;
                        Some(catalog)
                    } else {
                        None
                    };
                    let digest: [u8; 32] = hash.finalize().into();
                    if self.sent.is_none_or(|(_, hash)| hash != digest) || !self.receipts.is_empty()
                    {
                        body["deadlines"] = Value::Array(rows);
                        if let Some(catalog) = catalog {
                            body["entities"] = catalog;
                        }
                    }
                    digest
                }
            };
            (body, epoch, (seq, digest))
        };
        // Never hold either database lock over a network round-trip.
        let bytes = serde_json::to_vec(&body).map_err(|_| LOCAL_ERROR)?;
        let limit = if self.tools {
            MAX_BYTES + MAX_ENTITIES_BYTES
        } else {
            MAX_BYTES
        };
        if bytes.len() > limit {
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
        self.sent = (self.extended == reply.extended).then_some(current);
        self.extended = reply.extended;
        self.receipts.clear();
        for op in reply.operations {
            if !store.cloud_enabled() {
                return Err(PAUSED);
            }
            let mut receipt = json!({"operation_id":op.args["operation_id"],"status":"conflict"});
            let outcome = if self.tools {
                op.apply_tool(store, &epoch)
            } else {
                op.apply(store, &epoch)
            };
            match outcome {
                Ok(result) => {
                    receipt["status"] = json!("applied");
                    if valid_id(&result["id"]) {
                        receipt["id"] = result["id"].clone();
                    }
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

fn catalog() -> &'static mcp::Bridge {
    static CATALOG: std::sync::OnceLock<mcp::Bridge> = std::sync::OnceLock::new();
    CATALOG.get_or_init(mcp::Bridge::workspace)
}

fn namespace(args: &mut Value) -> Result<()> {
    ensure!(valid_id(&args["operation_id"]), "Invalid operation ID");
    let id = text(args, "operation_id")?;
    args["operation_id"] = json!(format!("cloud:{id}"));
    Ok(())
}

impl Operation {
    fn apply_tool(mut self, store: &Store, epoch: &str) -> Result<Value> {
        let name = self.action.as_str();
        ensure!(
            !READ.contains(&name)
                && name != "import_source"
                && !workspace::LIVE_WRITES.contains(&name),
            "Not a queued tool"
        );
        // Preserve defaults on older, still-pending commands during upgrade.
        let fields = self.args.as_object_mut().context("Expected object")?;
        if name == "create_sheet" {
            fields.entry("cells").or_insert_with(|| json!({}));
        }
        if name == "propose_document_edit" {
            fields.entry("mode").or_insert_with(|| json!("append"));
        }
        let (mut args, _) = catalog().prepare(name, self.args)?;
        if name == "save_research_note"
            && args["document_id"].is_null()
            && args["deadline_id"].is_null()
            && args["project_id"].is_null()
        {
            args["project_id"] = json!("personal");
        }
        namespace(&mut args)?;
        store.call_scoped(name, args, "assistant", Some(epoch))
    }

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
pub(super) fn check_target(db: &Connection, action: &str, args: &mut Value) -> Result<()> {
    // A queue may create a parent and reference it before a desktop has
    // assigned its UUID. Resolve only typed references, never prose or URLs.
    fn resolve(db: &Connection, value: &mut Value) -> Result<()> {
        if let Some(id) = value.as_str().and_then(|s| s.strip_prefix("pending:")) {
            let id = uuid::Uuid::parse_str(id)?;
            let target: Option<String> = db
                .prepare_cached("SELECT response->>'id' FROM operation_receipts WHERE id=?")?
                .query_row([format!("cloud:{id}")], |row| row.get(0))
                .optional()?
                .flatten();
            *value = json!(target.context("Parent has not been applied")?);
            ensure!(valid_id(value), "Invalid parent");
        }
        Ok(())
    }
    for field in [
        "id",
        "document_id",
        "deadline_id",
        "entity_id",
        "from_id",
        "to_id",
        "file_id",
        "issue_id",
        "source_id",
        "project_id",
        "suggestion_id",
    ] {
        if let Some(value) = args.get_mut(field) {
            resolve(db, value)?;
        }
    }
    if let Some(ids) = args.get_mut("entity_ids").and_then(Value::as_array_mut) {
        for id in ids {
            resolve(db, id)?;
        }
    }
    for key in ["links", "items", "entities"] {
        if let Some(items) = args.get_mut(key).and_then(Value::as_array_mut) {
            for item in items {
                for field in ["id", "from_id", "to_id", "project_id"] {
                    if let Some(value) = item.get_mut(field) {
                        resolve(db, value)?;
                    }
                }
            }
        }
    }
    let id = match action {
        "propose_document_edit" => {
            let id = text(args, "document_id").or_else(|_| text(args, "deadline_id"))?;
            let mut doc = db.prepare_cached(
                "SELECT 1 FROM documents d LEFT JOIN deadlines t ON t.id=d.deadline_id
                 WHERE d.id=? AND t.status IS NOT 'trashed'",
            )?;
            ensure!(doc.exists([id])?, "Invalid document");
            return Ok(());
        }
        "create_sheet" if args.get("deadline_id").is_some() => text(args, "deadline_id")?,
        _ => return Ok(()),
    };
    let status: String = db.query_row("SELECT status FROM deadlines WHERE id=?", [id], |row| {
        row.get(0)
    })?;
    ensure!(status != "trashed", "Invalid target");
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
                Ok(Reply {
                    extended: false,
                    operations,
                })
            })
            .unwrap();
        body
    }

    #[test]
    fn extended_entity_metadata_requires_worker_ack_and_omits_notes() {
        let (_dir, store) = setup();
        let mut session = Session::new(true);
        let bulk = op(
            "bulk_create_entities",
            json!({"entities":[
                {"kind":"topic","name":"Data","note":{"title":"Secret title","summary":"Secret summary"}}
            ]}),
        );
        poll(&store, &mut session, vec![bulk]);
        let mut send = |extended| {
            let mut body = Value::Null;
            session
                .exchange(&store, |bytes| {
                    body = serde_json::from_slice(&bytes).unwrap();
                    assert!(!body.to_string().contains("Secret"));
                    Ok(Reply {
                        extended,
                        operations: vec![],
                    })
                })
                .unwrap();
            body
        };
        let legacy = send(true);
        assert_eq!(legacy["entities"][0]["name"], "Data");
        assert!(legacy["entities"][0].get("inferred").is_none());
        assert!(legacy["entities"][0].get("updated_at").is_none());
        let full = send(true);
        assert_eq!(full["entities"][0]["inferred"], false);
        assert!(full["entities"][0]["updated_at"].is_string());
        assert!(send(false).get("entities").is_none());
        assert_eq!(send(false)["entities"], legacy["entities"]);
    }

    #[test]
    fn upgraded_queue_is_typed_retryable_and_keeps_notes_and_cells_out_of_snapshots() {
        let (_dir, store) = setup();
        let mut session = Session::new(true);
        let ticker = op(
            "create_entity",
            json!({"kind":"ticker","name":"FPT Corp","symbol":"FPT","exchange":"HOSE","aliases":["FPT Corporation"]}),
        );
        let pending =
            |o: &Operation| format!("pending:{}", o.args["operation_id"].as_str().unwrap());
        let deadline = op(
            "create_deadline",
            json!({"title":"Report","due_local":"2099-04-01"}),
        );
        let sheet = op(
            "create_sheet",
            json!({"title":"Private sheet","deadline_id":pending(&deadline),"cells":{"A1":{"raw":"Private cell"}}}),
        );
        let note = op(
            "save_research_note",
            json!({"deadline_id":pending(&deadline),"title":"Private note",
            "summary":"Private prose","entity_ids":[pending(&ticker)]}),
        );
        let retry = Operation {
            action: note.action.clone(),
            args: note.args.clone(),
        };
        let link = op(
            "link_items",
            json!({"from_kind":"sheet","from_id":pending(&sheet),"to_kind":"note","to_id":pending(&note)}),
        );
        let tag = op(
            "tag_entity",
            json!({"kind":"sheet","id":pending(&sheet),"entity_id":pending(&ticker)}),
        );
        let update = op(
            "update_deadline",
            json!({"id":pending(&deadline),"revision":1,"due_local":"2099-04-02"}),
        );
        let first = poll(
            &store,
            &mut session,
            vec![ticker, deadline, sheet, note, retry, link, tag, update],
        );
        assert_eq!(first["entities"], json!([]));
        let ack = poll(&store, &mut session, vec![]);
        assert!(
            ack["receipts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["status"] == "applied"),
            "{ack}"
        );
        assert_eq!(ack["receipts"][3], ack["receipts"][4]);
        assert!(ack["receipts"][5].get("id").is_none());
        assert!(ack["receipts"][6].get("id").is_none());
        assert!(!ack.to_string().contains("Private"));
        assert_eq!(ack["deadlines"][0]["due_local"], "2099-04-02");
        assert_eq!(
            ack["entities"],
            json!([{"id":ack["receipts"][0]["id"],"kind":"ticker","name":"FPT Corp",
            "symbol":"FPT","exchange":"HOSE","aliases":["FPT Corporation"],"revision":1}])
        );
        assert!(poll(&store, &mut session, vec![]).get("entities").is_none());
        assert!(poll(&store, &mut Session::default(), vec![])
            .get("entities")
            .is_none());
    }

    #[test]
    fn upgraded_queue_rejects_admin_local_only_hidden_fields_and_bad_parents() {
        let (_dir, store) = setup();
        let mut session = Session::new(true);
        let id = user(
            &store,
            "create_deadline",
            json!({"title":"Report","due_local":"2099-04-01"}),
        )["id"]
            .clone();
        let missing = format!("pending:{}", uuid::Uuid::new_v4());
        poll(
            &store,
            &mut session,
            vec![
                op("set_preferences", json!({"assistant":true})),
                op(
                    "save_research_note",
                    json!({"title":"test","body":"owner-only"}),
                ),
                op(
                    "create_sheet",
                    json!({"title":"test","cells":{"A1":{"raw":"test","image":{"id":"secret"}}}}),
                ),
                op(
                    "save_research_note",
                    json!({"title":"test","entity_ids":[missing]}),
                ),
                op(
                    "import_source",
                    json!({"project_id":"personal","file":{"file_id":"file","download_url":"https://bad.example/"}}),
                ),
                op(
                    "update_deadline",
                    json!({"id":id,"revision":1,"status":"open"}),
                ),
                op(
                    "update_deadline",
                    json!({"id":id,"revision":1,"status":"trashed"}),
                ),
                op("read_document", json!({"deadline_id":id})),
            ],
        );
        assert!(session.receipts.iter().all(|r| r["status"] == "conflict"));
        assert!(!store.assistant_enabled());
        assert_eq!(user(&store, "list_sheets", json!({})), json!([]));
        assert_eq!(user(&store, "search_research", json!({})), json!([]));
        assert_eq!(
            user(&store, "get_deadline", json!({"id":id}))["revision"],
            1
        );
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
                    extended: false,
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
            session.exchange(&store, |_| Ok(Reply {
                extended: false,
                operations
            })),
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
            .exchange(&store, |_| Ok(Reply {
                extended: false,
                operations
            }))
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
