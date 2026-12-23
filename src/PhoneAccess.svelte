<script lang="ts">
  import { onMount } from 'svelte'
  import Smartphone from '@lucide/svelte/icons/smartphone'
  import QrCode from '@lucide/svelte/icons/qr-code'
  import { call } from './api'

  type Device = { id: string; name: string }
  type Status = {
    enabled: boolean
    devices: Device[]
    qr: string | null
    expires: number | null
    pending: Device | null
    error: string | null
  }

  let status = $state<Status>()
  let pending = $derived(status?.pending)
  let busy = $state(false)
  let error = $state('')
  let request = 0

  async function run(action: string, args: Record<string, unknown> = {}) {
    const seq = ++request
    busy = action !== 'phone_status'
    try {
      const next = await call<Status>(action, args)
      if (seq !== request) return
      status = next
      error = ''
    } catch (err) {
      if (seq === request) error = String(err)
    } finally {
      if (seq === request) busy = false
    }
  }

  onMount(() => {
    void run('phone_status')
    const id = window.setInterval(() => {
      if (status?.expires && !busy) void run('phone_status')
    }, 1500)
    return () => {
      clearInterval(id)
      if (status?.expires) void call('phone_cancel').catch(() => {})
    }
  })
</script>

<div class="line">
  <div>
    <h2><Smartphone size={16} /> Phone access</h2>
    <p id="phone-help">
      Read active deadlines, documents and sheets offline on Android. Sync works over your private Wi-Fi while
      Tauris is running.
    </p>
  </div>
  <button
    class="switch"
    role="switch"
    type="button"
    aria-label="Phone access"
    aria-describedby="phone-help"
    aria-checked={!!status?.enabled}
    disabled={busy || !status}
    onclick={() => run('phone_enable', { enabled: !status?.enabled })}
  ></button>
</div>
{#if error || status?.error}
  <p role="alert">{error || status?.error}</p>
{/if}
{#if status?.enabled && !status.error}
  <div class="invite">
    {#if pending}
      <div role="status">
        <strong>{pending.name}</strong> wants read-only access. Only approve the phone you just scanned with.
      </div>
      <button
        class="primary"
        disabled={busy}
        onclick={() => pending && run('phone_approve', { id: pending.id })}
      >
        Approve
      </button>
      <button class="secondary" disabled={busy} onclick={() => run('phone_cancel')}>Decline</button>
    {:else if status.qr}
      <img src={status.qr} alt="One-time phone pairing code" />
      <div>
        <strong>Scan with Tauris Mobile</strong>
        <p>
          Connect both devices to the same network. The code expires in two minutes. Keep this page open to
          approve the connection.
        </p>
        <button class="secondary cancel" disabled={busy} onclick={() => run('phone_cancel')}>
          Cancel pairing
        </button>
      </div>
    {:else}
      <button class="secondary" disabled={busy} onclick={() => run('phone_pair')}>
        <QrCode size={15} /> Pair a phone
      </button>
    {/if}
  </div>
{/if}
{#if status?.devices.length}
  <p>Revoking access stops future syncs. Existing offline copies stay on the phone until erased.</p>
  {#each status.devices as device (device.id)}
    <div class="line device">
      <span>{device.name}</span>
      <button
        class="secondary"
        disabled={busy}
        aria-label={'Revoke ' + device.name}
        onclick={() => run('phone_revoke', { id: device.id })}
      >
        Revoke
      </button>
    </div>
  {/each}
{/if}

<style>
  .line,
  h2,
  .invite,
  .secondary {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .line {
    justify-content: space-between;
    gap: 16px;
  }
  h2 {
    font-size: 14px;
    font-weight: 600;
    margin: 0;
    letter-spacing: -0.015em;
  }
  h2 :global(svg) {
    color: var(--accent);
  }
  p {
    margin: 5px 0 0;
    color: var(--muted);
    font-size: 13px;
    max-width: 76ch;
  }
  [role='alert'] {
    color: var(--danger);
  }
  .device,
  .invite {
    margin-top: 12px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .invite {
    flex-wrap: wrap;
    gap: 12px;
  }
  .invite div {
    flex: 1 1 210px;
  }
  .cancel {
    margin-top: 10px;
  }
  img {
    width: min(224px, 100%);
    height: auto;
    background: white;
    border-radius: var(--radius);
  }
  .switch {
    display: flex;
    align-items: center;
    flex: none;
    width: 40px;
    height: 24px;
    padding: 4px;
    border-radius: 20px;
    background: var(--muted);
  }
  .switch::before {
    content: '';
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--surface);
  }
  .switch[aria-checked='true'] {
    background: var(--accent);
  }
  .switch[aria-checked='true']::before {
    transform: translateX(16px);
  }
</style>
