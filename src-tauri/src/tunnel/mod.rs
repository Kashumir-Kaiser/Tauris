//! Windows owns the tunnel and credentials. Only a non-secret ID and a small
//! set of health states cross the desktop IPC boundary.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(windows)]
mod supervisor;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use supervisor::Tunnel;

fn valid_id(id: &str) -> bool {
    let valid = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    id.strip_prefix("tunnel_").is_some_and(|suffix| {
        let tail = match suffix.split_once('_') {
            Some((ns, tail)) if ns.len() == 4 && valid(ns) => tail,
            _ => suffix,
        };
        tail.len() == 32 && valid(tail)
    })
}

// Import only a simple, literal ID under control_plane. Never load a profile
// into the runtime. In particular, ignore its executable, key and endpoint.
fn profile_id(content: &str) -> Option<String> {
    let mut section = false;
    let mut result = None;
    for raw in content.trim_start_matches('\u{feff}').lines() {
        let line = raw.split('#').next()?.trim_end();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            section = line == "control_plane:";
        } else if section {
            if let Some(value) = line.trim_start().strip_prefix("tunnel_id:") {
                let id = value.trim().trim_matches(['\'', '"']);
                if !valid_id(id) || result.is_some() {
                    return None;
                }
                result = Some(id.to_string());
            }
        }
    }
    result
}

fn small_text(path: &Path, max: u64) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= max).then_some(text)
}

fn detect_profile(directory: &Path, explicit: Option<PathBuf>) -> Option<String> {
    explicit
        .into_iter()
        .chain(["tauris.yaml", "tauris.yml"].map(|name| directory.join(name)))
        .find_map(|path| {
            let content = small_text(&path, 64 * 1024)?;
            let named = path.file_stem()?.to_str()?.eq_ignore_ascii_case("tauris");
            if !named && !content.to_ascii_lowercase().contains("tauris-mcp") {
                return None;
            }
            profile_id(&content)
        })
}

fn write_config(path: &Path, id: &str) -> Result<()> {
    ensure!(valid_id(id), "Check the tunnel ID.");
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(file.as_file_mut(), &json!({"tunnel_id":id}))?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn read_config(path: &Path) -> Option<String> {
    let value: Value = serde_json::from_str(&small_text(path, 1024)?).ok()?;
    let id = value["tunnel_id"].as_str()?;
    valid_id(id).then(|| id.to_string())
}

fn check_runtime(path: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    let pin: Value = serde_json::from_str(include_str!("../../tunnel-runtime.json"))?;
    let mut digest = Sha256::new();
    std::io::copy(
        &mut fs::File::open(path)?.take(32 * 1024 * 1024),
        &mut digest,
    )?;
    ensure!(
        pin["exeSha256"] == format!("{:x}", digest.finalize()),
        "Invalid tunnel executable."
    );
    Ok(())
}

fn health_endpoint(url: &str) -> Option<String> {
    let port = url
        .trim()
        .trim_end_matches('/')
        .strip_prefix("http://127.0.0.1:")?
        .parse::<u16>()
        .ok()?;
    (port > 0).then(|| format!("http://127.0.0.1:{port}/health?details=true"))
}

fn classify(snapshot: &Value) -> &'static str {
    if snapshot["schema_version"] != 1 {
        return "unreachable";
    }
    let control = &snapshot["components"]["control-plane"];
    let details = &control["details"];
    if matches!(details["http_status"].as_u64(), Some(401 | 403)) {
        return "rejected";
    }
    if details["http_status"] == 404 {
        return "not_found";
    }
    if details["consecutive_failures"].as_u64().unwrap_or(0) > 0 || control["status"] == "degraded"
    {
        return "offline";
    }
    if snapshot["components"]["mcp"]["status"] == "degraded" {
        return "adapter";
    }
    if snapshot["ready"] == true && control["status"] == "ok" && details["last_success"].is_string()
    {
        "connected"
    } else {
        "connecting"
    }
}

