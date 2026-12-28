# Connect Tauris to ChatGPT or Codex

**For one ChatGPT connection whether the PC is on or off, [set up Tauris Cloud](cloud.md#windows-quick-setup).** Use its HTTPS URL and OAuth. You can skip the rest of this page.

## Optional local access

Use this setup for the optional local adapter. Tauris Cloud includes these 42 tools plus 59 more workspace tools and the queue reader. See the [complete command audit](desktop-cloud-audit.md) for project membership, map layout, files, recovery and review permissions. Local MCP can stay off.

The local app owns scheduling, writing and storage. A separate `tauris-mcp` executable speaks MCP over standard input and output. It forwards a limited set of commands to the running app using a per-launch credential on loopback. No inbound internet port is required.

## Windows setup

The [Windows installer](windows.md) includes OpenAI’s tunnel runtime. Use a private tunnel that only you can access. If your current ChatGPT plugin already works, keep it and its tunnel ID.

1. Stop the old tunnel once with **Ctrl+C** in its PowerShell window. Quit any separate tunnel launcher. Tauris leaves other processes alone.
2. Open **Settings → Advanced · Local MCP access**, turn local access on and select **Connect tunnel**. Check the suggested ID from your `tauris.yaml` profile or paste your tunnel ID. Only the ID is imported. Custom commands, keys and server addresses from a profile are ignored.
3. Leave **Start Tauris in the tray at Windows sign-in** checked for automatic startup. Select **Enter key in Windows**. Paste the restricted runtime key in the Windows dialog’s password field. Never type your Windows password or paste the key into chat.
4. **Test connection** checks the runtime’s readiness and successful communication with OpenAI. The first poll can take a minute. Ask your existing ChatGPT plugin to list projects to check the complete connection. **Last request** shows local MCP activity from any client.

For a new connection, first [create a private tunnel](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels) in the intended organization and workspace. Creating one requires **Tunnels Read + Manage**. Use only **Tunnels Read + Use** for the runtime key and plugin operator. In [ChatGPT Plugins](https://chatgpt.com/plugins) add a custom MCP server, select **Tunnel**, choose the same ID and use no additional server authentication only for a private, single-user connection. Review the tools and keep confirmations enabled. Your account must support both features.

Tauris uses Windows Credential Manager for this user and PC. The nonsecret tunnel ID lives in `chatgpt.json` outside the database and recovery snapshots. The runtime receives the key in its private process environment. Treat other programs running as your Windows account as trusted. Never share `bridge.json` or expose the browser server to the internet.

Close the window to leave the tunnel running in the tray. **Quit Tauris** stops the managed processes. Reopening Tauris reconnects, and network interruptions retry automatically. The sign-in preference is under **Settings → Reminders**. Turning **MCP access** off pauses the tunnel and blocks new assistant requests. Restoring a workspace also disables access.

Use **Reconnect** to restart a stalled connection or **Replace key** to rotate credentials. **Disconnect** removes the saved ID and key from this PC. It leaves local Codex access and the sign-in preference unchanged. To revoke the key or remove a plugin remotely, use your OpenAI account. If a key was previously saved in a script or shell history, rotate it.

## Manual setup for other hosts and local Codex

1. The [Windows installer](windows.md) includes `%LOCALAPPDATA%\Tauris\tauris-mcp.exe` by default. Paste `%LOCALAPPDATA%\Tauris` in the Explorer address bar and copy the full path to the adapter for your client. The Debian package includes `/usr/bin/tauris-mcp`. The standalone browser archive includes `tauris-mcp` beside `tauris-web`. If you are working from source, build the adapter from the project root using the Rust and compiler prerequisites in the [README](../README.md).

   ```bash
   ./tauris.sh build mcp
   ```

2. Use the absolute path to the packaged adapter or your compiled binary. Source builds place it at `src-tauri/target/release/tauris-mcp` on Linux or macOS and `src-tauri\target\release\tauris-mcp.exe` on Windows. Keep the binary in a location only trusted users can modify.
3. Start Tauris, open Settings and enable MCP access. Keep Tauris running while using the tools. The desktop host can remain in the system tray. The same operating system user should launch both programs. If using `TAURIS_DATA_DIR`, pass the same absolute path to both.
4. Choose one of the following clients. The adapter waits for a client to start the MCP handshake and does not present an interactive command prompt.

The data directory contains a private `bridge.json` file. Never share this file, expose a Tauris port publicly, or forward the local browser server to a ChatGPT plugin. Treat any program with access to your local account as trusted. Keep MCP disabled when you do not need it.

## ChatGPT on the web with a manual tunnel

A private custom MCP connection needs access to the ChatGPT plugin feature and to a Secure MCP Tunnel. Check both before creating anything. Access depends on your account, workspace and security policy. This local stdio adapter relies on your private tunnel for access control and has no independent ChatGPT user login. Use a personal workspace and a tunnel only you can use. Do not publish or share it. [OpenAI custom MCP access](https://developers.openai.com/api/docs/guides/custom-mcp-server)

1. Follow the [Secure MCP Tunnel guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels) to install the official `tunnel-client` and create a private tunnel associated with your personal Platform organization and intended ChatGPT workspace. Creating the tunnel requires **Tunnels Read + Manage**. The runtime key and plugin operator need **Tunnels Read + Use**.
2. Supply the restricted key to the tunnel client through the `CONTROL_PLANE_API_KEY` environment variable using your secret manager. Keep it out of prompts, command arguments, project files and logs. The standalone adapter requires no separate key.
3. Replace the tunnel identifier and executable path in the commands below. Use a path without spaces for this example. Run initialization once, then run diagnostics and keep the tunnel client running.

   ```sh
   tunnel-client help quickstart
   tunnel-client init --sample sample_mcp_stdio_local --profile tauris --tunnel-id tunnel_REPLACE_ME --mcp-command "/absolute/path/to/tauris-mcp"
   tunnel-client doctor --profile tauris --explain
   tunnel-client run --profile tauris
   ```

4. In [ChatGPT Plugins](https://chatgpt.com/plugins), choose **Add custom MCP server**, name it Tauris, and select **Tunnel**. Choose your tunnel and the option for no additional server authentication. If an administrator requires additional authentication or others can use this tunnel, stop here. This adapter is for one private account. Review the discovered tools and keep confirmation prompts enabled for changes. [Connection and testing instructions](https://developers.openai.com/plugins/deploy/connect-chatgpt)
5. Install the private plugin, select it in a new conversation using `@Tauris`, and try the verification prompts below. Never send private content until you have verified the access scope.

The tunnel relays requests and responses through OpenAI. Returned notes, draft passages, deadline details, spreadsheet data and formulas may enter the conversation. Limit sheet reads to the ranges you need. Local storage alone does not guarantee that this content stays on your machine.

## Local Codex

A locally running Codex client can launch the adapter directly. Replace the example path and restart the client after registration. [Codex MCP configuration](https://developers.openai.com/codex/mcp/)

```sh
codex mcp add tauris -- /absolute/path/to/tauris-mcp
codex mcp list
```

On Windows, use the full path to the `.exe`. A local Codex registration applies to that client. For ChatGPT on the web, use the [Cloud connection](cloud.md#windows-quick-setup) or the optional tunnel above.

## Work on a highlight

After upgrading, reopen Tauris and refresh the plugin’s tool list. Restart any manually managed adapter. The local adapter exposes 42 tools. Turn on **Settings → MCP access** only when you intend to share context. The connection can search across projects, including saved files. Focus tells ChatGPT where to start. It still has access to other projects. The plugin does not send your workspace automatically.

1. Open a flagged passage or cell range in Tauris. Add supporting links and select **Focus for ChatGPT**. In chat, ask “Read my focused issue, check the formula against the lecture and reply with the page number. Propose a correction if needed.”
2. ChatGPT can read the selection, earlier and current context, replies, links and limited evidence previews. It can request the next pages, specific slide pictures, the relevant range or the linked draft. Returned text and images can enter the chat.
3. **Review** each proposal in Tauris. You decide whether to apply it and when to resolve the thread. A stale selection needs review or reattachment. Keep the draft or sheet open if you want to see live updates.

### Start with a ChatGPT attachment

When the connected client supports [ChatGPT file parameters](https://developers.openai.com/plugins/reference), attach a book, slide deck or picture and ask “Import this into my Corporate Finance project, link it to my draft and save your explanation as a research note.” Confirm the project and file. Tauris downloads the attachment over HTTPS using the temporary file reference. Only supported OpenAI delivery hosts are accepted. The download address stays out of stored notes, activity and receipts. If the attachment is unavailable, add it through **Projects → Library → Upload files**.

Keep the desktop app or browser tab open for local indexing and rendering. For a scanned page, run **English OCR** locally if you want searchable text. ChatGPT can also inspect a requested picture and describe it in a linked note. Verify any transcription against the page before quoting it. For slide layout, link a PDF export. Tauris extracts text, speaker notes and individual pictures from PPTX.

## Verify access

Try these requests using a disposable test assignment. Check the app after each one.

1. “Use Tauris to tell me my current timezone and project names.”
2. “Create a Tauris test deadline called Economics exercise for August 25, 2099 at 3 PM Europe/London. Set a one-hour reminder and show me the saved schedule.”
3. “Save a research note on that deadline titled Practice, with the exact quote ‘This is sample evidence.’ Then propose a paragraph citing that note.”
4. Open the draft in Tauris. The proposal should be pending. Accept it and open the citation to check the exact excerpt.
5. “Create a sheet called Prices for the exercise. Put 30 in A2 and double it with a formula in B2. Propose changing A2 to 35.” Review the proposed edit in Tauris. After accepting, check that B2 displays 70.
6. Turn off MCP access in Tauris Settings and retry the first request. Data access should fail, even if the client still displays the cached list of tools. Remove the test sheet and move the test deadline to Trash in Tauris. Stop any manually managed tunnel when finished.

If tool discovery works but the first read fails, verify Tauris is running, access is enabled, and the user and workspace paths match. If discovery fails, check the executable path, tunnel status, workspace association and account permissions. Refresh **Last request** under **Settings → MCP access** to check local activity. This indicator cannot show whether ChatGPT or the tunnel is currently online.

## Tool contract

| Operations | Behavior |
| --- | --- |
| `get_context`, `list_deadlines`, `get_deadline`, `list_work_sessions`, `list_reminders` | Read local context and the schedule. |
| `create_deadline`, `update_deadline`, `schedule_work_session` | Create a workspace, schedule a session, or edit and complete an open deadline at its current revision. Only the owner can reopen, archive or trash deadlines in Tauris. |
| `read_document`, `propose_document_edit` | Read all or selected blocks. Suggest a change against the document revision. Only the person using Tauris can accept it. |
| `list_sheets`, `read_sheet` | Find sheets by deadline. Read a saved range with formulas and any computed values available for the exact revision. |
| `create_sheet`, `propose_sheet_edit` | Create a new sheet or propose changes for review. Only the person using Tauris can apply changes or delete a sheet. |
| `search_research`, `save_research_note`, `get_evidence`, `get_research_trail` | Find or add evidence, see earlier quotations and inspect how they were cited. The assistant cannot overwrite an existing note. |
| `search_workspace` | Search titles and snippets across projects, issues, indexed sources, deadlines, sheets, notes and drafts. |
| `read_project`, `get_connections`, `link_items` | Page through a project, check incoming and outgoing links and add a relationship to existing items. A retry cannot rename a user’s link. |
| `list_issues`, `get_issue_context`, `create_issue`, `reply_to_issue` | Find and annotate text, figures and ranges. Append a reply at the current thread revision. Only you can reattach, edit, delete or resolve a thread. |
| `list_sources`, `search_sources`, `read_source`, `read_source_image` | Locate indexed materials and read requested pages, slides and pictures. Images use MCP image content. |
| `get_source_passage`, `list_source_notes` | Read one page, paragraph, selection or timed cue and find the research notes attached to its source. |
| `search_entities`, `get_entity_context`, `list_entity_tags`, `suggest_entities` | Look up research entities, related items, tags and possible mentions without changing the workspace. |
| `create_entity`, `tag_entity` | Add a ticker, sector, macro indicator, counterparty or topic. Associate an existing item with an entity. |
| `bulk_create_entities` | [Import 1–100 entities](cloud.md#import-entities-in-batches) with optional linked notes in a single transaction. |
| `get_operation_status`, `get_recovery_status` | Check saved receipts and local recovery progress. Restoring a workspace or an individual item requires the local app. |
| `import_source` | Save an explicitly requested ChatGPT attachment to a project. It never accepts a local path. |

Each write needs a fresh, nonempty `operation_id` of at most 128 bytes. Retry an uncertain write with the same identifier and inputs. Reusing an identifier with different inputs fails. Receipts expire after approximately 30 days. Use `get_deadline` or `read_document` to recover from a stale revision. A changed request needs a fresh identifier. A draft suggestion accepts newline-separated paragraphs, headings prefixed by `#`, `##` or `###`, and citations in the form `[[evidence_id]]`.

For long documents use `read_document` with `outline_only` set to true first, then request the relevant `block_ids`. The tools `list_deadlines`, `list_reminders` and `search_research` return up to 20 items by default. Set `limit` to a value from 1 to 100 and pass `next_offset` as `offset` on the next call until the response returns null.

### Targeted reads and proposals

- Start with `get_context.focus`. Use `read_project` with `project_id` and optional `kind`, `query`, `limit` and `offset`. Use `document_id` for project drafts with no deadline.
- Read `get_issue_context` with the issue `id`. Follow the tool arguments on evidence previews to inspect more than the first five excerpts or 8 KiB. Check `stale` first. For a reply use the thread’s `revision`. For an edit, send the file’s current revision and `issue_id`.
- For one plain text selection, use `propose_document_edit` with `mode` set to `replace_selection`, plus `block_id`, `from`, `to`, `original` and `text`. Use the segment’s zero-based UTF-16 offsets, ending just after the selection. Only single-line text inside one paragraph or heading can be replaced this way. For a figure or a selection spanning incompatible formatting, leave a reply.
- `search_sources` returns snippets with page numbers. Request `read_source` with `id`, a one-based `page` and optional `limit`. Responses stop at 2 MiB of text. `read_source_image` takes the same ID and page, plus an optional one-based slide picture number in `image`. If a preview is pending, keep Tauris open and retry.
- Use `save_research_note` with `project_id` or `document_id`, `source_id` and `source_page`. A verbatim `quote` must match the indexed passage when a page is specified. Keep AI interpretations in `summary`. Only you can edit the personal note body.

### Cite a passage or a transcript

Use **Library** to upload SRT, WebVTT or timestamped UTF-8 text. You can also paste a transcript. For plain text, start a line with a time and an optional speaker, such as `[01:22] Sam: Revenue increased.` A line without a speaker or time can continue the previous cue. Tauris preserves the original locally. This feature reads supplied transcripts and does not generate speech recognition or invented timestamps.

1. Ask “Find the quote about revenue in my interview and show me the exact speaker and time before adding it to the draft.” Start with `search_sources`. The returned `page` identifies a one-based page, slide, section or transcript cue. Timestamps use milliseconds.
2. Request `get_source_passage` with `{"id":"SOURCE_ID","page":4,"paragraph":2}` or `{"id":"SOURCE_ID","start_ms":82000}`. The former uses the indexed paragraph number on that page. These numbers refer to nonempty lines of extracted text. PDF layout, columns and line wrapping can differ from print. Check the page image when layout matters. A cue with no recorded end time can be located by the latest known start time.
3. To quote only part of a page, provide zero-based UTF-16 `start` and exclusive `end` offsets in that page’s indexed text. Request the precise range when identical wording occurs more than once. Pass the returned `quote` and `source_anchor` unchanged to `save_research_note`, along with `source_id`, project or document ID, a title and an operation ID. Tauris checks that the selected words, page and cue metadata match. Use the returned `evidence_id` in a document proposal.
4. Check linked notes with `list_source_notes` and `source_id`. Reopen a saved version with `get_evidence`. A selection can be `exact`, `moved`, `ambiguous` or `missing` after indexing changes. Recheck a moved quote. Ask the user to verify ambiguous or missing evidence against the original. The preserved excerpt stays unchanged.

### Find related research

Try “Show me my research on this ticker and where it appears in my valuation project.” Use `search_entities` first. Check the exchange and symbol if more than one item matches. Call `get_entity_context` with the entity ID, adding a `project_id` or item `kind` to narrow the results. Use `list_entity_tags` to distinguish manual tags from automatic mentions. `suggest_entities` finds existing names and aliases in supplied text.

When asked to create an entity, choose `ticker`, `sector`, `macro_indicator`, `counterparty` or `topic` as the kind. Tickers require a symbol. `tag_entity` takes the existing item’s `kind` and `id` plus the `entity_id`. New deadlines, sheets and research notes can include an `entity_ids` array. Explicit markers such as `$AAPL`, `$NASDAQ:AAPL`, `@FedRate` or `@{Central bank}` in new deadlines and notes can register an unambiguous ticker or topic. Imported sources, quotations and sheets do not create entities automatically.

### Check a partial or interrupted request

Give each write its own `operation_id`. For related writes, reuse one optional `group_id` of 1–128 bytes. The group lets you check which steps completed. Each write commits separately.

- Call `get_operation_status` with a single `operation_id` for a saved result, or pass the `group_id` alone for summaries of up to 50 receipts. Pass `next_offset` as `offset` to continue. A missing receipt can also mean it expired. Check current items before repeating a request.
- Call `get_recovery_status` to compare the latest saved sequence with the archived sequence and see pending work. Inspect warnings and verify backups in the local app. The assistant cannot restore, undo or delete your data.

### Work with sheets

1. Call `list_sheets` with an optional `deadline_id`. To create a sheet, supply an `operation_id`, a `title`, an optional `deadline_id` and a `cells` object. Use uppercase addresses from A1 through CV10000. A blank sheet uses `{}`. For example, `{"A2":{"raw":"30","format":"currency"},"B2":{"raw":"=A2*2"}}` stores a number and a formula. Prefix text that starts with an equals sign with an apostrophe to keep it literal.
2. Call `read_sheet` with the sheet `id` and an optional `range` such as `A2:B2`. The `raw` field holds the saved input. Check `values_available` and the presence of each `value` before quoting results. The open Tauris app calculates results. If a read arrives before calculation finishes, the adapter requests an update. When values are missing, keep the app open and retry. Results over the 8 MB cache limit remain unavailable. Never infer that a missing value is zero.
3. To suggest edits, send `propose_sheet_edit` the `id`, saved `revision`, new `operation_id`, an optional `reason` and a `changes` map such as `{"A2":"35"}`. Each proposal can cover up to 500 cells. Accept or reject it in Tauris. A change to an unrelated cell can coexist with the proposal. A conflict in any target cell blocks the whole patch. Read the sheet again and prepare a fresh proposal.
4. To include a range in a draft, insert `[[sheet:sheetId:revision:A1:B6:table]]` on a separate line in `propose_document_edit` text, replacing the sheet ID and sheet revision. The proposal itself still uses the current **document** revision. Choose `table`, `bar` or `line`, and specify both corners even for a single cell (`A1:A1`). Each figure can include at most 500 cells, 20 columns and 100 rows. Refresh the proposal if the source sheet changes before acceptance.

## Local integration test

With Rust and Python 3 installed, run the command below to build the test binaries and exercise the stdio protocol in a temporary workspace. This test runs locally without a ChatGPT connection or API key.

```bash
./tauris.sh test mcp
```
