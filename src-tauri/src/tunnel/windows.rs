//! Windows-only credential UI, per-user secret storage and tunnel process lifetime.
use anyhow::{anyhow, bail, ensure, Result};
use std::{
    env,
    ffi::OsStr,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{
        GetLastError, SetHandleInformation, ERROR_CANCELLED, ERROR_NOT_FOUND, ERROR_NO_MORE_FILES,
        ERROR_SUCCESS, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    },
    Security::Credentials::*,
    System::{
        Diagnostics::ToolHelp::*, JobObjects::*, RemoteDesktop::ProcessIdToSessionId, Threading::*,
    },
};
use zeroize::{Zeroize, Zeroizing};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn target(id: &str) -> Result<Vec<u16>> {
    ensure!(
        !id.is_empty() && id.len() <= 256 && !id.contains('\0'),
        "Invalid connection ID."
    );
    Ok(wide(&format!("Tauris/ChatGPT/{id}")))
}

pub(super) fn prompt(hwnd: isize) -> Result<Option<String>> {
    let title = wide("Tauris • Connect ChatGPT");
    let message = wide("Paste your restricted OpenAI tunnel key in the password field. Do not enter your Windows password. Tauris saves the key in Windows Credential Manager.");
    let name = wide("Tauris ChatGPT connection");
    let dialog = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        hwndParent: hwnd as _,
        pszCaptionText: title.as_ptr(),
        pszMessageText: message.as_ptr(),
        ..Default::default()
    };
    let mut user = wide("OpenAI tunnel key");
    user.resize(CREDUI_MAX_USERNAME_LENGTH as usize + 1, 0);
    let mut password = Zeroizing::new([0u16; 257]);
    let mut save = 0;
    // SAFETY: the native modal dialog borrows our nul-terminated strings and
    // writable buffers only during this call. Do not let CredUI auto-save.
    let status = unsafe {
        CredUIPromptForCredentialsW(
            &dialog,
            name.as_ptr(),
            null(),
            0,
            user.as_mut_ptr(),
            user.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_DO_NOT_PERSIST
                | CREDUI_FLAGS_KEEP_USERNAME,
        )
    };
    match status {
        ERROR_CANCELLED => Ok(None),
        ERROR_SUCCESS => {
            let end = password
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(password.len());
            let key =
                String::from_utf16(&password[..end]).map_err(|_| anyhow!("Invalid tunnel key."))?;
            Ok(Some(key))
        }
        _ => bail!("Windows could not open the credential prompt. Try again."),
    }
}

pub(super) fn save(id: &str, key: &str) -> Result<()> {
    let mut name = target(id)?;
    let mut user = wide("OpenAI tunnel key");
    ensure!(
        !key.is_empty()
            && key.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize
            && !key.contains('\0'),
        "Invalid tunnel key."
    );
    let mut bytes = Zeroizing::new(key.as_bytes().to_vec());
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        UserName: user.as_mut_ptr(),
        CredentialBlob: bytes.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        // Persist for this Windows user on this computer, without roaming.
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: all pointers remain valid until CredWriteW copies their contents.
    ensure!(
        unsafe { CredWriteW(&entry, 0) } != 0,
        "Windows Credential Manager could not save the tunnel key."
    );
    Ok(())
}

pub(super) fn load(id: &str) -> Result<Option<String>> {
    let name = target(id)?;
    let mut ptr = null_mut();
    // SAFETY: CredReadW initializes ptr on success. The returned allocation
    // and its embedded blob are valid until exactly one CredFree below.
    unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
            if GetLastError() == ERROR_NOT_FOUND {
                return Ok(None);
            }
            bail!("Windows Credential Manager could not access the tunnel key.");
        }
        let entry = &*ptr;
        let key = if entry.CredentialBlob.is_null() || entry.CredentialBlobSize == 0 {
            None
        } else {
            let bytes = std::slice::from_raw_parts_mut(
                entry.CredentialBlob,
                entry.CredentialBlobSize as usize,
            );
            let value = std::str::from_utf8(bytes).ok().map(str::to_owned);
            bytes.zeroize();
            value
        };
        CredFree(ptr.cast());
        key.map(Some)
            .ok_or_else(|| anyhow!("Replace the unreadable tunnel key."))
    }
}

pub(super) fn forget(id: &str) -> Result<()> {
    let name = target(id)?;
    // SAFETY: name is a live, nul-terminated target scoped to this connection.
    ensure!(
        unsafe {
            CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                || GetLastError() == ERROR_NOT_FOUND
        },
        "Windows Credential Manager could not remove the tunnel key."
    );
    Ok(())
}

