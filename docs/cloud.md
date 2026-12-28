# Tauris Cloud for one private workspace

Use **@Tauris Cloud** whether your PC is on or off. ChatGPT always calls the same OAuth-protected HTTPS endpoint on Cloudflare. D1 holds deadline and entity metadata, queued changes and receipts. Workers KV stores OAuth state. Your PC syncs over outbound HTTPS when available. No terminal, tunnel, open port, domain purchase or second plugin is required.

**Use a separate deployment for each workspace.** Anyone with access to the connected ChatGPT account can use all authorized tools across projects. Keep confirmations enabled.

## Upgrade an existing connection

1. On the Windows PC and account used for setup, save your work and choose **Quit Tauris** in the system tray.
2. Extract the complete **Tauris-Cloud-1.1.3-Windows-x64.zip** into a new writable folder and double-click **Setup Tauris Cloud.cmd**. The bundle includes the precompiled Windows app. The launcher verifies its SHA-256, installs it if needed, updates the same Worker and database, checks the deployed tool names and waits for desktop sync. Sign in to Cloudflare if prompted.
3. In [ChatGPT Plugins](https://chatgpt.com/plugins), disconnect and reconnect your **existing Tauris Cloud** connection using the same URL. The old seven-tool and 43-tool authorizations keep their original permissions even after a refresh.
4. Check the hostname and the expanded permissions. Press **C** in the **same setup window** under **ONE-TIME CODE**. Paste the code into **Tauris setup code or owner secret** and click **Allow access**. Select **Refresh**, check for `add_project_item` and `bulk_add_project_items`, then start a new chat.

The [standalone updater](https://github.com/Kashumir-Kaiser/Tauris/blob/main/Update%20Tauris%20Cloud.cmd) downloads the current main branch. The source ZIP and the standalone updater can retrieve a missing installer from the public GitHub Actions archive via nightly.link. The launcher verifies the pinned archive and executable checksums before installation. If the artifact expires, use the complete Windows bundle. No setup path installs a compiler. Keep the encrypted setup files and your existing Worker URL. **Get Tauris Code.cmd** only replaces an expired code.

## Windows quick setup

1. Use **Tauris-Cloud-1.1.3-Windows-x64.zip** or [download the main branch ZIP](https://github.com/Kashumir-Kaiser/Tauris/archive/refs/heads/main.zip) and extract the **whole folder** to a short writable path. Save your work and quit Tauris from the tray.
2. Double-click **Setup Tauris Cloud.cmd**. The progress window runs automatically. Sign in to Cloudflare if prompted. If several Cloudflare accounts are available, choose the account in the setup dialog.
3. After the first sync, setup opens [ChatGPT Plugins](https://chatgpt.com/plugins). Choose **+ → Add custom MCP server**, name it **Tauris Cloud** and press **U** in the original setup window to copy the URL. Paste the HTTPS URL including `/mcp` and choose **OAuth** with automatic registration. Skip Tunnel.
4. Check the hostname on the Tauris consent page against the URL in setup. Under **ONE-TIME CODE** in the original setup window, find the line starting with `tc-`. Press **C** to copy it. Paste it into **Tauris setup code or owner secret** and click **Allow access**. Never send it in chat. Review the tools and install the private plugin. Close setup. Try the [offline test](#5-connect-chatgpt).

### Missing or expired code

1. On the same PC and Windows account, [download the updated ZIP](https://github.com/Kashumir-Kaiser/Tauris/archive/refs/heads/main.zip) and extract it to a new folder. Double-click **Get Tauris Code.cmd**. You can leave Tauris running. No deployment or desktop upgrade is needed.
2. Find **ONE-TIME CODE** in that same window. Press **C** to copy, or select the entire line beginning with `tc-` and copy it. This replaces the previous code and works once for 20 minutes.
3. The browser authorization page expires after 10 minutes. If it has been open that long, start the connection again from the existing ChatGPT plugin. Check the hostname, paste your code into **Tauris setup code or owner secret** and click **Allow access**. Keep codes and screenshots of this window private.

### Existing connections

**Switching from a tunnel.** The HTTPS plugin replaces your old tunnel connection for everyday use. Setup disables local MCP access and stops Tauris from automatically launching the old tunnel. It keeps the saved tunnel ID and key and leaves the old ChatGPT listing alone. After checking the cloud plugin, you can remove the old listing in ChatGPT. If you ran a separate manual tunnel, close it once.

**What setup does.** The launcher handles Node, a desktop upgrade if needed, D1, KV, workers.dev, the Worker, secrets, desktop pairing and the first sync. It requests background startup at Windows sign-in on initial enrollment. You can check this setting under Reminders. The Windows installer is unsigned. The launcher checks its SHA-256 against the pinned build. It never compiles Tauris on your PC.

**Updating or recovering from a timeout.** Keep the Cloudflare resources and the encrypted local files. Extract the current main ZIP and run **Setup Tauris Cloud.cmd** under the same Windows login. It checks the account and resource IDs, updates older Workers in place and preserves both secrets and any deliberate sync pause. After a failed readiness check on this version, setup resumes pairing without another upload. The code works once and expires after 20 minutes. Double-click **Get Tauris Code.cmd** if you need another after setup has finished. Reconnect your existing plugin once to grant new workspace permissions. Refresh alone updates descriptions within an existing grant. Manual cloud variables, alternate data directories and nonstandard install locations require the manual instructions below.

Setup also checks the database migration and compares the deployed MCP tool names against the bundled desktop catalog using an authenticated, read-only request to `/sync/catalog`. A cached ChatGPT tool list or an older grant still needs the steps above. A normal public MCP check returns HTTP 401 with an OAuth challenge. If the challenge header is missing, setup verifies both discovery documents on the Worker hostname. A DNS or TLS failure includes the error code. If the printed discovery link also fails in a browser, test from another network. Do not turn off certificate checks. If Cloudflare requires email verification or Workers onboarding, complete it in that account and rerun setup.

**Local records.** Keep `%LOCALAPPDATA%\TaurisCloud` private. Windows DPAPI protects the setup record and desktop token for your Windows login in `setup.bin` and `desktop.bin`. No permanent key needs copying. A separate Wrangler profile named `tauris-cloud` handles deployment. The launcher uses a randomly named Worker and matching D1 database, plus an OAuth namespace with the same name and an `-oauth` suffix. If no workers.dev subdomain exists it registers one for that account. Check the URL before approving. The short-lived verifier in D1 is removed on successful code use.

**To disconnect automatic setup**, quit Tauris, disable the Worker in Cloudflare, disconnect the ChatGPT plugin and move the two encrypted files to private backup storage. Changing the remote secrets manually breaks the matching local credentials. If you need to rotate a compromised deployment, disable it first, review any pending work, then use a fresh deployment after archiving the old local binding and encrypted records. A rotated owner secret invalidates outstanding pairing codes and grants.

The remaining steps are the manual alternative. Skip them after successful quick setup.

## 1. Build the updated app

Use a checkout of `main` that includes `cloud/`. The 1.1.1 release predates this feature. On Windows, [install the build prerequisites](../README.md#build-the-windows-installer-yourself), back up the workspace, quit Tauris from the tray, then run **Build Tauris.cmd** from the repository root. Check that **Settings → Cloudflare sync** appears. You can also run the browser host from this checkout.

## 2. Create the Cloudflare resources

Use a private Cloudflare account with Workers enabled. Set up a workers.dev subdomain when prompted. Use Node.js 24 and PowerShell from the repository root. The CLI opens your browser to sign in.

```powershell
cd cloud
npm ci
npx wrangler login
npx wrangler whoami
Copy-Item wrangler.example.jsonc wrangler.jsonc
npx wrangler d1 create tauris-cloud --update-config=false
npx wrangler kv namespace create tauris-oauth --update-config=false
```

Run the creation commands once. If the account already uses these resource names, choose fresh names and match the D1 name in the configuration. Never reuse another application's database or token namespace.

Open the ignored **cloud/wrangler.jsonc**. Replace the two all-zero values with the IDs printed by Wrangler.

| Field | Value |
| --- | --- |
| `d1_databases[0].database_id` | D1 database UUID, with hyphens |
| `kv_namespaces[0].id` | Workers KV namespace ID |

Keep the bindings `DB`, `OAUTH_KV`, `RELAY` and `AUTH_LIMIT` and the SQLite Durable Object migration. When upgrading a manual configuration, copy the new `durable_objects` and `migrations` sections from the template. The rate limit uses a numeric namespace ID. Change it if another Worker in the same account already uses that number. The Worker name defaults to `tauris-cloud`. Choose an unused Worker name before deploying to avoid overwriting a different Worker.

## 3. Deploy and set two secrets

Generate **two different random values** in a password manager. Use 64 random hexadecimal characters each. Save them separately. Enter them only at the indicated prompts. Keep them out of source control, URLs, command history and chat.

```powershell
npx wrangler d1 migrations apply DB --remote
npm run deploy
npx wrangler secret put SYNC_SECRET
npx wrangler secret put OWNER_SECRET
```

The Worker returns HTTP 503 until both secrets are configured. Keep the HTTPS URL from deployment, for example `https://tauris-cloud.example.workers.dev`. Use the same hostname for desktop sync and ChatGPT. The Worker handles OAuth registration and PKCE. You do not need a Cloudflare API token in Tauris or an OpenAI API key in the Worker.

## 4. Pair the desktop

Quit Tauris from the tray. In Windows search for **Edit environment variables for your account**, then add these **user** variables. Only use this on a trusted Windows account. Other programs running as you can read user environment variables. For a temporary trial you can instead set the variables just in the parent process that launches Tauris.

| Variable | Value |
| --- | --- |
| `TAURIS_CLOUD_URL` | The Worker HTTPS origin, without `/mcp` or `/sync` |
| `TAURIS_CLOUD_TOKEN` | The exact value of `SYNC_SECRET` |
| `TAURIS_CLOUD_TOOLS` | Set to `1` to enable entity metadata, extended queued writes and live desktop requests. Without this opt-in a manual setup keeps the original sync protocol. |
| `TAURIS_CLOUD_WORKSPACE_TOOLS` | Set to `1` alongside `TAURIS_CLOUD_TOOLS=1` for the 1.1.3 workspace actions. Reconnect the existing plugin after upgrading. |
| `TAURIS_CLOUD_WORKSPACE` | Leave unset for the normal install. If you set `TAURIS_DATA_DIR`, use the same absolute directory for both variables. |

Start Tauris again from a fresh session. Enable **Settings → Tauris Cloud → Cloudflare sync on this computer**. Refresh until the first successful sync appears. This binds D1 to your workspace. With the variables set and cloud sync enabled, sync starts automatically. The desktop normally polls every 30 seconds, checks for more work after one second when processing a batch, and backs off to five minutes on errors.

## 5. Connect ChatGPT

1. Open [ChatGPT Plugins](https://chatgpt.com/plugins) in a browser. Choose **+ → Add custom MCP server** and call it **Tauris Cloud**.
2. Choose the HTTPS connection, enter the Worker URL followed by **/mcp**, and select **OAuth** with automatic client registration. Leave manual client credentials blank. Create the private plugin. Custom MCP availability depends on your account and workspace.
3. Check that the sign-in page is on your exact Worker hostname. Enter **OWNER_SECRET** there and approve only a connection you initiated. Never enter the desktop token on this page.
4. Review all 102 tools, install the plugin and select **@Tauris Cloud** in a new chat. Use this same plugin after starting or stopping the desktop.

**Try it.** Quit Tauris and ask “@Tauris Cloud, list my open deadlines and the last sync time. Queue a test deadline for 1 April 2099 at 15:00 Asia/Ho_Chi_Minh with a 90-minute reminder. Give me the operation ID.” List open deadlines again. The new deadline should be visible immediately with `sync_status: pending`. Restart Tauris, then ask for the same operation ID again. Confirm one local entry and an applied receipt.

## What works with the PC off

The [complete audit](desktop-cloud-audit.md) maps every desktop command and explains the local exceptions. Five tools return synced data or receipts with the PC off. Another 44 accept queued changes. The remaining 53 tools need Tauris running. Check the last sync time before relying on an offline result. The desktop assigns permanent IDs and checks revisions when it syncs.

| Availability | Selected tools |
| --- | --- |
| Read synced or pending records and receipts | `list_deadlines`, `get_deadline`, `search_entities`, `get_operation_status`, `list_operations` |
| Queue scheduling and work | `create_deadline`, `update_deadline`, `schedule_work_session`, `delete_work_session` |
| Queue project membership, placement and links | `save_project`, `add_project_item`, `bulk_add_project_items`, `save_position`, `remove_project_item`, `link_items`, `bulk_link_items`, `unlink_items` |
| Queue research and tagging | `create_entity`, `bulk_create_entities`, `update_entity`, `save_research_note`, `update_research_note`, `tag_entity`, `untag_entity` |
| Queue drafts, sheets and issues | `create_document`, `create_sheet`, `update_document_info`, `create_issue`, `update_issue`, `reply_to_issue` |
| Queue for local review | `save_document`, `save_sheet`, `review_suggestion`, `review_sheet_suggestion`, `undo_deadline`, `purge_entity`, `restore_item`, `restore_point`, `restore_backup` |
| Live project, research and workspace access | `get_context`, `get_bootstrap`, `list_items`, `read_project`, `get_connections`, `search_workspace`, `get_entity_context`, `get_evidence` |
| Live documents, sources, files and history | `read_document`, `read_sheet`, `read_source`, `read_file`, `import_source`, `save_file`, `create_backup`, `preview_point` |

For example, ask **“Create a mock topic called Test Revenue. Attach a note titled Test Gross Margin with the formula (Revenue − Cost of sales) / Revenue. Give me both operation IDs.”** The note can refer to the new entity's `pending:` ID before the PC comes online. After sync, use `get_entity_context` and `search_research` to verify the link and read the saved note. A standalone note defaults to the Personal project.

Each write uses a fresh UUID. Retry identical requests with the original UUID. The desktop resolves pending references in order. For queued writes, `pending` means waiting for sync, `applied` means saved locally, and `conflict` means Tauris rejected the change. For proposed edits and requests requiring owner review, `applied` means Tauris saved the request. Check the underlying record after local approval. The Cloud requests panel handles proposal decisions, permanent entity deletion, deadline undo and restores. An owner must preview recovery before accepting a restore. Only the owner can reopen or delete deadlines. Notifications run on the PC and cannot fire before it reconnects.

### Populate and verify a project map

1. Get permanent entity IDs from live import receipts or `search_entities`. Use `project_id` of `personal` for Personal. To place one entity call `add_project_item` with `kind` of `entity`, its `id` and the project ID. Set `group`, `label`, `pinned`, `x` and `y` as needed.
2. For a large map use `bulk_add_project_items` with the project ID and up to 100 rows in `items`. Add both endpoints. Use `bulk_link_items` with up to 100 `links` per batch. Each row has `from_kind`, `from_id`, `to_kind` and `to_id`, with an optional label. Placement and linking are separate operations.
3. Check every operation ID. After sync, read each page of `read_project` with `next_offset`. Follow `next_link_offset` as `link_offset` within each page. Compare the set of member IDs and link endpoints to the requested sets, accounting for any links returned on more than one page. Page `get_connections` for individual items with many links.

### Import entities in batches

Ask **“Import these finance topics as entities. Put each definition and formula in its linked research note. Split them into batches of up to 100 and give me the operation IDs.”** The `bulk_create_entities` tool accepts 1–100 new entities and an optional note per entity. Set `project_id` on a row to select its project. Notes default to Personal. Use `summary` for definitions, formulas and analysis. Reserve `quote` for an exact source excerpt.

```json
{
  "operation_id": "30704fec-cc41-4a13-bbd3-fc94759f624b",
  "entities": [
    {
      "kind": "topic",
      "name": "Gross profit margin",
      "aliases": ["Gross margin"],
      "note": {
        "title": "Gross margin formula",
        "summary": "Gross margin = (Revenue − Cost of sales) / Revenue.",
        "tags": ["Profitability"]
      }
    },
    { "kind": "ticker", "name": "FPT Corporation", "exchange": "HOSE", "symbol": "FPT" }
  ]
}
```

Use a new UUID for each new batch. Split large notes into smaller batches to stay below the request limit. Each batch commits as one transaction. A duplicate or an invalid note rolls the whole batch back. With the PC off, search can show queued names and aliases. Wait for sync before linking to individual rows. Once applied, call `get_operation_status` with the operation ID and `live: true` for the saved entity and note IDs. Use `origin: "local"` to select an earlier local receipt if a cloud write used the same UUID.

## What the cloud stores

- **Snapshots** include deadline IDs, titles, projects, dates, time zones, priorities, statuses, reminder rules and revisions, plus entity IDs, categories, names, symbols, exchanges, aliases, revisions, inferred flags and update timestamps. `get_deadline` returns schedule metadata by default. Set `live` to true on `get_deadline`, `list_deadlines`, `search_entities` or `get_operation_status` to read the saved data directly from a running desktop.
- **Queued changes** include the arguments needed to apply them, such as incoming notes, proposed text and new cells. D1 clears those arguments and the pending entity search index on acknowledgement, including conflicts. Operation and group IDs, fingerprints, actions, timestamps, outcomes and result IDs remain for retry protection. Provider recovery history can retain older data.
- **Live calls** require Tauris running with cloud sync enabled. The app makes outbound HTTPS requests. A Cloudflare Durable Object passes requested results to ChatGPT in memory, including any requested text, cells, quotes or images. The relay never writes live results to storage. ChatGPT can retain the returned content in the conversation. An attachment import uses a short-lived ChatGPT URL and downloads directly to the desktop. It does not enter the D1 queue.

The full catalog accepts requests up to 192 KiB. Legacy grants keep their 64 KiB limit. The queue holds 500 operations and syncs up to ten at once. Live replies have an 8 MiB limit. Ask for smaller ranges or pages when needed. The schedule snapshot allows 5,000 deadlines and 2 MiB. Entity metadata allows 5,000 entries and 1 MiB. An oversized entity catalog clears the offline index and falls back to live search. The Worker uses a SQLite-backed Durable Object and stays subject to [Cloudflare usage limits](https://developers.cloudflare.com/durable-objects/platform/pricing/).

## Pause, recover or remove

- Turning off **Cloudflare sync on this computer** pauses this computer. Local MCP has its own independent switch. The remote plugin still has its last snapshot and accepts queued work. To revoke existing grants, rotate `OWNER_SECRET` using Wrangler and disconnect the plugin. To stop all remote access, disable the Worker route or delete the Worker. Rotate a compromised `SYNC_SECRET` separately and replace the desktop token.
- Before resuming, check pending requests. To discard a specific pending request, stop the desktop first and inspect the D1 console. Delete only the intended pending row by operation ID. A request already delivered to the desktop might already have taken effect.
- A restore changes the workspace epoch. Tauris blocks automatic replay against an older database. Keep sync off, review the old queue and use a fresh D1 database with migrations for a clean pairing. Quit Tauris and move `cloud-binding.json` out of its data directory only after verifying the new binding. Restart and enable Cloudflare sync. Never copy that file to a second PC to share a deployment.
- If the app reports an error, check the Worker URL, both secret names, bindings and remote migrations. HTTP 409 indicates a missing initial snapshot or a different workspace. HTTP 429 means wait and retry. A stale schedule remains visible until a successful sync. Do not enable request-body logging.
- For updates, keep the ignored configuration, run `npm ci`, apply pending remote migrations and deploy again. Removing a Worker alone leaves the database and KV namespace intact. To retire the service, remove the variables, disconnect the plugin and remove the dedicated Worker, D1 and KV resources after checking any outstanding work.

## Local checks

From `cloud/` run `npm ci`, `npm run check`, `npm test` and `npx wrangler deploy --dry-run --config wrangler.example.jsonc`. Tests use local bindings. On Linux with Python 3, OpenSSL and the Rust toolchain, run these from the repository root for the complete loopback test.

```bash
npm ci
npm run build
cargo build --locked --manifest-path src-tauri/Cargo.toml --no-default-features --bins
python3 tests/test_desktop_cloud_audit.py
python3 tests/mcp_smoke.py
python3 tests/cloud_smoke.py
```

The audit checks native dispatch and frontend actions independently of either MCP catalog. The smoke tests call all 42 stdio and 102 Cloud tools, reject invalid arguments and check a Personal map with 677 entities. With the desktop stopped, they retry all 44 queueable write types and confirm 53 live tools report that the desktop is offline. After each restart the tests read back receipts and verify the resulting changes. It uses temporary TLS credentials, a local Worker, D1, KV, a Durable Object, a staged attachment and a disposable workspace. It never connects a real ChatGPT account.

The Rust catalog test checks the full generated schemas, annotations and desktop allowlist. After intentionally changing the Rust MCP catalog, regenerate it with `TAURIS_EXPORT_MCP=1 cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features desktop_cloud_and_store`. Review the changes to `cloud/src/desktop-tools.json` and update the independent audit and exercise each new action on its supported transports. Keep the v4 snapshot frozen for previous grants.

[Cloudflare D1](https://developers.cloudflare.com/d1/get-started/) · [KV](https://developers.cloudflare.com/kv/get-started/) · [Worker secrets](https://developers.cloudflare.com/workers/configuration/secrets/) · [Workers limits](https://developers.cloudflare.com/workers/platform/limits/) · [ChatGPT connections](https://developers.openai.com/plugins/deploy/connect-chatgpt)
