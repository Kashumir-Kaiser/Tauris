# <img src="src/mark.svg" width="36" alt=""> Tauris

Tauris is a local workspace for deadlines, documents, spreadsheets and research. Writing, search and English OCR work offline.

## Install on Windows 11 or 10 (x64)

[Download Tauris for Windows](https://github.com/Kashumir-Kaiser/Tauris/releases/latest/download/Tauris-Setup-x64.exe) · [Releases and checksums](https://github.com/Kashumir-Kaiser/Tauris/releases)

Double-click **Tauris-Setup-x64.exe** once, then open **Tauris** from Start or the desktop. The installer is unsigned and may show a SmartScreen warning. It downloads WebView2 if needed. Closing the window keeps reminders and sync running in the tray. **Quit Tauris** stops desktop activity. The Cloudflare endpoint stays available.

To upgrade, [back up your workspace](docs/windows.md#protect-your-work) and quit Tauris first.

## Connect ChatGPT once

**Use Tauris Cloud with the PC on or off.** Use the precompiled **Tauris-Cloud-1.1.3-Windows-x64.zip** bundle or [download the project ZIP](https://github.com/Kashumir-Kaiser/Tauris/archive/refs/heads/main.zip), extract it, quit Tauris from the tray and double-click **Setup Tauris Cloud.cmd**. Sign in to Cloudflare if prompted. In ChatGPT Plugins, use the displayed HTTPS URL, OAuth and the one-time setup code. [Windows setup and troubleshooting](docs/cloud.md#windows-quick-setup)

**Already using Tauris Cloud?** [Update the existing connection](docs/cloud.md#upgrade-an-existing-connection) with the bundled setup or the standalone Windows updater. Neither compiles Tauris on your PC. Keep the same Worker URL, D1 database and plugin. Disconnect and reconnect the same plugin once to approve the expanded tools. Older authorizations keep their original seven or 43 tools until you do.

**@Tauris Cloud** offers [102 tools](docs/desktop-cloud-audit.md). With the PC off, you can search synced deadlines and entities, check receipts and queue 44 kinds of changes, including [batch imports](docs/cloud.md#import-entities-in-batches) and [Personal map placement and linking](docs/cloud.md#populate-and-verify-a-project-map). Tauris applies queued work when it reconnects. Live reads of files, project layouts and full records require the running desktop. Requested content travels to ChatGPT through Cloudflare. Files and Windows alerts stay on the PC.

Setup turns off the [optional local adapter](docs/MCP.md#windows-setup). Neither a tunnel nor an open terminal is required.

## Android companion

[Download Tauris Mobile for Android 11+](https://github.com/Kashumir-Kaiser/Tauris/releases/latest/download/Tauris-Mobile.apk) · [Pair your phone](docs/mobile.md)

Use **Settings → Phone access** in the Windows app to pair over Wi-Fi. Read your deadlines, documents and sheets offline, including charts and images. Your screen lock protects the copy on your phone.

## Build the Windows installer yourself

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

[User guide and backups](docs/guide.md) · [MIT License](LICENSE)

[Maintainer guide for publishing both installers](docs/releases.md)
