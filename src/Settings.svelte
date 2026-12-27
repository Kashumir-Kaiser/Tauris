<script lang="ts">
  import { onMount, tick } from 'svelte'
  import Recovery from './Recovery.svelte'
  import ChatGPT from './ChatGPT.svelte'
  import PhoneAccess from './PhoneAccess.svelte'
  import Keyboard from '@lucide/svelte/icons/keyboard'
  import Cloud from '@lucide/svelte/icons/cloud'
  import {
    Bell,
    BellRing,
    Cable,
    ChevronDown,
    Copy,
    HardDrive,
    History,
    Monitor,
    Moon,
    Palette,
    RefreshCw,
    Sun
  } from './icons'
  import { call, fail, native, notify, type Settings, type Theme } from './api'

  let {
    version,
    activeTheme,
    themeSaving,
    setTheme,
    deadlineShortcut,
    toggleDeadlineShortcut
  }: {
    version: number
    activeTheme: Theme
    themeSaving: boolean
    setTheme: (theme: Theme) => Promise<void>
    deadlineShortcut: boolean
    toggleDeadlineShortcut: () => void
  } = $props()
  const themes = [
    { value: 'light', icon: Sun, label: 'Light' },
    { value: 'dark', icon: Moon, label: 'Dark' },
    { value: 'system', icon: Monitor, label: 'System' }
  ] as const
  const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })
  const browserPermission = () => ('Notification' in window ? Notification.permission : 'unsupported')

  let prefs = $state<Settings>()
  const cloud = $derived(prefs?.cloud_status)
  let desktop = $state<{ autostart: boolean; notifications: boolean; chatgpt: boolean }>()
  let permission = $state(browserPermission())
  let backups = $state<string[]>([])
  let backupPath = $state('')
  let chosen = $state('')
  let confirmation: HTMLDialogElement
  let busy = $state('')
  let error = $state('')
  let generation = 0

  function describeBackup(name: string) {
    const matched = /^(\d{4}-\d{2}-\d{2})_(\d{2})-(\d{2})-(\d{2})-\d+-(.+)$/.exec(name)
    if (!matched) return name
    const [, date, hour, minute, second, kind] = matched
    const when = new Date(date + 'T' + hour + ':' + minute + ':' + second + 'Z')
    const label =
      kind === 'auto'
        ? 'Automatic'
        : kind === 'manual'
          ? 'Manual'
          : kind === 'before-upgrade'
            ? 'Before upgrade'
            : 'Before restore'
    return isNaN(+when) ? name : dateFormat.format(when) + ' · ' + label
  }

  async function refresh() {
    const seq = ++generation
    try {
      const next = await call<Settings>('get_settings')
      if (seq !== generation) return
      prefs = next
      const list = await call<string[]>('list_backups')
      if (seq === generation) {
        backups = list
        error = ''
      }
    } catch (err) {
      if (seq === generation) error = String(err)
    }
  }

  $effect(() => {
    void version
    void refresh()
  })

  onMount(() => {
    if (native)
      call('native_status')
        .then((status) => {
          desktop = status
        })
        .catch(fail)
    function focused() {
      permission = browserPermission()
      void refresh()
    }
    window.addEventListener('focus', focused)
    return () => window.removeEventListener('focus', focused)
  })

  async function run(key: string, work: () => Promise<void>) {
    if (busy) return
    busy = key
    try {
      await work()
    } catch (err) {
      fail(err)
    } finally {
      busy = ''
    }
  }

  function save(patch: Pick<Settings, 'assistant'>) {
    return run('saving', async () => {
      await call('set_preferences', patch)
      await refresh()
    })
  }

  function alertTest() {
    return run('alert', async () => {
      if (native) await call('test_notification')
      else {
        permission = await Notification.requestPermission()
        if (permission !== 'granted') return
        new Notification('Tauris', { body: 'Your deadline reminders will appear here.' })
      }
      notify('Test sent. Check your device’s notification center.')
    })
  }

  function backup() {
    return run('backup', async () => {
      const created = await call('create_backup')
      backupPath = created.path
      await refresh()
      notify(created.warning || 'Backup created', Boolean(created.warning))
    })
  }

  async function confirm(name: string) {
    chosen = name
    await tick()
    confirmation.showModal()
  }

  function restore() {
    return run('restore', async () => {
      try {
        await call('restore_backup', { name: chosen })
        window.location.reload()
      } finally {
        confirmation.close()
      }
    })
  }
</script>

