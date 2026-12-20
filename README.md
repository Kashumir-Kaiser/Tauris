# Tauris

A personal calendar, editor and research notebook. A deadline owns a draft, its notes, reminder rules and work sessions. SQLite stores your workspace on your computer. The app works offline. Google Calendar, Docs and Notion are design references. Tauris uses its own local data.

## Use a packaged Linux build

On a recent Debian-based x86-64 desktop, open the `.deb` in your software installer and launch **Tauris**. This installs the desktop app, `tauris-web` and `tauris-mcp`. Use the desktop app if you want reminders after you close the window.

For the standalone browser version, extract `Tauris-linux-x64.tar.gz`, open a terminal inside the extracted Tauris folder and run `./tauris-web`. Open [the local workspace](http://127.0.0.1:3210) and keep the terminal and tab open. The folder includes the MCP adapter. Keep the `dist` folder next to the executables. Your workspace lives separately in your personal data directory.

## Start on Windows

Install stable [Rust](https://rustup.rs/) with the MSVC toolchain, [Node.js 24 LTS](https://nodejs.org/), the Visual Studio C++ build tools and WebView2. See [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). Open a terminal in the folder containing this README.

```powershell
npm ci
npm run tauri -- dev
```

For an installable Windows build, run the following on Windows.

```powershell
npm run package:windows
```

Launch the resulting installer under `src-tauri\target\release\bundle\nsis`. The release build also produces `src-tauri\target\release\tauris-mcp.exe`. Use the installed app to check notification history, the system tray and the link handler on your computer. This is a personal, unsigned build. The desktop shell also builds on Linux and macOS with the relevant Tauri prerequisites.

## Run in a browser

For a local browser window, install Node.js 24, Rust stable and a C/C++ compiler for bundled SQLite. This command builds the interface and starts a Rust host without the native desktop plugins.

```sh
npm ci
npm run web
```

Open [Tauris on this computer](http://127.0.0.1:3210). Keep the terminal and a browser tab open for alerts. Use **Settings → Allow notifications**. Stop the host with Ctrl+C. The browser server binds to IPv4 loopback and checks the browser origin. Use it on a trusted personal machine. Local processes can access the web host. Never expose or forward this port to the internet.

For repeat use, run `npm run build` and `npm run build:tools` once, then start `src-tauri/target/release/tauris-web` directly. You can copy the executable, `tauris-mcp` and the `dist` directory into one folder. Windows executables have the `.exe` extension.

The browser host and desktop app share a workspace. Quit the desktop app from the tray before launching the browser host, or stop the browser host before launching the desktop app. A workspace lock prevents running duplicate reminder engines.

## Use the workspace

Use the moon or sun in the top bar to switch themes. **Settings → Appearance** lets you select Light, Dark or System. System is the default and follows changes to your device theme. Tauris saves your choice locally. Project markers adapt to each background while keeping the stored project color. Printed drafts and PDF exports stay on light paper.

1. Press **N** to create a deadline. Choose the project, date, optional time, timezone, word target and reminders. Creating from Today opens the draft. Use the plus beside Projects to add a project.
2. Use **Calendar** to see month, week or agenda. Drag a deadline, or focus it and use **Shift + arrow keys** to move it. Add a work session to reserve writing time.
3. Click the deadline to open the draft. Type **/** at the beginning of a paragraph to add a block. Use **Ctrl/Cmd + S** to flush a save or let Tauris autosave. The editor keeps versions and can restore an earlier draft.
4. Open **Research** in the editor. Add an exact quotation, source and page, your interpretation, tags and an optional file. Use **@** to insert a citation. Clicking it retrieves the preserved excerpt even after later edits. Each file may be up to 32 MB.
5. Review proposed edits under the sparkle icon. A stale suggestion cannot overwrite a changed draft. **Export** offers Markdown, a research trail and the system print dialog for PDF. Desktop files appear under the data folder in `exports`. Browser downloads use your usual download location.
6. Find drafts and research with **Ctrl/Cmd + K**. Complete, reopen, archive or move items to trash from Documents. Trashed deadlines are retained for 30 days before daily maintenance removes them. Older backups may still include them.

### Reminders

Timed deadlines default to 24 hours and two hours before the due time. Date-only deadlines use 9 AM in their saved timezone on the due date and one day earlier. You can replace those defaults, add explicit timestamps or remove every reminder. Past offsets are skipped when you first schedule a deadline. Clock changes that make the chosen local time invalid or ambiguous require a different time.

On desktop, closing the window keeps the app running in the tray. Enable startup in Settings if desired. A sleeping or powered-off computer cannot deliver on time. The scheduler groups missed pending reminders by deadline on resume. OS focus or notification settings may silence alerts. Use **Settings → Send test** on your device. The browser version depends on an open tab and cannot supply the desktop tray or autostart.

## Connect ChatGPT

See [MCP setup, private tunnel and verification](docs/MCP.md). Start Tauris and turn on **Settings → MCP access**. ChatGPT web requires a compatible account and a private Secure MCP Tunnel. Local Codex can use the stdio adapter directly. The desktop app never needs your OpenAI API key.

Try this once connected.

> Create an Economics essay due November 20, 2028 at 11:59 PM in Europe/London. Target 2,500 words. Remind me seven days, three days and six hours before. Propose an outline in the attached draft and give me the deadline link.

The assistant can create and reschedule deadlines, save sourced research, and propose edits. Only you can approve proposed changes. MCP access starts disabled. Information returned to the assistant passes through its provider. No sync service or analytics is built in.

## Data and recovery

The exact path is visible in **Settings → Local data**. The default folder is `%LOCALAPPDATA%\TaurisData` on Windows, `~/Library/Application Support/Tauris` on macOS and `$XDG_DATA_HOME/Tauris` or `~/.local/share/Tauris` on Linux. Protect this directory and all backups with your OS account and disk encryption. Files are stored without application-level encryption. Never share `bridge.json`.

Use **Back up now** before moving computers. Each dated backup folder contains a consistent SQLite snapshot, attachments and a SHA-256 manifest. Automatic snapshots run daily while active, retaining the latest seven and representatives of the last four weeks and six months. Manual and pre-restore snapshots are kept. To keep a secondary copy, set `TAURIS_BACKUP_DIR` to a trusted, existing absolute directory on a separate drive before launching. Secondary copies are independent of local retention.

Copy a complete snapshot into the destination data folder's `backups` directory. Start Tauris, open **Settings → Restore points**, and choose Restore. A restore validates the snapshot, makes a recovery copy of the current workspace and disables MCP. Only restore backups you trust. If the original database cannot open, launch with an empty `TAURIS_DATA_DIR`, then restore from the copied folder. Keep your damaged profile until you have checked all your work.

| Optional environment variable | Use |
| --- | --- |
| `TAURIS_DATA_DIR` | Dedicated personal data directory. Use the same absolute path for the MCP adapter. |
| `TAURIS_BACKUP_DIR` | Additional destination for automatic and manual backups. |
| `TAURIS_PORT` | Browser port, default 3210. |
| `TAURIS_DIST` | Browser asset directory containing the built index.html. |
| `CHROMIUM_PATH` | System Chromium executable for testing. |

## Development and tests

```sh
npm ci
npm run check
npm run format:check
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo build --locked --manifest-path src-tauri/Cargo.toml --bin tauris-web --bin tauris-mcp
python3 tests/mcp_smoke.py
npx playwright install chromium
npm run test:e2e
npm run tauri -- build --debug --no-bundle -- --locked
```

Use installed Chromium through `CHROMIUM_PATH` instead of downloading the Playwright browser where available. Tests use isolated temporary profiles. The MCP smoke test needs no credentials. The opt-in benchmark seeds 10,000 deadlines, 50,000 notes and a 30,000-word draft. It measures command latency separately from WebView paint, notifications and network latency.

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml --test performance -- --ignored --nocapture
```

Set `TAURIS_PERF_QUICK=1` for a small fixture. On the supplied Linux cloud computer, run `source /workspace/tauris-tools/env.sh` before development commands. For the native smoke test, use a bundled debug build from the last step above and run the following.

```sh
xvfb-run -a -s '-screen 0 1600x1000x24' dbus-run-session -- /workspace/tauris-tools/with-sdk tests/native-smoke.sh
```