fn probe(health_file: &Path) -> Option<&'static str> {
    let url = health_endpoint(&small_text(health_file, 128)?)?;
    // Share one bounded loopback client across checks, including manual tests.
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    if CLIENT.get().is_none() {
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_millis(1200))
            .build()
            .ok()?;
        let _ = CLIENT.set(client);
    }
    let reply = CLIENT.get()?.get(url).send().ok()?;
    if !reply.status().is_success() {
        return None;
    }
    let snapshot: Value = serde_json::from_reader(reply.take(256 * 1024)).ok()?;
    Some(classify(&snapshot))
}

fn retry_delay(crashes: u32) -> Duration {
    Duration::from_secs((1u64 << crashes.min(6)).min(60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_only_tauris_ids_and_save_no_other_profile_fields() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(valid_id("tunnel_ab12_0123456789abcdef0123456789abcdef"));
        let other = dir.path().join("other.yaml");
        let profile = "control_plane:\n  tunnel_id: 'tunnel_0123456789abcdef0123456789abcdef' # hello\n  api_key: private\n  base_url: https://example.org\nmcp:\n  command: other.exe";
        fs::write(&other, profile)?;
        assert_eq!(detect_profile(dir.path(), Some(other.clone())), None);
        fs::write(&other, profile.replace("other.exe", "tauris-mcp.exe"))?;
        assert_eq!(
            detect_profile(dir.path(), Some(other)).as_deref(),
            Some("tunnel_0123456789abcdef0123456789abcdef")
        );
        fs::write(dir.path().join("tauris.yaml"), profile)?;
        let id = detect_profile(dir.path(), None).unwrap();
        let settings = dir.path().join("chatgpt.json");
        write_config(&settings, &id)?;
        assert_eq!(read_config(&settings), Some(id));
        assert_eq!(
            fs::read_to_string(&settings)?,
            r#"{"tunnel_id":"tunnel_0123456789abcdef0123456789abcdef"}"#
        );
        for bad in [
            "sk-not-an-id",
            "tunnel_",
            "tunnel_x --flag",
            "tunnel_x\n",
            "../tunnel_4",
        ] {
            assert!(write_config(&settings, bad).is_err());
        }
        assert_eq!(profile_id("other:\n  tunnel_id: tunnel_unrelated"), None);
        assert_eq!(
            profile_id("control_plane:\n  tunnel_id: env:TUNNEL_ID"),
            None
        );
        assert!(check_runtime(&settings).is_err());
        assert_eq!(retry_delay(0).as_secs(), 1);
        assert_eq!(retry_delay(500).as_secs(), 60);
        Ok(())
    }

    #[test]
    fn only_local_health_with_a_successful_poll_counts() -> Result<()> {
        use std::io::Write;
        for bad in [
            "http://localhost:88",
            "http://127.0.0.1:0",
            "http://127.0.0.1:81@remote",
            "https://example.org",
            "http://127.0.0.1:80/other",
        ] {
            assert!(health_endpoint(bad).is_none());
        }
        let mut snapshot = json!({"schema_version":1,"ready":true,"components":{"control-plane":{"status":"ok","details":{"consecutive_failures":0}}}});
        assert_eq!(classify(&snapshot), "connecting");
        snapshot["components"]["control-plane"]["details"]["last_success"] =
            json!("2026-12-20T12:30:00Z");
        let server = std::net::TcpListener::bind("127.0.0.1:0")?;
        let url = tempfile::NamedTempFile::new()?;
        fs::write(url.path(), format!("http://{}\n", server.local_addr()?))?;
        let body = snapshot.to_string();
        let sender = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let mut buf = [0; 1024];
            let count = socket.read(&mut buf).unwrap();
            assert!(buf[..count].starts_with(b"GET /health?details=true "));
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        assert_eq!(probe(url.path()), Some("connected"));
        sender.join().unwrap();
        snapshot["components"]["control-plane"]["details"]["consecutive_failures"] = json!(1);
        assert_eq!(classify(&snapshot), "offline");
        snapshot["components"]["control-plane"]["details"]["http_status"] = json!(403);
        assert_eq!(classify(&snapshot), "rejected");
        Ok(())
    }
}
