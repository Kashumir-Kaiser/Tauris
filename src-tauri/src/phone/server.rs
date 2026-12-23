use super::{
    digest, lock,
    projection::{Projection, Read},
    Access, Config, Device, Store, PORT,
};
use anyhow::{Context, Result};
use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode as Http},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use if_addrs::{IfAddr, Interface};
use mdns_sd::{IfKind, IfPredicate, ServiceDaemon, ServiceInfo};
use serde::Deserialize;
use std::{
    net::{IpAddr, Ipv4Addr, TcpListener},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{oneshot, Semaphore};
use tokio_rustls::{
    rustls::{pki_types::PrivatePkcs8KeyDer, ServerConfig},
    TlsAcceptor,
};
use uuid::Uuid;

fn local(interface: &Interface) -> bool {
    interface.is_oper_up()
        && !interface.is_p2p()
        && matches!(interface.ip(), IpAddr::V4(ip) if ip.is_private())
}

pub(super) fn primary_address() -> Option<IpAddr> {
    if cfg!(test) {
        return Some(Ipv4Addr::LOCALHOST.into());
    }
    let interfaces = if_addrs::get_if_addrs().ok()?;
    // UDP connect performs a local route lookup; no packets are sent. Prefer
    // the default interface to virtual switches on multi-adapter computers.
    let preferred = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .ok()
        .and_then(|socket| {
            socket.connect(("192.0.2.1", 9)).ok()?;
            Some(socket.local_addr().ok()?.ip())
        });
    interfaces
        .into_iter()
        .filter(local)
        .map(|i| i.ip())
        .max_by_key(|ip| Some(*ip) == preferred)
}

fn same_lan(destination: IpAddr, peer: IpAddr) -> bool {
    let (IpAddr::V4(host), IpAddr::V4(phone)) = (destination, peer) else {
        return false;
    };
    if cfg!(any(test, debug_assertions)) && host.is_loopback() && phone.is_loopback() {
        return true;
    }
    if !phone.is_private() || !host.is_private() {
        return false;
    }
    if_addrs::get_if_addrs().is_ok_and(|list| {
        list.iter().any(|i| {
            let IfAddr::V4(addr) = &i.addr else {
                return false;
            };
            local(i)
                && addr.ip == host
                && addr.prefixlen > 0
                && (u32::from(host) ^ u32::from(phone)) & u32::from(addr.netmask) == 0
        })
    })
}

fn announce(pin: &str) -> Result<ServiceDaemon> {
    let name = format!("Tauris-{}", &pin[..12]);
    let mut info = ServiceInfo::new(
        "_tauris._tcp.local.",
        &name,
        &format!("{name}.local."),
        "",
        PORT,
        None,
    )?
    .enable_addr_auto();
    info.set_interfaces(vec![IfKind::Predicate(IfPredicate::new(local))]);
    let daemon = ServiceDaemon::new()?;
    daemon.register(info)?;
    Ok(daemon)
}

pub(super) struct Server {
    stop: Option<oneshot::Sender<()>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Server {
    pub fn start(store: Arc<Store>, access: Arc<Mutex<Access>>, config: &Config) -> Result<Self> {
        // Pin the same provider used for our local certificates. The ring backend
        // supports the Android TLS clients without another native build toolchain.
        #[expect(
            deprecated,
            reason = "rustls 0.23 deprecates ring for lacking post-quantum suites"
        )]
        let provider = tokio_rustls::rustls::crypto::ring::default_provider();
        let tls = ServerConfig::builder_with_provider(provider.into())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                vec![config.cert.clone().into()],
                PrivatePkcs8KeyDer::from(config.key.clone()).into(),
            )?;
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let pin = digest(&config.cert);
        let bind = if cfg!(test) {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let listener =
            TcpListener::bind((bind, PORT)).context("Check that TCP port 42387 is available.")?;
        listener.set_nonblocking(true)?;
        let app = router(store, access)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (stop, mut closed) = oneshot::channel();
        let worker = std::thread::Builder::new()
            .name("tauris-phone".into())
            .spawn(move || {
                // Pairing by QR also works on networks that block multicast.
                let discovery = if cfg!(test) {
                    None
                } else {
                    announce(&pin).ok()
                };
                runtime.block_on(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                        return;
                    };
                    let slots = Arc::new(Semaphore::new(12));
                    loop {
                        let incoming = tokio::select! {
                            _=&mut closed=>break,
                            socket=listener.accept()=>socket,
                        };
                        let Ok((stream, peer)) = incoming else {
                            tokio::time::sleep(Duration::from_millis(250)).await;
                            continue;
                        };
                        let Ok(slot) = slots.clone().try_acquire_owned() else {
                            continue;
                        };
                        if !stream
                            .local_addr()
                            .is_ok_and(|addr| same_lan(addr.ip(), peer.ip()))
                        {
                            continue;
                        }
                        let service = TowerToHyperService::new(app.clone());
                        let tls = acceptor.clone();
                        tokio::spawn(async move {
                            let _slot = slot;
                            let Ok(Ok(connection)) =
                                tokio::time::timeout(Duration::from_secs(5), tls.accept(stream))
                                    .await
                            else {
                                return;
                            };
                            let mut builder = hyper::server::conn::http1::Builder::new();
                            builder.max_buf_size(16384);
                            let _ = tokio::time::timeout(
                                Duration::from_secs(120),
                                builder.serve_connection(TokioIo::new(connection), service),
                            )
                            .await;
                        });
                    }
                });
                if let Some(daemon) = discovery {
                    let _ = daemon.shutdown();
                }
                runtime.shutdown_background();
            })?;
        Ok(Self {
            stop: Some(stop),
            worker: Some(worker),
        })
    }
}