fn client_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("tunnel-client") && name.ends_with(".exe")
}

/// Check process names in this interactive session. Never attach to, inspect
/// arguments of, or terminate a client that we didn't launch.
pub(super) fn other_client() -> Result<bool> {
    const ERROR: &str = "Windows could not check for an existing tunnel client.";
    // SAFETY: each ToolHelp call has an initialized output structure and the
    // snapshot handle is owned and closed by this function.
    unsafe {
        let mut session = 0;
        ensure!(
            ProcessIdToSessionId(std::process::id(), &mut session) != 0,
            ERROR
        );
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(raw != INVALID_HANDLE_VALUE, ERROR);
        let snapshot = OwnedHandle::from_raw_handle(raw);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while ok != 0 {
            let name = entry
                .szExeFile
                .split(|&c| c == 0)
                .next()
                .unwrap_or_default();
            if client_name(&String::from_utf16_lossy(name)) {
                let mut other = 0;
                if ProcessIdToSessionId(entry.th32ProcessID, &mut other) != 0 && other == session {
                    return Ok(true);
                }
            }
            ok = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
        ensure!(GetLastError() == ERROR_NO_MORE_FILES, ERROR);
    }
    Ok(false)
}

pub(super) struct Child {
    job: OwnedHandle,
    process: OwnedHandle,
}

impl Child {
    pub(super) fn exited(&mut self) -> Result<bool> {
        // SAFETY: self owns a valid process handle for the entire wait.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => bail!("Windows could not check the tunnel process."),
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: this private job contains only our runtime and its children.
        // Closing the last job handle also kills the tree on a Tauris crash.
        unsafe {
            TerminateJobObject(self.job.as_raw_handle(), 1);
            WaitForSingleObject(self.process.as_raw_handle(), 2000);
        }
    }
}

fn environment(key: &str, data: &Path) -> Result<Zeroizing<Vec<u16>>> {
    ensure!(
        !key.is_empty() && !key.contains('\0') && data.is_absolute(),
        "Invalid tunnel environment."
    );
    // Build a sorted Windows environment block. No inherited provider keys,
    // custom endpoints, proxy overrides or credentials from the launching shell.
    let inherited: Vec<_> = [
        "APPDATA",
        "LOCALAPPDATA",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "WINDIR",
    ]
    .into_iter()
    .filter_map(|name| env::var_os(name).map(|v| (name, v)))
    .collect();
    let mut fields: Vec<_> = inherited.iter().map(|(n, v)| (*n, v.as_os_str())).collect();
    fields.extend([
        ("CONTROL_PLANE_API_KEY", OsStr::new(key)),
        ("TAURIS_DATA_DIR", data.as_os_str()),
    ]);
    fields.sort_unstable_by_key(|(name, _)| *name);
    // Reserve first so reallocation never leaves a second copy of the key.
    let size = 1 + fields
        .iter()
        .map(|(n, v)| n.len() + v.encode_wide().count() + 2)
        .sum::<usize>();
    let mut block = Zeroizing::new(Vec::with_capacity(size));
    for (name, value) in fields {
        ensure!(
            !value.encode_wide().any(|c| c == 0),
            "Invalid tunnel directory."
        );
        block.extend(name.encode_utf16());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

fn checked_path(path: &Path) -> Result<&str> {
    let s = path
        .to_str()
        .ok_or_else(|| anyhow!("Invalid tunnel path."))?;
    ensure!(
        path.is_absolute() && !s.contains(['\0', '"']) && !s.ends_with(['/', '\\']),
        "Invalid tunnel path."
    );
    Ok(s)
}

pub(super) fn launch(
    runtime: &Path,
    adapter: &Path,
    tunnel_id: &str,
    key: &str,
    data: &Path,
    health_file: &Path,
) -> Result<Child> {
    ensure!(
        adapter.is_absolute() && adapter.file_name() == Some(OsStr::new("tauris-mcp.exe")),
        "The Tauris MCP adapter was not found."
    );
    let directory = adapter
        .parent()
        .ok_or_else(|| anyhow!("Invalid Tauris install directory."))?;
    let command = command(runtime, tunnel_id, health_file)?;
    spawn(
        checked_path(runtime)?,
        &command,
        directory,
        &environment(key, data)?,
    )
}

fn command(runtime: &Path, tunnel_id: &str, health_file: &Path) -> Result<String> {
    ensure!(
        !tunnel_id.is_empty()
            && tunnel_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        "Invalid tunnel identifier."
    );
    let runtime = checked_path(runtime)?;
    let health_file = checked_path(health_file)?;
    // A relative executable name avoids splitting a spaced install directory
    // in the client's MCP command parser. No shell is involved.
    Ok(format!(
        r#""{runtime}" run --control-plane.tunnel-id {tunnel_id} --mcp.command ./tauris-mcp.exe --health.listen-addr 127.0.0.1:0 --health.url-file "{health_file}""#
    ))
}

fn spawn(program: &str, command: &str, cwd: &Path, environment: &[u16]) -> Result<Child> {
    const ERROR: &str =
        "Windows could not isolate the tunnel client. Restart Tauris and try again.";
    let program = wide(program);
    let mut command = wide(command);
    let cwd: Vec<u16> = cwd.as_os_str().encode_wide().chain([0]).collect();
    // A console-free Go process still needs a valid stderr handle to start
    // its stdio adapter. Allow only this inert handle to be inherited.
    let nul = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("NUL")
        .map_err(|_| anyhow!(ERROR))?;
    let io = nul.as_raw_handle();
    // SAFETY: the job and both returned handles have unique ownership. The
    // extended startup attribute is pointer-aligned, sized by Win32 and holds
    // a pointer to the live job handle until CreateProcessW returns.
    unsafe {
        ensure!(
            SetHandleInformation(io, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) != 0,
            ERROR
        );
        let raw = CreateJobObjectW(null(), null());
        ensure!(!raw.is_null(), ERROR);
        let job = OwnedHandle::from_raw_handle(raw);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32
            ) != 0,
            ERROR
        );

        // Attach atomically, so the runtime can never spawn an unowned adapter.
        let mut bytes = 0;
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut bytes);
        ensure!(bytes > 0, ERROR);
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let list = storage.as_mut_ptr().cast();
        ensure!(
            InitializeProcThreadAttributeList(list, 2, 0, &mut bytes) != 0,
            ERROR
        );
        let mut process = PROCESS_INFORMATION::default();
        let mut start = STARTUPINFOEXW::default();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.StartupInfo.dwFlags =
            STARTF_USESHOWWINDOW | STARTF_FORCEOFFFEEDBACK | STARTF_USESTDHANDLES;
        start.StartupInfo.hStdInput = io;
        start.StartupInfo.hStdOutput = io;
        start.StartupInfo.hStdError = io;
        start.lpAttributeList = list;
        let attached = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
            (&raw const raw).cast(),
            size_of::<HANDLE>(),
            null_mut(),
            null(),
        );
        let stdio = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            (&raw const io).cast(),
            size_of::<HANDLE>(),
            null_mut(),
            null(),
        );
        let started = attached != 0
            && stdio != 0
            && CreateProcessW(
                program.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
                environment.as_ptr().cast(),
                cwd.as_ptr(),
                &start.StartupInfo,
                &mut process,
            ) != 0;
        DeleteProcThreadAttributeList(list);
        ensure!(attached != 0 && stdio != 0, ERROR);
        ensure!(
            started,
            "Windows could not start the tunnel client. Check its installation and try again."
        );
        drop(OwnedHandle::from_raw_handle(process.hThread));
        Ok(Child {
            job,
            process: OwnedHandle::from_raw_handle(process.hProcess),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        time::{Duration, Instant},
    };

    const SAMPLE_ID: &str = "tunnel_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const KEY: &str = "sk-test-only-no-access";

    #[test]
    fn synthetic_credential_stays_in_its_own_slot() -> Result<()> {
        let slot = format!("test-{}", uuid::Uuid::new_v4());
        assert!(load(&slot)?.is_none());
        save(&slot, KEY)?;
        let read = load(&slot);
        forget(&slot)?;
        assert_eq!(read?.as_deref(), Some(KEY));
        assert!(load(&slot)?.is_none());
        forget(&slot)
    }

    #[test]
    fn launch_fields_are_isolated() -> Result<()> {
        let root = Path::new(r"C:\User Files\Tauris");
        let args = command(
            &root.join("runtime.exe"),
            SAMPLE_ID,
            &root.join("health url"),
        )?;
        assert!(!args.contains(KEY));
        assert!(args.contains("--mcp.command ./tauris-mcp.exe"));
        assert!(args.ends_with(r#""C:\User Files\Tauris\health url""#));
        assert!(command(&root.join("runtime.exe"), "--config file", root).is_err());
        let block = environment(KEY, root)?;
        assert!(block.ends_with(&[0, 0]));
        let fields = String::from_utf16(&block)?;
        assert!(fields.contains("CONTROL_PLANE_API_KEY=sk-test-only-no-access\0"));
        assert!(fields.contains("TAURIS_DATA_DIR=C:\\User Files\\Tauris\0"));
        assert!(!fields.contains("OPENAI_API_KEY="));
        assert!(!fields.contains("CONTROL_PLANE_BASE_URL="));
        assert!(client_name("Tunnel-Client-Runtime.EXE"));
        assert!(client_name("tunnel-client.exe"));
        assert!(!client_name("tauris-mcp.exe"));
        Ok(())
    }

    fn active(job: &OwnedHandle) -> Result<u32> {
        let mut stats = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: job remains owned and the writable output matches this query class.
        let ok = unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut stats).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                null_mut(),
            )
        };
        ensure!(ok != 0, "Job accounting failed");
        Ok(stats.ActiveProcesses)
    }

    // Stdio starts a process at startup, but the runtime skips the MCP probe.
    // A genuine initialize round trip verifies that the GUI-subsystem adapter
    // can read and write its inherited pipes without a console.
    #[derive(Default)]
    struct MockControlPlane {
        sent: bool,
        initialized: bool,
        idle_poll: bool,
    }

    impl MockControlPlane {
        fn serve(&mut self, mut stream: TcpStream) -> Result<()> {
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request)?;
            let mut auth = false;
            let mut length = 0;
            for line in reader.by_ref().lines() {
                let line = line?;
                if line.is_empty() {
                    break;
                }
                auth |= line.eq_ignore_ascii_case(&format!("Authorization: Bearer {KEY}"));
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("Content-Length") {
                        length = value.trim().parse::<u64>()?;
                    }
                }
            }
            ensure!(auth, "Missing test credential");
            let body = if request.contains("/poll") {
                if self.sent {
                    self.idle_poll = true;
                    stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")?;
                    return Ok(());
                }
                self.sent = true;
                json!({"commands": [{
                    "request_id": "req_local", "shard_token": "fixture", "channel": "main",
                    "command_type": "jsonrpc", "created_at": "2026-01-01T00:00:00Z",
                    "jsonrpc": {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                        "protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "test", "version": "1"}
                    }}
                }]})
            } else {
                if request.starts_with("POST ") && request.contains("/response") {
                    ensure!((1..=65536).contains(&length), "Unexpected response length");
                    let reply: Value = serde_json::from_reader(reader.take(length))?;
                    ensure!(
                        reply["request_id"] == "req_local"
                            && reply["resp_json"]["id"] == 1
                            && reply["resp_json"]["result"]["serverInfo"]["name"] == "tauris",
                        "Tauris did not complete the MCP handshake."
                    );
                    self.initialized = true;
                }
                json!({})
            };
            let body = body.to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
            Ok(())
        }
    }

    #[test]
    fn packaged_runtime_uses_local_control_plane_and_owns_the_adapter() -> Result<()> {
        let Some(runtime) = env::var_os("TAURIS_TEST_RUNTIME") else {
            return Ok(());
        };
        super::super::check_runtime(Path::new(&runtime))?;
        let adapter = env::var_os("TAURIS_TEST_ADAPTER").expect("Missing test adapter");
        let folder = tempfile::Builder::new().prefix("Tauris test ").tempdir()?;
        let root = folder.path();
        std::fs::copy(adapter, root.join("tauris-mcp.exe"))?;
        let file = root.join("health URL");
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        // Only this fixture may override the runtime's control plane.
        let mut args = command(Path::new(&runtime), SAMPLE_ID, &file)?;
        args.push_str(&format!(
            " --control-plane.base-url http://{}",
            listener.local_addr()?
        ));
        let mut child = spawn(
            checked_path(Path::new(&runtime))?,
            &args,
            root,
            &environment(KEY, root)?,
        )?;
        let start = Instant::now();
        let mut control = MockControlPlane::default();
        while start.elapsed() < Duration::from_secs(25) {
            ensure!(
                !child.exited()?,
                "Test runtime exited before polling the loopback control plane."
            );
            if let Ok((stream, _)) = listener.accept() {
                control.serve(stream)?;
            }
            if control.initialized && control.idle_poll && file.is_file() {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        ensure!(control.sent, "Missing local poll");
        ensure!(control.initialized, "Missing initialize response");
        ensure!(control.idle_poll, "Polling did not resume");
        ensure!(
            std::fs::read_to_string(&file)?.starts_with("http://127.0.0.1:"),
            "Missing local health URL"
        );
        ensure!(
            super::super::probe(&file) == Some("connected"),
            "Expected a successful loopback tunnel check"
        );
        ensure!(active(&child.job)? >= 2, "The stdio adapter did not start");
        ensure!(other_client()?, "The runtime should be detectable");
        let job = child.job.try_clone()?;
        drop(child);
        for _ in 0..100 {
            if active(&job)? == 0 {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        bail!("Tunnel or adapter still running after quit")
    }
}
