//! Desktop-only pairing administration. The access file is deliberately
//! separate from the workspace database, journals and portable backups.
mod projection;
mod server;

use crate::Store;
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use qrcode::{render::svg, QrCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};
use uuid::Uuid;

const PORT: u16 = 42387;
const ACCESS_FILE: &str = "phone-access.json";

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Clone, Deserialize, Serialize)]
struct Device {
    id: String,
    name: String,
    token_hash: String,
}
impl Device {
    fn public(&self) -> Value {
        json!({"id":self.id,"name":self.name})
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Config {
    enabled: bool,
    cert: Vec<u8>,
    key: Vec<u8>,
    devices: Vec<Device>,
}
impl Config {
    fn prepare(&mut self) -> Result<()> {
        if self.cert.is_empty() {
            let identity = rcgen::generate_simple_self_signed(vec!["tauris.local".into()])?;
            self.cert = identity.cert.der().to_vec();
            self.key = identity.signing_key.serialize_der();
        }
        Ok(())
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(temp.as_file(), self)?;
        temp.as_file().sync_all()?;
        temp.persist(dir.join(ACCESS_FILE))?;
        crate::recovery::sync_dir(dir)
    }
}

struct Invitation {
    code: String,
    qr: String,
    expires: i64,
    pending: Option<Device>,
}

#[derive(Default)]
struct Access {
    config: Config,
    invitation: Option<Invitation>,
}

impl Access {
    fn expire(&mut self) {
        if self
            .invitation
            .as_ref()
            .is_some_and(|i| i.expires <= Utc::now().timestamp())
        {
            self.invitation = None;
        }
    }

    fn authorized(&self, hash: &str) -> bool {
        self.config.enabled && self.config.devices.iter().any(|d| d.token_hash == hash)
    }

    fn invite(&mut self) -> Result<Value> {
        ensure!(self.config.enabled, "Enable phone access first");
        let host = server::primary_address()
            .context("Connect to your private Wi-Fi network and try again.")?;
        let code = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let payload =
            json!({"v":1,"host":host,"port":PORT,"pin":digest(&self.config.cert),"code":code});
        let svg = QrCode::new(serde_json::to_vec(&payload)?)?
            .render::<svg::Color>()
            .build();
        self.invitation = Some(Invitation {
            code,
            qr: format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)),
            expires: Utc::now().timestamp() + 120,
            pending: None,
        });
        Ok(payload)
    }

    fn status(&self, error: &Option<String>) -> Value {
        let invite = self.invitation.as_ref();
        let pending = invite.and_then(|i| i.pending.as_ref()).map(Device::public);
        json!({"enabled":self.config.enabled,"devices":self.config.devices.iter().map(Device::public).collect::<Vec<_>>(),
            "qr":invite.filter(|i|i.pending.is_none()).map(|i|&i.qr),"expires":invite.map(|i|i.expires),
            "pending":pending,"error":error})
    }
}

#[derive(Default)]
struct Runtime {
    server: Option<server::Server>,
    error: Option<String>,
}

pub struct Phone {
    store: Arc<Store>,
    access: Arc<Mutex<Access>>,
    runtime: Mutex<Runtime>,
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    value
        .lock()
        .map_err(|_| anyhow::anyhow!("Restart Tauris to resume phone access"))
}

impl Phone {
    pub fn new(store: Arc<Store>) -> Self {
        let service = Self {
            store,
            access: Default::default(),
            runtime: Default::default(),
        };
        let path = service.store.dir.join(ACCESS_FILE);
        if !service.store.in_recovery() && path.exists() {
            let load = || -> Result<()> {
                let config: Config = serde_json::from_slice(&fs::read(path)?)?;
                let enabled = config.enabled;
                lock(&service.access)?.config = config;
                if enabled {
                    service.start(&mut *lock(&service.runtime)?)?;
                }
                Ok(())
            };
            if let Err(error) = load() {
                service.runtime.lock().unwrap().error =
                    Some(format!("Phone access is unavailable. {error}"));
            }
        }
        service
    }

    fn start(&self, rt: &mut Runtime) -> Result<()> {
        let config = lock(&self.access)?.config.clone();
        rt.server = Some(server::Server::start(
            self.store.clone(),
            self.access.clone(),
            &config,
        )?);
        rt.error = None;
        Ok(())
    }

    /// Only invoked by the native Tauri command, never by web or MCP.
    pub fn command(&self, action: &str, args: &Value) -> Result<Value> {
        ensure!(
            !self.store.in_recovery(),
            "Phone access is off in recovery mode"
        );
        let mut rt = lock(&self.runtime)?;
        let mut access = lock(&self.access)?;
        access.expire();
        let mut pairing = None;
        match action {
            "phone_status" => {}
            "phone_enable" => {
                let enable = args["enabled"].as_bool().context("Expected enabled flag")?;
                let mut config = access.config.clone();
                config.enabled = enable;
                if enable {
                    config.prepare()?;
                }
                config.save(&self.store.dir)?;
                access.config = config;
                access.invitation = None;
                drop(access);
                rt.error = None;
                if !enable {
                    rt.server = None;
                } else if rt.server.is_none() {
                    if let Err(error) = self.start(&mut rt) {
                        rt.error = Some(format!("Cannot start phone access. {error}"));
                    }
                }
                access = lock(&self.access)?;
            }
            "phone_pair" => {
                ensure!(rt.server.is_some(), "Phone access unavailable");
                pairing = Some(access.invite()?);
            }
            "phone_cancel" => access.invitation = None,
            "phone_approve" => {
                let pending = access
                    .invitation
                    .as_ref()
                    .and_then(|i| i.pending.as_ref())
                    .filter(|d| args["id"] == d.id)
                    .context("The pairing request expired")?;
                let mut config = access.config.clone();
                config.devices.push(pending.clone());
                config.save(&self.store.dir)?;
                access.config = config;
                access.invitation = None;
            }
            "phone_revoke" => {
                let mut config = access.config.clone();
                config.devices.retain(|d| args["id"] != d.id);
                ensure!(
                    config.devices.len() != access.config.devices.len(),
                    "Unknown device"
                );
                config.save(&self.store.dir)?;
                access.config = config;
            }
            _ => bail!("Unknown phone command"),
        }
        let mut status = access.status(&rt.error);
        if let Some(payload) = pairing {
            status["pairing"] = payload;
        }
        Ok(status)
    }
}

#[cfg(test)]
mod tests;