#[derive(Clone)]
struct Host {
    store: Arc<Store>,
    access: Arc<Mutex<Access>>,
    data: Arc<Mutex<Projection>>,
}

fn router(store: Arc<Store>, access: Arc<Mutex<Access>>) -> Result<Router> {
    let data = Arc::new(Mutex::new(Projection::new(&store)?));
    Ok(Router::new()
        .route("/phone/v1/pair", post(pair))
        .route(
            "/phone/v1/manifest",
            get(|State(h): State<Host>, headers: HeaderMap| h.read(headers, Read::Manifest)),
        )
        .route(
            "/phone/v1/deadlines",
            get(|State(h): State<Host>, headers: HeaderMap| h.read(headers, Read::Deadlines)),
        )
        .route(
            "/phone/v1/documents/{id}",
            get(
                |State(h): State<Host>, headers: HeaderMap, Path(id): Path<String>| {
                    h.read(headers, Read::Document(id))
                },
            ),
        )
        .route(
            "/phone/v1/sheets/{id}",
            get(
                |State(h): State<Host>, headers: HeaderMap, Path(id): Path<String>| {
                    h.read(headers, Read::Sheet(id))
                },
            ),
        )
        .route(
            "/phone/v1/images/{id}",
            get(
                |State(h): State<Host>, headers: HeaderMap, Path(id): Path<String>| {
                    h.read(headers, Read::Image(id))
                },
            ),
        )
        .layer(DefaultBodyLimit::max(1024))
        .with_state(Host {
            store,
            access,
            data,
        }))
}

fn valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    code: String,
    token: String,
    name: String,
}

async fn pair(State(state): State<Host>, headers: HeaderMap, Json(input): Json<Pair>) -> Http {
    let name = input.name.trim();
    if headers.contains_key(header::ORIGIN)
        || !valid(&input.token)
        || !valid(&input.code)
        || name.is_empty()
        || name.chars().count() > 80
        || name.chars().any(char::is_control)
    {
        return Http::FORBIDDEN;
    }
    let hash = digest(input.token.as_bytes());
    let Ok(mut access) = lock(&state.access) else {
        return Http::SERVICE_UNAVAILABLE;
    };
    access.expire();
    // A short poll after local approval sees its newly authorized token.
    if access.authorized(&hash) {
        return Http::OK;
    }
    if !access.config.enabled {
        return Http::FORBIDDEN;
    }
    let Some(invite) = access.invitation.as_mut().filter(|i| i.code == input.code) else {
        return Http::FORBIDDEN;
    };
    if let Some(device) = &invite.pending {
        if device.token_hash != hash {
            return Http::FORBIDDEN;
        }
    } else {
        invite.pending = Some(Device {
            id: Uuid::new_v4().to_string(),
            name: name.to_owned(),
            token_hash: hash,
        });
    }
    Http::ACCEPTED
}

impl Host {
    async fn read(self, headers: HeaderMap, request: Read) -> Result<Response, Http> {
        if headers.contains_key(header::ORIGIN) {
            return Err(Http::FORBIDDEN);
        }
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| valid(v))
            .ok_or(Http::UNAUTHORIZED)?;
        let hash = digest(token.as_bytes());
        let authorized = || lock(&self.access).is_ok_and(|access| access.authorized(&hash));
        if !authorized() {
            return Err(Http::UNAUTHORIZED);
        }
        let result =
            tokio::task::spawn_blocking(move || lock(&self.data)?.read(&self.store, request))
                .await
                .map_err(|_| Http::SERVICE_UNAVAILABLE)?
                .map_err(|_| Http::SERVICE_UNAVAILABLE)?;
        if !authorized() {
            return Err(Http::UNAUTHORIZED);
        }
        let (mime, bytes) = result.ok_or(Http::NOT_FOUND)?;
        Ok((
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response())
    }
}
