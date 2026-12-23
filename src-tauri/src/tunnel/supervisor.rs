use super::*;
use anyhow::{anyhow, bail, Context};
use sha2::{Digest, Sha256};
use std::{
    env,
    sync::{mpsc, Arc, Mutex, MutexGuard},
    time::Instant,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauris::Store;
use zeroize::Zeroizing;

struct Running {
    child: windows::Child,
    health: tempfile::TempDir,
    last_health: Instant,
}

struct Connection {
    store: Arc<Store>,
    data: PathBuf,
    id: Option<String>,
    running: Option<Running>,
    state: &'static str,
    crashes: u32,
    retry_at: Instant,
    quitting: bool,
}

fn detect() -> Option<String> {
    let path = |name| env::var_os(name).map(PathBuf::from);
    let dir = path("TUNNEL_CLIENT_PROFILE_DIR")
        .or_else(|| path("XDG_CONFIG_HOME").map(|p| p.join("tunnel-client")))
        .or_else(|| path("USERPROFILE").map(|p| p.join(".config/tunnel-client")))?;
    detect_profile(
        &dir,
        path("TUNNEL_CLIENT_PROFILE_FILE").or_else(|| path("TUNNEL_CLIENT_CONFIG")),
    )
}

impl Connection {
    fn enabled(&self) -> bool {
        !self.quitting && !self.store.in_recovery() && self.store.assistant_enabled()
    }

    fn target(&self, id: &str) -> String {
        let hash = Sha256::digest(self.data.as_os_str().as_encoded_bytes());
        format!("{hash:x}/{id}")
    }

    fn status(&self) -> Value {
        json!({
            "state": if self.id.is_none() { "unconfigured" } else if !self.enabled() { "disabled" } else {self.state},
            "tunnel_id": self.id,
        })
    }

    fn stop(&mut self) {
        self.running.take();
        self.crashes = 0;
        self.retry_at = Instant::now();
        self.state = "connecting";
    }

    fn failed(&mut self, state: &'static str) {
        self.running.take();
        self.state = state;
        self.retry_at = Instant::now() + retry_delay(self.crashes);
        self.crashes = self.crashes.saturating_add(1);
    }

    fn launch(&self, id: &str) -> Result<Running, &'static str> {
        if windows::other_client().map_err(|_| "error")? {
            return Err("conflict");
        }
        let exe = env::current_exe().map_err(|_| "install")?;
        let dir = exe.parent().ok_or("install")?;
        let runtime = dir.join("tunnel/tunnel-client-runtime.exe");
        let adapter = dir.join("tauris-mcp.exe");
        if !adapter.is_file() || check_runtime(&runtime).is_err() {
            return Err("install");
        }
        let key = Zeroizing::new(
            windows::load(&self.target(id))
                .ok()
                .flatten()
                .ok_or("credentials")?,
        );
        let health = tempfile::Builder::new()
            .prefix("tauris-health-")
            .tempdir()
            .map_err(|_| "error")?;
        let child = windows::launch(
            &runtime,
            &adapter,
            id,
            &key,
            &self.data,
            &health.path().join("url"),
        )
        .map_err(|_| "error")?;
        Ok(Running {
            child,
            health,
            last_health: Instant::now(),
        })
    }

    // The official client handles transport retries and stdio restarts. Only
    // replace an exited process or a runtime with a persistently dead listener.
    fn tick(&mut self) -> Duration {
        let seconds = Duration::from_secs;
        if self.id.is_none() || !self.enabled() {
            self.stop();
            return seconds(3600);
        }
        if let Some(run) = &mut self.running {
            if run.child.exited().unwrap_or(true) {
                self.failed("error");
            } else if let Some(status) = probe(&run.health.path().join("url")) {
                self.state = status;
                if status == "connected" {
                    self.crashes = 0;
                }
                run.last_health = Instant::now();
            } else if run.last_health.elapsed() >= seconds(45) {
                self.failed("unreachable");
            } else {
                self.state = "connecting";
            }
        } else if Instant::now() >= self.retry_at {
            match self.launch(self.id.as_ref().unwrap()) {
                Ok(run) => {
                    self.running = Some(run);
                    self.state = "connecting";
                }
                Err(state) => self.failed(state),
            }
        }
        if self.running.is_none() {
            self.retry_at.saturating_duration_since(Instant::now())
        } else if self.state == "connecting" {
            seconds(2)
        } else {
            seconds(12)
        }
    }
}

