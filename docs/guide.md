# Using Tauris

[Quick start](../README.md) · [Connect ChatGPT or Codex](MCP.md) · [Backup and recovery](#backup-and-recovery) · [Tests](#tests)

## Plan and write

| Task | How |
| --- | --- |
| Create | Press **N** outside the editor. Choose a project, due date, optional time, time zone, word target and reminders. Creating from **Today** opens the draft. Use **+** beside **Projects** to add a project. |
| Schedule | Drag a deadline in **Calendar**, or focus it and press **Shift + Left/Right** for one day or **Shift + Up/Down** for one week. Add a work session to reserve writing time. |
| Find | **Ctrl/Cmd + K** searches deadlines, drafts and notes. Click a deadline to open its draft. |
| Write | Type **/** at the start of a paragraph to insert a block. Tauris autosaves. **Ctrl/Cmd + S** saves immediately. **Version history** restores earlier drafts as new revisions. |
| Cite | In **Research**, save a quotation, source, page, interpretation, tags and optional file up to 32 MB. Type **@** to cite it. Click a citation to see the preserved excerpt, even after editing the note. |
| Review | Accept or reject AI proposals in **Suggested edits**. Ask for a fresh suggestion if the draft has changed. |
| Export | Choose **Markdown**, **Research trail** or **Print or save PDF**. Desktop files go to the workspace’s `exports/` folder. Browser downloads use your usual location. Choose PDF output in the print dialog. |

Use **Documents** to complete, reopen, archive or trash deadlines. Recover them from **Archive → Archived** or **Archive → Trash**. Daily maintenance removes trashed deadlines after 30 days. Older backups may still contain them.

Switch themes with the sun or moon. **Settings → Appearance** offers **Light**, **Dark** and **System** (default). Printed pages stay light.

## Reminders

Timed deadlines default to alerts 24 hours and 2 hours before the deadline. Date-only alerts default to 9 AM on the due date in the saved time zone and 24 hours earlier. Change the offsets, choose a specific time or remove all reminders. Tauris skips past offsets on creation. If a clock change skips or repeats your chosen time, choose another time.

- **Browser** — Keep the server and tab open. Allow notifications under **Settings → Reminders** or in the browser’s site settings.
- **Desktop** — Closing the window leaves Tauris running in the tray. Enable **Start in the background when I sign in** if desired. **Quit** in the tray stops the app.

Use **Send test** to check delivery. Focus settings can silence alerts. A sleeping or powered-off computer misses on-time alerts. Tauris groups pending reminders by deadline on resume.

## Backup and recovery

**Settings → Local data** shows the active workspace. The defaults depend on your operating system.

| System | Directory |
| --- | --- |
| Windows | `%LOCALAPPDATA%\TaurisData` |
| macOS | `~/Library/Application Support/Tauris` |
| Linux | `$XDG_DATA_HOME/Tauris` or `~/.local/share/Tauris` |

Protect the workspace and backups with your OS account and disk encryption. Tauris stores files without application-level encryption. Never share `bridge.json` or expose the local browser port publicly.

1. Choose **Back up now**. Copy the entire dated folder from `backups/`, including `tauris.db`, `attachments/` and `manifest.json`.
2. Place it in the destination workspace’s `backups/` directory. If the original database cannot open, use a new empty workspace via `TAURIS_DATA_DIR`. Keep the damaged copy until you verify recovery.
3. Start Tauris. In **Settings → Restore points**, select **Restore** for a trusted snapshot. Tauris verifies the database and attachments, backs up your current workspace and disables MCP. Check a draft, citation and attachment before reconnecting.

With saved deadlines, Tauris backs up daily while active. It keeps the latest seven automatic backups, one per week for four weeks and one per month for six months. Manual, pre-restore and secondary copies stay available independently.

## Packaged builds

Quit the desktop app before running the web server against the same workspace, and vice versa.

- **Debian-based x86-64 Linux** — Open the `.deb` in the software installer. Launch **Tauris**. The package includes `tauris-web` and `tauris-mcp`.
- **Standalone browser version** — Extract `Tauris-linux-x64.tar.gz`, run `./tauris-web` inside the extracted folder and open the printed address. Keep `dist/` beside both executables.
- **From source** — After `./tauris.sh build`, copy the project’s `dist/` directory and both executables from `src-tauri/target/release/` into one folder. Windows executables end in `.exe`.
- **Desktop packaging** — Install [Tauri’s platform prerequisites](https://v2.tauri.app/start/prerequisites/). Run `./tauris.sh build desktop` for an NSIS installer, Debian package or macOS app in `src-tauri/target/release/bundle/`.

On Windows, use Git Bash, Rust’s MSVC toolchain and Visual Studio C++ build tools for source builds. Desktop builds also need WebView2. If a ZIP lost executable permissions, use `bash tauris.sh`.

## Optional settings

Set variables before launch. For example, `TAURIS_PORT=4000 ./tauris.sh start` changes the browser port for one run.

| Variable | Purpose |
| --- | --- |
| `TAURIS_DATA_DIR` | Workspace directory. Give the MCP adapter the same absolute path. |
| `TAURIS_BACKUP_DIR` | Existing absolute directory for extra manual and automatic copies. Prefer a separate drive. |
| `TAURIS_PORT` | Browser port on `127.0.0.1`, default `3210`. |
| `TAURIS_DIST` | Browser asset directory containing the built `index.html`. |
| `CHROMIUM_PATH` | Browser executable for tests. |

## Tests

Run from the project folder. The launcher isolates test data and ignores configured workspace and backup paths. The portable suite uses Python 3, rustfmt and Clippy alongside the [source prerequisites](../README.md). Browser tests use installed Chromium or Chrome when available, otherwise Playwright downloads headless Chromium.

| Command | Coverage |
| --- | --- |
| `./tauris.sh test` | Portable formatting, lint, types, unit, MCP and browser checks |
| `./tauris.sh test quick` | Types, frontend and Rust tests without a browser |
| `./tauris.sh test mcp` | Local MCP integration without an account |
| `./tauris.sh test browser` | Browser workflows and contrast |
| `./tauris.sh test desktop` | Desktop Rust checks and tests |
| `./tauris.sh test native` | Linux desktop smoke test |
| `./tauris.sh test perf` | Backend timings for 10,000 deadlines, 50,000 notes and a 30,000-word draft |
| `TAURIS_PERF_QUICK=1 ./tauris.sh test perf` | Smaller benchmark dataset |

The Linux smoke test needs the desktop prerequisites, Xvfb, xauth, D-Bus, xdotool, ImageMagick, Tesseract with English data and Python 3.

On the supplied Linux cloud computer, run `source /workspace/tauris-tools/env.sh` once per shell. For its isolated WebKit libraries, use `/workspace/tauris-tools/with-sdk ./tauris.sh test native`.
