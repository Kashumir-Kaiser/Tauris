# Connect Tauris to ChatGPT or Codex

The local app owns scheduling, writing and storage. A separate `tauris-mcp` executable speaks MCP over standard input and output. It forwards a limited set of commands to the running app using a per-launch credential on loopback. No inbound internet port is required.

## Prepare the local bridge

1. The Debian package includes `/usr/bin/tauris-mcp`. The standalone browser archive includes `tauris-mcp` beside `tauris-web`. If you are working from source, build the adapter from the project root using the Rust and compiler prerequisites in the [README](../README.md).

   ```sh
   cargo build --release --no-default-features --locked --manifest-path src-tauri/Cargo.toml --bin tauris-mcp
   ```

2. Use the absolute path to the packaged adapter or your compiled binary. Source builds place it at `src-tauri/target/release/tauris-mcp` on Linux or macOS and `src-tauri\target\release\tauris-mcp.exe` on Windows. Keep the binary in a location only trusted users can modify.
3. Start Tauris, open Settings and enable MCP access. Keep Tauris running while using the tools. The desktop host can remain in the system tray. The same operating system user should launch both programs. If using `TAURIS_DATA_DIR`, pass the same absolute path to both.
4. Choose one of the following clients. The adapter waits for a client to start the MCP handshake and does not present an interactive command prompt.

The data directory contains a private `bridge.json` file. Never share this file, expose a Tauris port publicly, or forward the local browser server to a ChatGPT plugin. Treat any program with access to your local account as trusted. Keep MCP disabled when you do not need it.

## ChatGPT on the web

A private custom MCP connection needs access to the ChatGPT plugin feature and to a Secure MCP Tunnel. Check both before creating anything. Access depends on your account, workspace and security policy. This local stdio adapter relies on your private tunnel for access control and has no independent ChatGPT user login. Use a personal workspace and a tunnel only you can use. Do not publish or share it. [OpenAI custom MCP access](https://developers.openai.com/api/docs/guides/custom-mcp-server)

1. Follow the [Secure MCP Tunnel guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels) to install the official `tunnel-client` and create a private tunnel associated with your personal Platform organization and intended ChatGPT workspace. Creating the tunnel requires **Tunnels Read + Manage**. The runtime key and plugin operator need **Tunnels Read + Use**.
2. Supply the restricted key to the tunnel client through the `CONTROL_PLANE_API_KEY` environment variable using your secret manager. Keep it out of prompts, command arguments, project files and logs. Tauris does not need an API key.
3. Replace the tunnel identifier and executable path in the commands below. Use a path without spaces for this example. Run initialization once, then run diagnostics and keep the tunnel client running.

   ```sh
   tunnel-client help quickstart
   tunnel-client init --sample sample_mcp_stdio_local --profile tauris --tunnel-id tunnel_REPLACE_ME --mcp-command "/absolute/path/to/tauris-mcp"
   tunnel-client doctor --profile tauris --explain
   tunnel-client run --profile tauris
   ```

4. In [ChatGPT Plugins](https://chatgpt.com/plugins), choose **Add custom MCP server**, name it Tauris, and select **Tunnel**. Choose your tunnel and the option for no additional server authentication. If an administrator requires additional authentication or others can use this tunnel, stop here. This adapter is for one private account. Review the discovered tools and keep confirmation prompts enabled for changes. [Connection and testing instructions](https://developers.openai.com/plugins/deploy/connect-chatgpt)
5. Install the private plugin, select it in a new conversation using `@Tauris`, and try the verification prompts below. Never send private content until you have verified the access scope.

The tunnel relays requests and responses through OpenAI. Any returned notes, draft passages or deadline details may enter the conversation. Local storage alone does not guarantee that this content stays on your machine.

## Local Codex

A locally running Codex client can launch the adapter directly. Replace the example path and restart the client after registration. [Codex MCP configuration](https://developers.openai.com/codex/mcp/)

```sh
codex mcp add tauris -- /absolute/path/to/tauris-mcp
codex mcp list
```

On Windows, use the full path to the `.exe`. A local Codex registration applies to that client. Connecting ChatGPT on the web requires the separate tunnel setup above.

## Verify access

Try these requests using a disposable test assignment. Check the app after each one.

1. “Use Tauris to tell me my current timezone and project names.”
2. “Create a Tauris test deadline called Economics exercise for August 25, 2099 at 3 PM Europe/London. Set a one-hour reminder and show me the saved schedule.”
3. “Save a research note on that deadline titled Practice, with the exact quote ‘This is sample evidence.’ Then propose a paragraph citing that note.”
4. Open the draft in Tauris. The proposal should be pending. Accept it and open the citation to check the exact excerpt.
5. Turn off MCP access in Tauris Settings and retry the first request. Data access should fail, even if the client still displays the cached list of tools. Move the test deadline to Trash in Tauris. Stop the tunnel client when finished.

If tool discovery works but the first read fails, verify Tauris is running, access is enabled, and the user and workspace paths match. If discovery fails, check the executable path, tunnel status, workspace association and account permissions. Refresh **Last request** under **Settings → MCP access** to check local activity. This indicator cannot show whether ChatGPT or the tunnel is currently online.

## Tool contract

| Operations | Behavior |
| --- | --- |
| `get_context`, `list_deadlines`, `get_deadline`, `list_work_sessions`, `list_reminders` | Read local context and the schedule. |
| `create_deadline`, `update_deadline`, `schedule_work_session` | Create a workspace or change the schedule. Updates require the current deadline revision. |
| `read_document`, `propose_document_edit` | Read all or selected blocks. Suggest a change against the document revision. Only the person using Tauris can accept it. |
| `search_research`, `save_research_note`, `get_evidence`, `get_research_trail` | Find or add evidence, see earlier quotations and inspect how they were cited. The assistant cannot overwrite an existing note. |
| `search_workspace` | Search titles and snippets across deadlines, notes and drafts. |

Each write needs a fresh, nonempty `operation_id` of at most 128 bytes. Retry an uncertain write with the same identifier and inputs. Reusing an identifier with different inputs fails. Receipts expire after approximately 30 days. Use `get_deadline` or `read_document` to recover from a stale revision. A changed request needs a fresh identifier. A draft suggestion accepts newline-separated paragraphs, headings prefixed by `#`, `##` or `###`, and citations in the form `[[evidence_id]]`.

For long documents use `read_document` with `outline_only` set to true first, then request the relevant `block_ids`. The tools `list_deadlines`, `list_reminders` and `search_research` return up to 20 items by default. Set `limit` to a value from 1 to 100 and pass `next_offset` as `offset` on the next call until the response returns null.

## Local integration test

These commands build debug binaries and exercise the full stdio protocol against an isolated temporary workspace. The test never connects to ChatGPT and does not require an API key.

```sh
cargo build --locked --manifest-path src-tauri/Cargo.toml --bin tauris-web --bin tauris-mcp
python3 tests/mcp_smoke.py
```
