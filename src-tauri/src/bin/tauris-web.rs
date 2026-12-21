//! Optional browser host. The normal desktop app never starts this web server.
use anyhow::Result;
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri},
    response::{
        sse::{Event, KeepAlive},
        Sse,
    },
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tauris::Store;
use tower_http::services::ServeDir;

#[derive(Clone)]
struct Web {
    store: Arc<Store>,
    host: String,
    updates: tokio::sync::broadcast::Sender<Value>,
    attached: Arc<tokio::sync::Notify>,
}
#[derive(Deserialize)]
struct Command {
    action: String,
    args: Value,
}
async fn request(
    State(state): State<Web>,
    headers: HeaderMap,
    Json(command): Json<Command>,
) -> Result<Json<Value>, StatusCode> {
    let origin = format!("http://{}", state.host);
    if headers.get("host").is_none_or(|v| v != state.host.as_str())
        || headers.get("origin").is_none_or(|v| v != origin.as_str())
        || headers.get("x-tauris").is_none_or(|v| v != "1")
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let result = tokio::task::spawn_blocking(move || {
        state.store.call(&command.action, command.args, "user")
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(match result {
        Ok(r) => json!({"result":r}),
        Err(e) => json!({"error":e.to_string()}),
    }))
}

async fn changes(
    State(state): State<Web>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    if headers.get("host").is_none_or(|v| v != state.host.as_str())
        || headers
            .get("origin")
            .is_some_and(|v| v != format!("http://{}", state.host).as_str())
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let stream = futures_util::stream::unfold(state.updates.subscribe(), |mut rx| async move {
        let value = rx
            .recv()
            .await
            .unwrap_or_else(|_| json!({"action":"refresh"}));
        Some((Ok(Event::default().data(value.to_string())), rx))
    });
    state.attached.notify_one();
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

// Only Vite's content-addressed assets survive an upgrade. Never cache
// workspace responses, live events, entry HTML, reader data or errors.
fn immutable_asset(path: &str, status: StatusCode) -> bool {
    if !status.is_success() {
        return false;
    }
    let Some((stem, ext)) = path
        .strip_prefix("/assets/")
        .and_then(|name| name.rsplit_once('.'))
    else {
        return false;
    };
    !stem.contains('/')
        && matches!(ext, "js" | "css" | "woff2" | "svg")
        && stem.len() > 9
        && stem.as_bytes()[stem.len() - 9] == b'-'
        && stem.as_bytes()[stem.len() - 8..]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

fn policy() -> HeaderValue {
    // Only this pre-paint script may run inline. Normalize Windows checkouts
    // the same way as the HTML parser and the production Vite transform.
    let script = include_str!("../../../public/appearance.js").replace("\r\n", "\n");
    let hash = STANDARD.encode(Sha256::digest(script.as_bytes()));
    HeaderValue::from_str(&format!("default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'sha256-{hash}'; worker-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'")).expect("valid static CSP")
}

#[tokio::main]
async fn main() -> Result<()> {
    let port = std::env::var("TAURIS_PORT")
        .unwrap_or_else(|_| "3210".to_string())
        .parse::<u16>()?;
    let server = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let host = server.local_addr()?.to_string();
    let store = Arc::new(Store::open_for_host(&tauris::data_dir())?);
    std::env::set_var("TAURIS_WEB_ORIGIN", format!("http://{host}"));
    if !store.in_recovery() {
        tauris::start_bridge(store.clone())?;
    }
    // Daily backups also run when no browser is connected.
    store.start_maintenance()?;
    let attached = Arc::new(tokio::sync::Notify::new());
    let state = Web {
        attached: attached.clone(),
        store: store.clone(),
        host: host.clone(),
        updates: tokio::sync::broadcast::channel(128).0,
    };
    let events = state.updates.clone();
    let mut rx = store.subscribe();
    tokio::spawn(async move {
        loop {
            let service = store.clone();
            let notices = events.clone();
            let wait = if events.receiver_count() == 0 {
                60
            } else {
                tokio::task::spawn_blocking(move || {
                    service.dispatch(&|title, body| {
                        notices
                            .send(json!({"action":"notification","title":title,"body":body}))
                            .is_ok()
                    })
                })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(30)
                .clamp(1, 60)
            };
            tokio::select! {
                received=rx.recv()=>{if let Ok(change)=received{let _=events.send(change);}}
                _=attached.notified()=>{}
                _=tokio::time::sleep(Duration::from_secs(wait as u64))=>{}
            }
        }
    });
    let beside_binary = std::env::current_exe()?.with_file_name("dist");
    let assets = std::env::var_os("TAURIS_DIST")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            // The desktop bundler also stages its assets beside the build
            // binaries. Source checkouts should use the latest Vite output.
            let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let built = project.join("../dist");
            if beside_binary.starts_with(project.join("target"))
                && built.join("index.html").is_file()
            {
                return built;
            }
            if beside_binary.join("index.html").is_file() {
                return beside_binary;
            }
            #[cfg(target_os = "linux")]
            for base in ["/usr/lib/Tauris/dist", "/usr/lib/tauris/dist"] {
                let path = std::path::PathBuf::from(base);
                if path.join("index.html").is_file() {
                    return path;
                }
            }
            built
        });
    // The integration harness can run just the API before compiling the UI.
    if !assets.join("index.html").is_file() {
        eprintln!("Frontend unavailable. Run npm run build for the browser UI.");
    }
    let csp = policy();
    let app = Router::new()
        .route("/api", post(request))
        .route("/changes", get(changes))
        .layer(DefaultBodyLimit::max(48 * 1024 * 1024))
        .fallback_service(ServeDir::new(assets).precompressed_gzip())
        .with_state(state)
        .layer(axum::middleware::map_response(
            move |uri: Uri, mut response: axum::response::Response| {
                let immutable = immutable_asset(uri.path(), response.status());
                let headers = response.headers_mut();
                headers.insert("content-security-policy", csp.clone());
                headers.insert(
                    "x-content-type-options",
                    HeaderValue::from_static("nosniff"),
                );
                headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
                headers.insert(
                    "x-robots-tag",
                    HeaderValue::from_static("noindex, nofollow, noarchive"),
                );
                if immutable {
                    headers.insert(
                        "cache-control",
                        HeaderValue::from_static("private, max-age=31536000, immutable"),
                    );
                    headers.append("vary", HeaderValue::from_static("Accept-Encoding"));
                } else {
                    headers.insert("cache-control", HeaderValue::from_static("no-store"));
                }
                std::future::ready(response)
            },
        ));
    println!("Tauris is running on http://{host}");
    axum::serve(server, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_only_successful_fingerprinted_assets() {
        let hashed = "/assets/index-DU_jH-zj.js";
        assert!(immutable_asset(hashed, StatusCode::OK));
        assert!(!immutable_asset(hashed, StatusCode::NOT_FOUND));
        for path in [
            "/",
            "/api",
            "/changes",
            "/reader/pdf.worker.mjs",
            "/assets/app.js",
            "/assets/x-aaaaaaaa.html",
            "/assets/sub/x-12345678.css",
        ] {
            assert!(!immutable_asset(path, StatusCode::OK), "{path}");
        }
    }
}