pub struct Tunnel {
    inner: Arc<Mutex<Connection>>,
    wake: mpsc::SyncSender<()>,
    edit: Mutex<()>,
}

impl Tunnel {
    pub fn new(store: Arc<Store>) -> Self {
        let data = std::path::absolute(tauris::data_dir()).unwrap_or_else(|_| tauris::data_dir());
        let id = read_config(&data.join("chatgpt.json"));
        let inner = Arc::new(Mutex::new(Connection {
            store,
            data,
            id,
            running: None,
            state: "connecting",
            crashes: 0,
            retry_at: Instant::now(),
            quitting: false,
        }));
        let (wake, rx) = mpsc::sync_channel(1);
        let state = inner.clone();
        std::thread::spawn(move || loop {
            let delay = {
                let mut connection = state.lock().unwrap_or_else(|e| e.into_inner());
                if connection.quitting {
                    break;
                }
                connection.tick()
            };
            if matches!(
                rx.recv_timeout(delay),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                break;
            }
        });
        Self {
            inner,
            wake,
            edit: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn refresh(&self) {
        let mut c = self.lock();
        if !c.enabled() {
            c.stop();
        }
        let _ = self.wake.try_send(());
    }

    pub fn shutdown(&self) {
        let mut c = self.lock();
        c.quitting = true;
        c.stop();
        let _ = self.wake.try_send(());
    }

    pub fn command(&self, app: &AppHandle, action: &str, args: &Value) -> Result<Value> {
        if action == "chatgpt_status" {
            let mut status = self.lock().status();
            if status["tunnel_id"].is_null() && args["detect"] == true {
                status["detected"] = json!(detect());
                status["other_client"] = json!(windows::other_client()?);
            }
            return Ok(status);
        }
        let _guard = self
            .edit
            .try_lock()
            .map_err(|_| anyhow!("Finish the open ChatGPT setup first."))?;
        if action == "chatgpt_connect" {
            let id = args["tunnel_id"].as_str().unwrap_or("").trim();
            ensure!(valid_id(id), "Check the tunnel ID. It must begin with tunnel_ and end with 32 lowercase letters or digits.");
            {
                let c = self.lock();
                ensure!(c.enabled(), "Turn on MCP access first.");
                ensure!(
                    c.id.as_deref().is_none_or(|saved| saved == id),
                    "Disconnect before switching tunnels."
                );
                if c.running.is_none() && windows::other_client()? {
                    bail!("Stop the existing tunnel client first, then connect here.");
                }
            }
            let main = app
                .get_webview_window("main")
                .context("Open Tauris to connect.")?;
            let Some(secret) = windows::prompt(main.hwnd()?.0 as isize)? else {
                return Ok(json!({"cancelled":true}));
            };
            let key = Zeroizing::new(secret);
            ensure!(
                key.trim().starts_with("sk-")
                    && key.trim().len() > 10
                    && key
                        .trim()
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
                "Enter a restricted OpenAI tunnel runtime key beginning with sk-."
            );
            let mut c = self.lock();
            ensure!(c.enabled(), "MCP access is off.");
            let target = c.target(id);
            let new = c.id.is_none();
            windows::save(&target, key.trim())?;
            if new && write_config(&c.data.join("chatgpt.json"), id).is_err() {
                windows::forget(&target)?;
                bail!("Could not save the ChatGPT connection. Check free disk space.");
            }
            c.stop();
            c.id = Some(id.to_owned());
            drop(c);
            self.refresh();
            if new && args["autostart"] == true && app.autolaunch().enable().is_err() {
                bail!(
                    "Tunnel saved. Turn on background startup in Settings to reconnect at sign-in."
                );
            }
        } else {
            let mut c = self.lock();
            match action {
                "chatgpt_disconnect" => {
                    if let Some(id) = c.id.clone() {
                        c.stop();
                        windows::forget(&c.target(&id))?;
                        let path = c.data.join("chatgpt.json");
                        if path.exists() {
                            fs::remove_file(path).context("Could not remove the tunnel ID.")?;
                        }
                        c.id = None;
                    }
                }
                "chatgpt_repair" => {
                    c.stop();
                }
                "chatgpt_test" => {
                    c.retry_at = Instant::now();
                    c.tick();
                    return Ok(c.status());
                }
                _ => bail!("Unknown ChatGPT action."),
            }
            let _ = self.wake.try_send(());
        }
        Ok(self.lock().status())
    }
}