<div class="preferences">
  <h1>Settings</h1>
  {#if error}
    <p role="alert" class="error">{error}</p>
    <button class="secondary" onclick={refresh}>Retry</button>
  {/if}
  {#if prefs}
    <section>
      <div class="row">
        <div class="description">
          <h2><Palette size={16} /> Appearance</h2>
          <p>System follows your device theme.</p>
        </div>
        <div class="themes" role="group" aria-label="Theme">
          {#each themes as theme}
            <button
              aria-pressed={activeTheme === theme.value}
              disabled={!!busy || themeSaving}
              onclick={() => setTheme(theme.value)}
            >
              <theme.icon size={15} />{theme.label}
            </button>
          {/each}
        </div>
      </div>
    </section>

    <section>
      <div class="row">
        <div class="description">
          <h2><Keyboard size={16} /> <label for="deadline-shortcut">New deadline shortcut</label></h2>
          <p id="shortcut-help">
            Press N to create a deadline outside text fields and sheets. This setting applies to this device.
          </p>
        </div>
        <button
          id="deadline-shortcut"
          aria-label="New deadline shortcut"
          type="button"
          class="toggle"
          role="switch"
          aria-checked={deadlineShortcut}
          aria-describedby="shortcut-help"
          onclick={toggleDeadlineShortcut}
        ></button>
      </div>
    </section>

    <section>
      <div class="row">
        <div class="description">
          <h2><Bell size={16} /> Reminders</h2>
          {#if native}
            <p>
              Reminders run in the system tray when you close this window. Keep your computer awake for
              on-time alerts.
            </p>
          {:else if permission === 'unsupported'}
            <p>Use the desktop app for notifications on this device.</p>
          {:else if permission === 'denied'}
            <p>Allow notifications in your browser’s site settings, then return here.</p>
          {:else}
            <p>Keep this tab open for reminders. The desktop app also runs in the system tray.</p>
          {/if}
        </div>
        {#if native || (permission !== 'denied' && permission !== 'unsupported')}
          <button class="secondary" onclick={alertTest} disabled={!!busy || desktop?.notifications === false}>
            <BellRing size={15} />{!native && permission === 'default' ? 'Allow notifications' : 'Send test'}
          </button>
        {/if}
      </div>
      {#if native && desktop}
        <div class="row login">
          <label for="autostart">Start in the background when I sign in</label>
          <button
            type="button"
            class="toggle"
            id="autostart"
            role="switch"
            aria-label="Start in the background when I sign in"
            aria-checked={desktop.autostart}
            disabled={!!busy}
            onclick={() =>
              run('login', async () => {
                desktop = await call('set_autostart', { enabled: !desktop?.autostart })
              })}
          ></button>
        </div>
      {/if}
    </section>

    {#if native}
      <section><PhoneAccess /></section>
    {/if}

    <section>
      <div class="row">
        <div class="description">
          <h2><Cable size={16} /> <label for="assistant">MCP access</label></h2>
          <p>
            Assistants connected to this computer can search all projects, read pages and images, import
            files, update deadlines, add research and discuss issues. Requested content can enter chat. Only
            you can approve edits to existing documents and sheets or resolve issues.
          </p>
          {#if cloud?.configured}
            <p>
              Turning this off pauses local sync. ChatGPT can still read synced deadlines and queue changes
              until you disable the Worker in Cloudflare.
            </p>
          {/if}
        </div>
        <button
          class="toggle"
          type="button"
          id="assistant"
          role="switch"
          aria-label="MCP access"
          aria-checked={prefs.assistant}
          disabled={!!busy}
          onclick={() => save({ assistant: !prefs?.assistant })}
        ></button>
      </div>
      <div class="activity">
        <span class={{ enabled: prefs.assistant }}>{prefs.assistant ? 'Enabled' : 'Disabled'}</span>
        <span>
          {prefs.last_call
            ? 'Last request ' + dateFormat.format(new Date(prefs.last_call * 1000))
            : 'No requests this session'}
        </span>
        <button
          class="icon"
          aria-label="Refresh last MCP request"
          title="Refresh last MCP request"
          onclick={refresh}
        >
          <RefreshCw size={13} />
        </button>
      </div>
      {#if desktop?.chatgpt}
        <ChatGPT
          enabled={prefs.assistant}
          autostart={desktop.autostart}
          refreshDesktop={async () => {
            desktop = await call('native_status')
          }}
        />
      {/if}
      <details>
        <summary>
          <ChevronDown size={15} />
          {desktop?.chatgpt ? 'New plugin or local Codex setup' : 'Connect ChatGPT or Codex'}
        </summary>
        <ol>
          {#if desktop?.chatgpt}
            <li>
              Create a private OpenAI tunnel and a restricted runtime key with Tunnels Read and Use. Connect
              above.
            </li>
            <li>
              In ChatGPT Plugins, add a custom MCP server using the same tunnel. Keep your existing plugin if
              already connected.
            </li>
          {:else}
            <li>
              Run Tauris with MCP access enabled. Use the bundled <code>tauris-mcp</code> or build it from source.
            </li>
            <li>
              Configure a private OpenAI Secure MCP Tunnel to launch the adapter over stdio. Add that tunnel
              in ChatGPT Plugins and keep its client running.
            </li>
          {/if}
          <li>
            For local Codex, run <code>codex mcp add tauris -- /path/to/tauris-mcp</code> with the adapter path.
          </li>
        </ol>
        <p>
          Use a tunnel only you can access. Turn off MCP access to block requests to this computer. See <code>
            docs/MCP.md
          </code> for details.
        </p>
      </details>
    </section>

    {#if cloud}
      <section aria-labelledby="cloud-title">
        <div class="description">
          <h2 id="cloud-title"><Cloud size={16} /> Cloudflare sync</h2>
          {#if cloud.configured}
            <div class="activity">
              <span role="status" class={{ enabled: cloud.enabled && !cloud.error }}>
                {cloud.enabled ? (cloud.error ? 'Sync failed' : 'Enabled') : 'Paused on this computer'}
              </span>
              <span>
                {cloud.last_sync
                  ? 'Last sync ' + dateFormat.format(new Date(cloud.last_sync * 1000))
                  : 'No successful sync this session'}
              </span>
              <button
                class="icon"
                aria-label="Refresh sync status"
                title="Refresh sync status"
                onclick={refresh}
              >
                <RefreshCw size={13} />
              </button>
            </div>
          {:else}
            <p>Optional. Let ChatGPT check deadlines and queue changes while this computer is off.</p>
          {/if}
          {#if cloud.error}<p role="alert" class="error">{cloud.error}</p>{/if}
          <p>
            Files stay on this computer. Sync sends deadline titles, project names, schedules, reminders,
            status, priority and revision numbers to Cloudflare. Queued requests include proposed text.
          </p>
        </div>
        <details>
          <summary><ChevronDown size={15} /> Set up Cloudflare sync</summary>
          <p>
            On Windows, quit Tauris and run <code>Setup Tauris Cloud.cmd</code> from the extracted project. Sign
            in to Cloudflare, then use the displayed URL and one-time code to connect ChatGPT.
          </p>
          <p>For manual setup, follow these steps.</p>
          <ol>
            <li>Deploy your private Worker and D1 database following <code>docs/cloud.md</code>.</li>
            <li>
              Set <code>TAURIS_CLOUD_URL</code> to the Worker origin and <code>TAURIS_CLOUD_TOKEN</code> to your
              sync secret in the app’s environment. Keep the token out of chat.
            </li>
            <li>
              If you use a custom <code>TAURIS_DATA_DIR</code>, set <code>TAURIS_CLOUD_WORKSPACE</code> to the same
              absolute path.
            </li>
            <li>Quit and restart Tauris, then turn on MCP access.</li>
          </ol>
        </details>
      </section>
    {/if}

    <section>
      <div class="row">
        <div class="description">
          <h2><HardDrive size={16} /> Local data</h2>
          <p>
            Backups include your database and attachments. Keep a copy on another drive to protect against
            disk failure.
          </p>
        </div>
        <button class="secondary" disabled={!!busy} onclick={backup}>
          <History size={15} />{busy === 'backup' ? 'Backing up…' : 'Back up now'}
        </button>
      </div>
      <div class="path">
        <code>{prefs.path}</code>
        <button
          class="icon"
          aria-label="Copy data folder path"
          title="Copy data folder path"
          onclick={() =>
            run('copy', async () => {
              await navigator.clipboard.writeText(prefs?.path || '')
              notify('Data folder path copied')
            })}
        >
          <Copy size={14} />
        </button>
      </div>
      {#if native}<p>
          Find saved files in <code>exports</code> and restore points in <code>backups</code>.
        </p>{/if}
      {#if backupPath}<p role="status">Saved to <code>{backupPath}</code></p>{/if}
      {#if prefs.backup_error}<p role="alert" class="error">
          Automatic backup failed. {prefs.backup_error}
        </p>{/if}
      <details>
        <summary><ChevronDown size={15} /> Restore points ({backups.length})</summary>
        {#each backups as name}
          <div class="backup">
            <div><strong>{describeBackup(name)}</strong><code>{name}</code></div>
            <button class="secondary" disabled={!!busy} onclick={() => confirm(name)}>Restore</button>
          </div>
        {:else}
          <p>Back up now or wait for the next daily backup with saved deadlines or sheets.</p>
        {/each}
      </details>
    </section>
    <Recovery {backups} />
  {:else if !error}
    <p>Loading settings…</p>
  {/if}
</div>

<dialog
  bind:this={confirmation}
  aria-labelledby="restore-heading"
  oncancel={(event) => {
    if (busy) event.preventDefault()
  }}
>
  <h2 id="restore-heading">Restore this workspace?</h2>
  <p>
    Replace current data with <strong>{describeBackup(chosen)}</strong>. Tauris will save a backup of the
    current workspace first, turn off MCP access and reload.
  </p>
  <code>{chosen}</code>
  <footer>
    <button class="secondary" onclick={() => confirmation.close()} disabled={!!busy}>Cancel</button>
    <button class="primary" onclick={restore} disabled={!!busy}>
      {busy === 'restore' ? 'Restoring…' : 'Restore backup'}
    </button>
  </footer>
</dialog>

<style>
  .preferences {
    container-type: inline-size;
    max-width: 1040px;
    margin-inline: auto;
    padding: var(--page-gutter) var(--page-gutter) 40px;
  }
  h1 {
    margin: 0 0 6px;
    font-size: var(--page-title);
  }
  section {
    padding: 16px 0;
    border-bottom: 1px solid var(--line);
  }
  section:last-of-type {
    border-bottom: 0;
  }
  h2 {
    display: flex;
    gap: 8px;
    align-items: center;
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.015em;
  }
  h2 :global(svg) {
    color: var(--accent);
  }
  p,
  li {
    font-size: 13px;
    line-height: 1.5;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  p {
    margin: 5px 0 0;
  }
  .description p {
    max-width: 76ch;
  }
  .row,
  .activity,
  .backup,
  .path,
  footer {
    display: flex;
    align-items: center;
    gap: 16px;
    justify-content: space-between;
  }
  .description {
    min-width: 0;
  }
  .row > button,
  .themes {
    flex-shrink: 0;
  }
  .secondary,
  .primary {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
  }
  .themes {
    display: flex;
    background: var(--paper);
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .themes button {
    display: flex;
    align-items: center;
    gap: 6px;
    background: transparent;
    color: var(--muted);
    padding: 3px 10px;
    min-height: calc(var(--control-height) - 6px);
    font-size: 12px;
    font-weight: 520;
    border-radius: calc(var(--radius) - 2px);
  }
  .themes button:enabled:hover {
    color: var(--ink);
    background: var(--hover);
  }
  .themes button[aria-pressed='true'],
  .themes button[aria-pressed='true']:enabled:hover {
    color: var(--on-accent);
    background: var(--accent);
  }
  .login {
    font-size: 13px;
    margin-top: 16px;
  }
  .toggle {
    width: 38px;
    height: 22px;
    padding: 3px;
    border-radius: 100px;
    background: var(--muted);
    display: flex;
    justify-content: flex-start;
    align-items: center;
  }
  .toggle::before {
    content: '';
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--surface);
  }
  .toggle[aria-checked='true'] {
    background: var(--accent);
  }
  .toggle[aria-checked='true']::before {
    transform: translateX(16px);
  }
  .activity {
    font-size: 12px;
    color: var(--muted);
    gap: 9px;
    margin-top: 8px;
    flex-wrap: wrap;
    justify-content: flex-start;
  }
  .activity .enabled {
    color: var(--accent);
  }
  .activity span:first-of-type {
    font-weight: 620;
  }
  .path {
    color: var(--muted);
    padding: 2px 5px 2px 10px;
    margin-top: 10px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--surface);
  }
  code {
    font-family: ui-monospace, monospace;
    font-size: 12px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  details {
    margin-top: 8px;
  }
  summary {
    display: flex;
    align-items: center;
    gap: 6px;
    width: fit-content;
    color: var(--accent);
    font-size: 13px;
    font-weight: 540;
    cursor: pointer;
    list-style: none;
    min-height: 26px;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  details[open] summary :global(svg) {
    transform: rotate(180deg);
  }
  ol {
    padding-left: 24px;
  }
  li {
    margin: 6px 0;
  }
  .backup {
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
    font-size: 13px;
  }
  .backup strong {
    font-weight: 550;
  }
  .backup code {
    display: block;
    margin-top: 4px;
    color: var(--muted);
  }
  .error {
    color: var(--danger);
  }
  dialog {
    padding: 18px;
    margin: auto;
    color: var(--ink);
    background: var(--surface);
    border: 1px solid var(--line);
    width: min(420px, calc(100vw - 32px));
    border-radius: calc(var(--radius) + 3px);
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  dialog p {
    margin: 12px 0;
  }
  footer {
    justify-content: flex-end;
    margin-top: 16px;
    gap: 8px;
  }
  @container (max-width: 585px) {
    .row:has(.secondary),
    .row:has(.themes) {
      align-items: flex-start;
      flex-direction: column;
      gap: 9px;
    }
    .row:has(.toggle) {
      align-items: flex-start;
    }
    .backup > div,
    .path code {
      min-width: 0;
    }
    .themes button {
      padding-inline: 8px;
    }
  }
</style>
