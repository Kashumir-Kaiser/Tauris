# Tauris

Tauris keeps deadlines, reminders, documents, research and spreadsheets together on your computer. It works offline.

## Quick start

Install [Node.js 24 LTS](https://nodejs.org/) with npm, [stable Rust](https://rustup.rs/) and a C/C++ compiler. From the project folder, run this in Bash.

```bash
./tauris.sh
```

The first run installs dependencies and builds the app. Open [Tauris](http://127.0.0.1:3210) and press **N** to create a deadline. For reminders, allow notifications in **Settings** and keep the tab and terminal open. Press **Ctrl+C** to stop the server.

Open **Sheets** to model a loan, budget or cash flow. [Send a table or chart to a draft](docs/guide.md#sheets-and-finance) with the formulas behind it.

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

Follow the [MCP setup guide](docs/MCP.md) to schedule deadlines, save sources and check calculations from chat. You approve changes to existing sheets and drafts in Tauris. MCP access is off by default.

[User guide and backups](docs/guide.md) · [MIT License](LICENSE)
