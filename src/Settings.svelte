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
  let showLocal = $state(false)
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

  function save(patch: Pick<Settings, 'assistant'> | { cloud_sync: boolean }) {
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

    {#if cloud}
      <section aria-labelledby="cloud-title">
        <div class="description">
          <h2 id="cloud-title"><Cloud size={16} /> Tauris Cloud</h2>
          {#if cloud.configured && !cloud.tools}
            <p>
              Your pairing still uses the original seven tools. Run the updated setup below and reconnect
              ChatGPT to add entities, research notes and live access to local content.
            </p>
          {:else}
            <p>
              With this computer off, ChatGPT can check synced deadlines and entities, and queue changes such
              as new research notes. Tauris applies them when it reconnects. Files stay on this computer. To
              read local content or import an attachment, leave Tauris running.
            </p>
          {/if}
          {#if cloud.configured}
            <div class="row login">
              <label for="cloud-sync">Cloudflare sync on this computer</label>
              <button
                class="toggle"
                type="button"
                id="cloud-sync"
                aria-label="Cloudflare sync on this computer"
                role="switch"
                aria-checked={cloud.enabled}
                aria-describedby="cloud-help"
                disabled={!!busy}
                onclick={() => save({ cloud_sync: !cloud?.enabled })}
              ></button>
            </div>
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
            <p id="cloud-help">
              Pausing stops sync and live access on this computer. ChatGPT can still read synced deadlines
              {cloud.tools ? 'and entities ' : ''}and queue changes until you disable the Worker in
              Cloudflare.
            </p>
          {/if}
          {#if cloud.error}<p role="alert" class="error">{cloud.error}</p>{/if}
        </div>
        <details open={!cloud.configured || !cloud.tools}>
          <summary><ChevronDown size={15} /> Connect ChatGPT to Tauris Cloud</summary>
          <ol>
            <li>
              On Windows, save your work, quit Tauris from the tray and double-click
              <code>Setup Tauris Cloud.cmd</code> in the extracted project. Sign in to Cloudflare if prompted.
            </li>
            <li>
              In ChatGPT Plugins, disconnect and reconnect the existing Tauris Cloud plugin for the new
              permissions. For first setup, add a custom MCP server using the displayed HTTPS URL ending in
              <code>/mcp</code> and choose OAuth with automatic registration.
            </li>
            <li>
              Copy the one-time code in the setup window and paste it on the Tauris consent page. Click Allow
              access, then Refresh in ChatGPT Plugins. Start a new chat. You can close setup. No tunnel or
              terminal needs to stay open.
            </li>
          </ol>
        </details>
        <details>
          <summary><ChevronDown size={15} /> What syncs to Cloudflare?</summary>
          {#if cloud.configured && !cloud.tools}
            <p>
              Cloudflare stores deadline titles, project names, schedules, reminders, status, priority, IDs
              and revision numbers. Queued requests include proposed text until acknowledged.
            </p>
          {:else}
            <p>
              Cloudflare stores deadline titles, project names, schedules, reminders, status, priority, entity
              names, types, symbols, exchanges, aliases, IDs and revision numbers. Queued requests include
              proposed text and new notes until acknowledged. While Tauris runs, requested content such as
              saved notes, document text, cells and images can pass through Cloudflare to ChatGPT.
            </p>
          {/if}
          <p>See <code>docs/cloud.md</code> for details.</p>
        </details>
      </section>
    {/if}

    <section>
      <details bind:open={showLocal}>
        <summary id="local-access">
          <ChevronDown size={15} /> Advanced · Local MCP access {prefs.assistant ? '(enabled)' : ''}
        </summary>
        <div class="row">
          <div class="description">
            <h2><Cable size={16} /> <label for="assistant">Local MCP access</label></h2>
            <p>
              Optional for local clients and the OpenAI tunnel. Tauris Cloud works with this off. Enabling it
              lets connected assistants read projects, pages and images, import files, update deadlines and
              add research. Requested content can enter chat. Only you can approve edits to existing documents
              and sheets or resolve issues.
            </p>
          </div>
          <button
            class="toggle"
            type="button"
            id="assistant"
            aria-label="Local MCP access"
            role="switch"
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
        {#if showLocal && desktop?.chatgpt}
          <ChatGPT
            enabled={prefs.assistant}
            autostart={desktop.autostart}
            refreshDesktop={async () => {
              desktop = await call('native_status')
            }}
          />
        {/if}
        <p>For private tunnel and local Codex setup, see <code>docs/MCP.md</code>.</p>
      </details>
    </section>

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
    current workspace first, pause desktop sync, turn off local MCP access and reload. The cloud plugin stays
    available.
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
