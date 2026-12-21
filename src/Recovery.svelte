<script lang="ts">
  import { onMount } from 'svelte'
  import { call } from './api'
  import { History, RefreshCw } from './icons'
  let {
    emergency = false,
    backups = [],
    restored
  }: { emergency?: boolean; backups?: string[]; restored?: (path: string) => void } = $props()
  type Branch = { branch: string; latest_ms: number; sequence: number }
  type Protection = Branch & {
    pending: number
    branches: Branch[]
    archived_sequence: number
    mirrored_sequence: number | null
    archived_ms?: number
    error?: string
  }
  let status = $state<Protection>()
  let error = $state('')
  let busy = $state(false)
  let open = $state(false)
  let usage = $state('')
  const bytes = (n: number) => (n < 1048576 ? Math.ceil(n / 1024) + ' KB' : (n / 1048576).toFixed(1) + ' MB')
  async function load(force = false) {
    if (busy) return
    busy = true
    try {
      error = ''
      status = emergency
        ? (await call('emergency_status')).history
        : await call(force ? 'protect_now' : 'get_recovery_status')
      if (!emergency && (force || (open && !usage))) {
        const data = await call('recovery_storage')
        usage = bytes(data.history) + ' history · ' + bytes(data.backups) + ' snapshots'
      }
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
    }
  }
  onMount(() => {
    open = emergency
    void load()
    const timer = window.setInterval(() => {
      if (!emergency && !document.hidden) void load()
    }, 7000)
    return () => clearInterval(timer)
  })
</script>

<div class="recovery">
  <div class="row">
    <div>
      <h2><History size={16} />Recovery</h2>
      {#if !emergency && status}
        <p>
          <strong class={{ waiting: status.pending || status.error }}>
            {status.error || status.pending ? 'Backup pending' : 'Protected locally'}
          </strong>
          {#if status.pending}
            · {status.pending} pending
            {#if status.archived_ms}
              · Last protected {new Date(status.archived_ms).toLocaleString()}{/if}
          {:else}
            · {new Date(status.latest_ms).toLocaleString()}{/if}
          {#if status.mirrored_sequence != null}
            · Second copy through save {status.mirrored_sequence}{/if}
        </p>
        {#if status.error}<p role="alert">{status.error}</p>{/if}
      {/if}
      {#if !emergency}<p>Individual saves for 7 days, then daily, weekly and monthly snapshots.</p>{/if}
      {#if usage}<p>{usage}</p>{/if}
    </div>
    {#if !emergency}
      <div class="controls">
        <button
          class="icon"
          title="Protect pending saves now"
          aria-label="Protect pending saves now"
          disabled={busy}
          onclick={() => load(true)}
        >
          <RefreshCw size={15} />
        </button>
        <button
          class="secondary"
          aria-expanded={open}
          onclick={() => {
            open = !open
            if (open) void load()
          }}
        >
          {open ? 'Hide history' : 'View history'}
        </button>
      </div>
    {/if}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if open && (status || error || emergency)}
    {#await import('./RecoveryTimeline.svelte') then { default: Timeline }}
      <Timeline
        {emergency}
        {backups}
        {restored}
        branches={status?.branches ?? []}
        current={status?.branch ?? ''}
      />
    {/await}
  {/if}
</div>

<style>
  .recovery {
    padding: 16px 0;
    border-block: 1px solid var(--line);
    font-size: 13px;
  }
  .row,
  .controls,
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .row {
    justify-content: space-between;
  }
  h2 {
    font-size: 14px;
    font-weight: 600;
    margin: 0;
  }
  h2 :global(svg),
  strong {
    color: var(--accent);
  }
  p {
    color: var(--muted);
    margin: 5px 0 0;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .waiting {
    color: var(--warning);
  }
  p[role='alert'] {
    color: var(--danger);
  }
</style>
