# Tauris

Tauris is a personal calendar that keeps each deadline together with its reminders, draft and research notes. It works offline and saves your work on your computer.

## Quick start

Install [Node.js 24 LTS](https://nodejs.org/) with npm, [stable Rust](https://rustup.rs/) and a C/C++ compiler. From the project folder, run this in Bash.

```bash
./tauris.sh
```

The first run installs dependencies and builds the app. Open [Tauris](http://127.0.0.1:3210) and press **N** to create a deadline. For reminders, allow notifications in **Settings** and keep the tab and terminal open. Press **Ctrl+C** to stop the server.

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

Follow the [MCP setup guide](docs/MCP.md) to schedule deadlines, set reminders, save sources and suggest edits from chat. You approve draft changes in Tauris. MCP access is off by default.

[User guide and backups](docs/guide.md) · [MIT License](LICENSE)
