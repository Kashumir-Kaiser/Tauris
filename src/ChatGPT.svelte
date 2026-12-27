<script lang="ts">
  import { call, notify } from './api'
  import { untrack } from 'svelte'

  let {
    enabled,
    autostart,
    refreshDesktop
  }: {
    enabled: boolean
    autostart: boolean
    refreshDesktop: () => Promise<void>
  } = $props()

  const messages = {
    unconfigured: 'Use your existing private OpenAI tunnel and ChatGPT plugin.',
    disabled: 'Paused. Turn on local MCP access to reconnect.',
    connecting: 'Connecting. The first successful check can take a minute.',
    connected: 'Connected to OpenAI. Ask ChatGPT for your project names to test the plugin.',
    offline: 'OpenAI is unreachable. Tauris will retry automatically.',
    rejected: 'OpenAI denied access. Check the key and its Tunnels Read and Use permissions.',
    not_found: 'OpenAI could not find this tunnel. Check its ID and organization.',
    credentials: 'Windows could not retrieve the saved key. Replace it to reconnect.',
    conflict: 'Another tunnel client is running. Stop the old client and try again.',
    install: 'A connection file is missing or changed. Reinstall Tauris to repair it.',
    adapter: 'The MCP adapter is unavailable. Try reconnecting.',
    unreachable: 'The tunnel stopped responding. Tauris will restart it.',
    error: 'The tunnel stopped. Tauris will retry automatically.'
  }
  type Status = {
    state: keyof typeof messages
    tunnel_id: string | null
    detected?: string
    other_client?: boolean
    cancelled?: boolean
  }

  let status = $state<Status>()
  let setup = $state(false)
  let id = $state('')
  let start = $state(true)
  let busy = $state(false)
  let error = $state('')
  let confirmation: HTMLDialogElement
  let request = 0

  async function check(detect = false) {
    if (busy) return
    const seq = ++request
    try {
      const next = await call<Status>('chatgpt_status', { detect })
      if (seq !== request) return
      status = next
      if (detect && next.detected && !id) id = next.detected
    } catch (e) {
      if (seq === request) error = String(e)
    }
  }

  $effect(() => {
    void enabled
    untrack(() => void check())
    const timer = setInterval(() => {
      if (!document.hidden && status?.tunnel_id && enabled) void check()
    }, 4000)
    return () => clearInterval(timer)
  })

  async function act(action: 'connect' | 'disconnect' | 'repair' | 'test') {
    if (busy) return
    busy = true
    request++
    error = ''
    try {
      const next = await call<Status>(
        'chatgpt_' + action,
        action === 'connect'
          ? { tunnel_id: status?.tunnel_id ?? id.trim(), autostart: !autostart && start }
          : {}
      )
      if (next.cancelled) return
      status = next
      setup = false
      id = ''
      if (action === 'connect') await refreshDesktop()
      if (action === 'test') notify(messages[next.state])
      if (action === 'disconnect') notify('Disconnected and removed the key from Windows.')
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
      if (error) void check(setup)
    }
  }
</script>

<div class="connection">
  <div class="heading">
    <h3>OpenAI tunnel</h3>
    {#if status?.tunnel_id}
      <code>{status.tunnel_id}</code>
    {:else if !setup && enabled}
      <button
        class="secondary"
        disabled={busy || !status}
        onclick={() => {
          setup = true
          error = ''
          void check(true)
        }}
      >
        Connect tunnel
      </button>
    {/if}
  </div>
  <p role="status" class={{ online: enabled && status?.state === 'connected' }}>
    {#if !enabled}
      Turn on local MCP access to {status?.tunnel_id ? 'resume' : 'connect'} the tunnel.
    {:else if status}
      {messages[status.state]}
    {:else}
      Checking connection…
    {/if}
  </p>

  {#if status?.tunnel_id}
    {#if enabled}
      <p>
        {autostart ? 'Starts at Windows sign-in.' : 'Starts when you open Tauris.'} Closing the window keeps the
        connection in the tray.
      </p>
    {/if}
    <div class="actions">
      {#if enabled}
        <button disabled={busy} class="secondary" onclick={() => act('test')}>Test connection</button>
        <button disabled={busy} class="secondary" onclick={() => act('repair')}>Reconnect</button>
        <button disabled={busy} class="secondary" onclick={() => act('connect')}>Replace key</button>
      {/if}
      <button disabled={busy} class="secondary" onclick={() => confirmation.showModal()}>Disconnect</button>
    </div>
  {:else if setup && enabled}
    <form
      onsubmit={(event) => {
        event.preventDefault()
        void act('connect')
      }}
    >
      <label for="tunnel-id">
        {status?.detected === id ? 'Tunnel ID from your Tauris profile' : 'Tunnel ID'}
      </label>
      <input
        id="tunnel-id"
        placeholder="tunnel_…"
        autocomplete="off"
        spellcheck="false"
        required
        maxlength="44"
        bind:value={id}
        disabled={busy}
      />
      {#if status?.other_client}
        <p class="warning">
          Stop the previous tunnel client once. If it’s running in PowerShell, press Ctrl+C there.
        </p>
      {/if}
      <p>
        Paste the restricted tunnel key into the next Windows password prompt. Windows Credential Manager
        saves it for this PC. Never enter your Windows password.
      </p>
      {#if !autostart}
        <label class="start">
          <input type="checkbox" bind:checked={start} disabled={busy} /> Start Tauris in the tray at Windows sign-in
        </label>
      {/if}
      <div class="actions">
        <button class="primary" disabled={busy || !id.trim()}>
          {busy ? 'Waiting for Windows…' : 'Enter key in Windows'}
        </button>
        <button
          class="secondary"
          type="button"
          disabled={busy}
          onclick={() => {
            setup = false
            error = ''
            id = ''
          }}
        >
          Cancel
        </button>
      </div>
    </form>
  {/if}
  {#if error}<p role="alert" class="warning">{error}</p>{/if}
</div>

<dialog bind:this={confirmation} aria-labelledby="disconnect-title">
  <h3 id="disconnect-title">Disconnect tunnel?</h3>
  <p>
    This stops the tunnel and removes its saved key from Windows. Your OpenAI plugin, local MCP access and
    sign-in preference stay unchanged.
  </p>
  <div class="actions">
    <button class="secondary" onclick={() => confirmation.close()}>Cancel</button>
    <button
      class="primary"
      onclick={() => {
        confirmation.close()
        void act('disconnect')
      }}
    >
      Disconnect
    </button>
  </div>
</dialog>

<style>
  .connection {
    margin-top: 14px;
    border-top: 1px solid var(--line);
    padding-top: 12px;
  }
  .heading,
  .actions,
  .start {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .heading {
    justify-content: space-between;
  }
  h3 {
    font-size: 14px;
    font-weight: 600;
    margin: 0;
  }
  p,
  label,
  code {
    font-size: 13px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  p,
  code {
    color: var(--muted);
  }
  p {
    margin: 5px 0 0;
    max-width: 76ch;
  }
  .online {
    color: var(--accent);
  }
  .warning {
    color: var(--danger);
  }
  .actions,
  .start,
  form {
    margin-top: 12px;
  }
  #tunnel-id {
    display: block;
    width: min(100%, 46ch);
    font-family: monospace;
    margin-top: 5px;
  }
  .start input {
    accent-color: var(--accent);
    margin: 0;
  }
  dialog {
    width: min(420px, 92vw);
    padding: 20px;
  }
  dialog .actions {
    justify-content: flex-end;
  }
</style>
