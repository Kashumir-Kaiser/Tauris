# Tauris

Tauris is a local workspace for deadlines, documents, spreadsheets and research. Writing, search and English OCR work offline.

## Install on Windows 11 or 10 (x64)

If you already have **Tauris-Setup-x64.exe**, double-click it and complete the installer. For everyday use, open **Tauris** from Start or the desktop. Closing the window keeps reminders running in the system tray. Choose **Quit Tauris** in the tray to stop it.

To build from this project, install [Node.js](https://nodejs.org/) 24 or newer with npm, [stable x64 MSVC Rust](https://rustup.rs/) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** and a Windows SDK. Node 26 works too.

1. Extract the entire ZIP to a writable folder. If the browser server is running, press **Ctrl+C** in its terminal.
2. Double-click **Build Tauris.cmd**. The first build downloads dependencies and can take several minutes.
3. Follow the installer that opens automatically. A reusable copy stays in `release\Tauris-Setup-x64.exe`.

The installed app includes the MCP adapter and uses your existing local workspace. See [Windows setup, troubleshooting and launch checks](docs/windows.md).

## Run in a browser from source

Install [Node.js 24 LTS](https://nodejs.org/) with npm, [stable Rust](https://rustup.rs/) and a C/C++ compiler. On Debian or Ubuntu, also install `pkg-config` and `libssl-dev`. From the project folder, run this in Bash.

```bash
./tauris.sh
```

The first run installs dependencies and builds the app. Open [Tauris](http://127.0.0.1:3210) and choose **Projects** to start with a draft, sheet or book. Press **N** to create a deadline. For reminders, allow notifications in **Settings** and keep the tab and terminal open. Press **Ctrl+C** to stop the server.

Open a filing beside a [research notebook](docs/guide.md#books-lectures-and-saved-links). Track [financial entities](docs/guide.md#financial-entities) across projects and [recover a previous save](docs/guide.md#find-a-saved-version).

[Link your research](docs/guide.md#projects) on the map or [send a chart to a draft](docs/guide.md#sheets-and-finance) with its formulas. Highlight a passage or cells to flag an issue.

## Commands

| Command | What it does |
| --- | --- |
| `./tauris.sh build` | Build the web app and MCP adapter |
| `./tauris.sh test` | Run checks, unit tests, MCP and browser tests |
| `./tauris.sh test quick` | Check types and run unit tests |
| `./tauris.sh audit` | Write the [local audit](docs/guide.md#local-audit) to `reports/audit/index.html` |
| `./tauris.sh start desktop` | Run the desktop app |
| `./tauris.sh help` | Show all commands |

The full test suite needs Python 3. Desktop builds need [Tauri’s platform dependencies](https://v2.tauri.app/start/prerequisites/).

## ChatGPT and Codex

Follow the [MCP setup guide](docs/MCP.md) to share a focused issue, look up a page or slide and check calculations from chat. You approve changes to existing sheets and drafts in Tauris. MCP access is off by default.

[User guide and backups](docs/guide.md) · [MIT License](LICENSE)
