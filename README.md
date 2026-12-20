# Tauris

Tauris is a local workspace for deadlines, documents, spreadsheets and research. Writing, search and English OCR work offline.

## Quick start

Install [Node.js 24 LTS](https://nodejs.org/) with npm, [stable Rust](https://rustup.rs/) and a C/C++ compiler. On Debian or Ubuntu, also install `pkg-config` and `libssl-dev`. From the project folder, run this in Bash.

```bash
./tauris.sh
```

The first run installs dependencies and builds the app. Open [Tauris](http://127.0.0.1:3210) and choose **Projects** to start with a draft, sheet or book. Press **N** to create a deadline. For reminders, allow notifications in **Settings** and keep the tab and terminal open. Press **Ctrl+C** to stop the server.

[Link your research](docs/guide.md#projects) on the map or [send a chart to a draft](docs/guide.md#sheets-and-finance) with its formulas. Highlight a passage or cells to flag an issue.

## Commands

| Command | What it does |
| --- | --- |
| `./tauris.sh build` | Build the web app and MCP adapter |
| `./tauris.sh test` | Run checks, unit tests, MCP and browser tests |
| `./tauris.sh test quick` | Check types and run unit tests |
| `./tauris.sh start desktop` | Run the desktop app |
| `./tauris.sh help` | Show all commands |

The full test suite needs Python 3. Desktop builds need [Tauri’s platform dependencies](https://v2.tauri.app/start/prerequisites/).

## ChatGPT and Codex

Follow the [MCP setup guide](docs/MCP.md) to share a focused issue, look up a page or slide and check calculations from chat. You approve changes to existing sheets and drafts in Tauris. MCP access is off by default.

[User guide and backups](docs/guide.md) · [MIT License](LICENSE)
