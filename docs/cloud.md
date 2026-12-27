# Tauris Cloud for one private workspace

Use **@Tauris Cloud** whether your PC is on or off. ChatGPT always calls the same OAuth-protected HTTPS endpoint on Cloudflare. D1 holds deadline metadata and queued changes. Workers KV stores OAuth state. Your PC syncs over outbound HTTPS when available. No terminal, tunnel, open port, domain purchase or second plugin is required.

**Use a separate deployment for each workspace.** Anyone with access to the connected ChatGPT account can use the seven tools. Keep confirmations enabled.

## Windows quick setup

1. [Download the main branch ZIP](https://github.com/Kashumir-Kaiser/Tauris/archive/refs/heads/main.zip) and extract the **whole folder** to a short writable path. Save your work and quit Tauris from the tray.
2. Double-click **Setup Tauris Cloud.cmd**. The progress window runs automatically. Sign in to Cloudflare if prompted. If several Cloudflare accounts are available, choose the account in the setup dialog.
3. After the first sync, setup opens [ChatGPT Plugins](https://chatgpt.com/plugins). Choose **+ → Add custom MCP server**, name it **Tauris Cloud** and press **U** in the original setup window to copy the URL. Paste the HTTPS URL including `/mcp` and choose **OAuth** with automatic registration. Skip Tunnel.
4. Check the hostname on the Tauris consent page against the URL in setup. Under **ONE-TIME CODE** in the original setup window, find the line starting with `tc-`. Press **C** to copy it. Paste it into **Tauris setup code or owner secret** and click **Allow access**. Never send it in chat. Review the tools and install the private plugin. Close setup. Try the [offline test](#5-connect-chatgpt).

### Missing or expired code

1. On the same PC and Windows account, [download the updated ZIP](https://github.com/Kashumir-Kaiser/Tauris/archive/refs/heads/main.zip) and extract it to a new folder. Double-click **Get Tauris Code.cmd**. You can leave Tauris running. No deployment or desktop upgrade is needed.
2. Find **ONE-TIME CODE** in that same window. Press **C** to copy, or select the entire line beginning with `tc-` and copy it. This replaces the previous code and works once for 20 minutes.
3. The browser authorization page expires after 10 minutes. If it has been open that long, start the connection again from the existing ChatGPT plugin. Check the hostname, paste your code into **Tauris setup code or owner secret** and click **Allow access**. Keep codes and screenshots of this window private.

### Existing connections

**Switching from a tunnel.** The HTTPS plugin replaces your old tunnel connection for everyday use. Setup disables local MCP access and stops Tauris from automatically launching the old tunnel. It keeps the saved tunnel ID and key and leaves the old ChatGPT listing alone. After checking the cloud plugin, you can remove the old listing in ChatGPT. If you ran a separate manual tunnel, close it once.

**What setup does.** The launcher handles Node, a desktop upgrade if needed, D1, KV, workers.dev, the Worker, secrets, desktop pairing and the first sync. It requests background startup at Windows sign-in on initial enrollment. You can check this setting under Reminders. Windows may ask for approval of missing Rust and Microsoft build tools. If WinGet is unavailable, install the [Windows prerequisites](../README.md#build-the-windows-installer-yourself) and rerun setup.

**Updating or recovering from a timeout.** Keep the Cloudflare resources and the encrypted local files. Extract the current main ZIP and run **Setup Tauris Cloud.cmd** under the same Windows login. It checks the account and resource IDs, updates older Workers in place and preserves both secrets and any deliberate sync pause. After a failed readiness check on this version, setup resumes pairing without another upload. The code works once and expires after 20 minutes. Double-click **Get Tauris Code.cmd** if you need another after setup has finished. Existing HTTPS connections can use Refresh in ChatGPT to pick up new tool descriptions. Manual cloud variables, alternate data directories and nonstandard install locations require the manual instructions below.

A normal public MCP check returns HTTP 401 with an OAuth challenge. If the challenge header is missing, setup verifies both discovery documents on the Worker hostname. A DNS or TLS failure includes the error code. If the printed discovery link also fails in a browser, test from another network. Do not turn off certificate checks. If Cloudflare requires email verification or Workers onboarding, complete it in that account and rerun setup.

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

Keep the bindings `DB`, `OAUTH_KV` and `AUTH_LIMIT`. The rate limit uses a numeric namespace ID. Change it if another Worker in the same account already uses that number. The Worker name defaults to `tauris-cloud`. Choose an unused Worker name before deploying to avoid overwriting a different Worker.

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
| `TAURIS_CLOUD_WORKSPACE` | Leave unset for the normal install. If you set `TAURIS_DATA_DIR`, use the same absolute directory for both variables. |

Start Tauris again from a fresh session. Enable **Settings → Tauris Cloud → Cloudflare sync on this computer**. Refresh until the first successful sync appears. This binds D1 to your workspace. With both variables set and cloud sync enabled, sync starts automatically. The desktop normally polls every 30 seconds, checks for more work after one second when processing a batch, and backs off to five minutes on errors.

## 5. Connect ChatGPT

1. Open [ChatGPT Plugins](https://chatgpt.com/plugins) in a browser. Choose **+ → Add custom MCP server** and call it **Tauris Cloud**.
2. Choose the HTTPS connection, enter the Worker URL followed by **/mcp**, and select **OAuth** with automatic client registration. Leave manual client credentials blank. Create the private plugin. Custom MCP availability depends on your account and workspace.
3. Check that the sign-in page is on your exact Worker hostname. Enter **OWNER_SECRET** there and approve only a connection you initiated. Never enter the desktop token on this page.
4. Review the seven tools, install the plugin and select **@Tauris Cloud** in a new chat. Use this same plugin after starting or stopping the desktop.

**Try it.** Quit Tauris and ask “@Tauris Cloud, list my open deadlines and the last sync time. Queue a test deadline for 1 April 2099 at 15:00 Asia/Ho_Chi_Minh with a 90-minute reminder. Give me the operation ID.” List open deadlines again. The new deadline should be visible immediately with `sync_status: pending`. Restart Tauris, then ask for the same operation ID again. Confirm one local entry and an applied receipt.

## What the cloud stores

| Tool | What it does |
| --- | --- |
| `list_deadlines`, `get_deadline` | Read the latest desktop snapshot plus pending creations and completions. Includes open, completed and archived deadlines, excluding trash. Filter by status, project or local dates. |
| `list_operations` | Check pending, applied and conflicting actions. Pending deadline requests are visible here and in the schedule. |
| `create_deadline` | Queue a deadline and its blank local draft. Supply local date or minute, IANA timezone and optional project, priority and reminders. |
| `update_deadline` | Queue completion of an open deadline at a specific revision. No reopening, archiving or deletion. |
| `create_sheet` | Queue a blank sheet with an optional synced deadline link. |
| `propose_document_edit` | Queue up to 4,000 UTF-16 code units of new text for a deadline draft. Applied means the proposal reached Tauris. You still review it locally. |

D1 receives workspace and deadline IDs, titles, project names, dates, time zones, priorities, statuses, reminder rules, deadline and draft revisions, sync times and queued arguments. It clears arguments, including proposed text, on acknowledgement. Operation IDs, fingerprints, actions, timestamps, outcomes and result IDs remain for replay protection. Provider recovery history can retain older data. Use non-sensitive titles and never paste file contents into queued requests.

Existing draft bodies, deadline descriptions, cells, formulas, attachments, research notes, local paths and backups stay on the PC. **Notifications still run locally.** An offline request cannot trigger a Windows alert before the PC reconnects. Do not rely on offline reminders for urgent deadlines.

A new deadline gets a read-only `pending:` ID until Tauris assigns its permanent UUID. You can still use that original ID for lookups after sync. Wait for sync before editing a new deadline or linking it to another item. Check `list_operations` if a change conflicts with a desktop edit.

Every write uses a fresh UUID. Retry the same request with its original UUID. Changed input with that UUID is rejected. The local writer rechecks the target and revision before applying changes. On conflict, inspect the current schedule and submit a new request if appropriate. The queue accepts up to 500 pending actions and delivers up to ten per poll. Snapshots are limited to 5,000 deadlines and a 2 MiB sync request. Changes send a new metadata snapshot, with D1 updating changed rows only. Unchanged polls omit the snapshot. Free-tier quotas and CPU limits still apply, especially for large schedules.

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
python3 tests/cloud_smoke.py
```

The test uses temporary TLS credentials, a local Worker, D1, KV and a disposable workspace. It intercepts the OAuth callback locally and restarts the real browser host. It never connects a real ChatGPT account.

[Cloudflare D1](https://developers.cloudflare.com/d1/get-started/) · [KV](https://developers.cloudflare.com/kv/get-started/) · [Worker secrets](https://developers.cloudflare.com/workers/configuration/secrets/) · [Workers limits](https://developers.cloudflare.com/workers/platform/limits/) · [ChatGPT connections](https://developers.openai.com/plugins/deploy/connect-chatgpt)
