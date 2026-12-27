<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { call } from './api'
  import { ArrowLeft, Search } from './icons'
  type Branch = { branch: string; latest_ms: number; sequence: number }
  type Point = { sequence: number; action: string; actor: string; at_ms: number }
  type Target = { branch?: string; sequence?: number; name?: string }
  type Item = {
    kind: 'document' | 'sheet' | 'note'
    id: string
    title: string
    revision: number
    current_revision: number | null
  }
  type Preview = {
    point: Target & Partial<Point>
    counts: Record<string, number>
    items: Item[]
    next_offset?: number
    expected_sequence?: number
  }
  type Step = {
    operation_id: string
    action?: string
    group_id?: string
    created_at: string
    sequence?: number
    branch?: string
    result?: { title?: string }
  }
  let {
    emergency,
    backups,
    restored,
    branches,
    current
  }: {
    emergency: boolean
    backups: string[]
    restored?: (path: string) => void
    branches: Branch[]
    current: string
  } = $props()
  let branch = $state(''),
    points = $state<Point[]>([]),
    steps = $state<Step[]>([]),
    error = $state(''),
    notice = $state(''),
    until = $state(''),
    busy = $state('')
  let tab = $state<'saves' | 'snapshots' | 'steps'>('saves'),
    more = $state<number>(),
    query = $state(''),
    preview = $state<Preview>(),
    choice = $state<Item>(),
    group = $state('')
  let confirmation: HTMLDialogElement
  const format = new Intl.DateTimeFormat(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
    second: '2-digit'
  })
  const label = (action?: string) =>
    action ? action.charAt(0).toUpperCase() + action.slice(1).replaceAll('_', ' ') : 'Saved operation'
  const when = (p: Preview['point']) => p.name || format.format(p.at_ms)
  async function run(message: string, fn: () => Promise<void>) {
    if (busy) return
    busy = message
    error = notice = ''
    try {
      await fn()
    } catch (e) {
      error = String(e)
    } finally {
      busy = ''
    }
  }
  async function load(offset = 0) {
    await run('Loading history…', async () => {
      if (!offset) {
        points = []
        more = undefined
      }
      const at = until ? new Date(until).getTime() + 999 : undefined
      const result = await call('list_recovery_points', {
        branch: branch || current,
        at_ms: at,
        offset,
        limit: 25
      })
      points = offset ? [...points, ...result.items] : result.items
      more = result.next_offset
    })
  }
  async function operations(offset = 0) {
    await run('Checking completed steps…', async () => {
      if (!offset) {
        steps = []
        more = undefined
      }
      const result = await call('get_operation_status', {
        recent: true,
        group_id: group.trim() || undefined,
        offset
      })
      steps = offset ? [...steps, ...result.operations] : result.operations
      more = result.next_offset
    })
  }
  function change(view: typeof tab) {
    tab = view
    more = undefined
    error = notice = ''
    preview = undefined
    if (view === 'saves') void load()
    if (view === 'steps') void operations()
  }
  async function review(target: Target, offset = 0) {
    await run('Checking database, history and attachments…', async () => {
      const result: Preview = await call(target.name ? 'verify_backup' : 'preview_point', {
        ...target,
        query,
        offset
      })
      if (offset && preview) result.items = [...preview.items, ...result.items]
      preview = result
    })
  }
  async function confirm(item?: Item) {
    choice = item
    error = notice = ''
    await tick()
    confirmation.showModal()
  }
  async function restore() {
    const original = preview
    if (!original) return
    await run('Restoring…', async () => {
      try {
        const target = original.point
        if (emergency) {
          const receipt = await call('emergency_restore', { ...target, confirmed: true })
          restored?.(receipt.preserved)
        } else if (choice) {
          const item = choice
          await call('restore_item', {
            ...target,
            kind: item.kind,
            id: item.id,
            current_revision: item.current_revision
          })
          notice = 'Recovered “' + item.title + '”. Other items are unchanged.'
          query = ''
          preview = undefined
        } else {
          await call(target.name ? 'restore_backup' : 'restore_point', {
            ...target,
            expected_sequence: original.expected_sequence
          })
          window.location.reload()
        }
      } finally {
        confirmation.close()
      }
    })
  }
  onMount(() => {
    branch = current
    if (branch) void load()
    else tab = 'snapshots'
  })
</script>

<section aria-label="Recovery history" aria-busy={!!busy}>
  {#if preview}
    <div class="tools">
      <button
        class="secondary"
        disabled={!!busy}
        onclick={() => {
          preview = undefined
          query = ''
          error = ''
          notice = ''
        }}
      >
        <ArrowLeft size={14} />History
      </button>
      <strong>Verified · {when(preview.point)}</strong>
    </div>
    <p>
      {Object.entries(preview.counts)
        .map(([k, n]) => n + ' ' + k)
        .join(' · ')}
    </p>
    <div class="row">
      <span>
        <strong>Entire workspace</strong><small>
          {emergency
            ? 'Keep the damaged files and restore this copy.'
            : 'Make a safety copy, pause sync, turn off local MCP and reload.'}
        </small>
      </span>
      <button class="secondary" disabled={!!busy} onclick={() => confirm()}>Restore workspace</button>
    </div>
    {#if !emergency}
      <form
        class="tools"
        onsubmit={(e) => {
          e.preventDefault()
          if (preview) void review(preview.point)
        }}
      >
        <label>
          Recover one item<input type="search" placeholder="Search saved titles" bind:value={query} />
        </label>
        <button class="secondary" disabled={!!busy}><Search size={14} />Find</button>
      </form>
      <div class="list">
        {#each preview.items as item (item.kind + item.id)}
          <div class="row">
            <span>
              <strong>{item.title}</strong><small>
                {label(item.kind)} · saved revision {item.revision} · {item.current_revision == null
                  ? 'recover as a copy'
                  : 'current revision ' + item.current_revision}
              </small>
            </span>
            <button class="secondary" disabled={!!busy} onclick={() => confirm(item)}>Recover item</button>
          </div>
        {:else}<p>No matching items at this point.</p>{/each}
        {#if preview.next_offset != null}
          <button
            class="secondary"
            disabled={!!busy}
            onclick={() => preview && review(preview.point, preview.next_offset)}
          >
            More items
          </button>
        {/if}
      </div>
    {/if}
  {:else}
    <div class="tabs" role="group" aria-label="History type">
      <button aria-pressed={tab === 'saves'} disabled={!!busy || !current} onclick={() => change('saves')}>
        Individual saves
      </button>
      <button aria-pressed={tab === 'snapshots'} disabled={!!busy} onclick={() => change('snapshots')}>
        Snapshots
      </button>
      {#if !emergency}<button
          aria-pressed={tab === 'steps'}
          disabled={!!busy}
          onclick={() => change('steps')}
        >
          ChatGPT activity
        </button>{/if}
    </div>
    {#if tab === 'saves'}
      <form
        class="tools"
        onsubmit={(e) => {
          e.preventDefault()
          void load()
        }}
      >
        {#if branches.length > 1}
          <label>
            History<select
              bind:value={branch}
              disabled={!!busy}
              onchange={() => void tick().then(() => load())}
            >
              {#each branches as b}<option value={b.branch}>
                  {b.branch === current ? 'Current' : 'Earlier'} · {format.format(b.latest_ms)}
                </option>{/each}
            </select>
          </label>
        {/if}
        <label>At or before<input type="datetime-local" step="1" bind:value={until} /></label>
        <button class="secondary" disabled={!!busy}>Find saves</button>
        {#if until}<button
            type="button"
            class="secondary"
            disabled={!!busy}
            onclick={() => {
              until = ''
              void load()
            }}
          >
            Latest
          </button>{/if}
      </form>
      <div class="list">
        {#each points as point}
          <div class="row">
            <span>
              <strong>{label(point.action)}</strong><small>
                {format.format(point.at_ms)} · {point.actor === 'assistant'
                  ? 'ChatGPT'
                  : point.actor === 'user'
                    ? 'You'
                    : 'System'} · #{point.sequence}
              </small>
            </span>
            <button
              class="secondary"
              disabled={!!busy}
              onclick={() => review({ branch, sequence: point.sequence })}
            >
              Preview
            </button>
          </div>
        {:else}<p>No saves found for this time.</p>{/each}
        {#if more != null}<button disabled={!!busy} class="secondary" onclick={() => load(more)}>
            Older saves
          </button>{/if}
      </div>
    {:else if tab === 'snapshots'}
      <div class="list">
        {#each backups as name}
          <div class="row">
            <span>{name}</span><button disabled={!!busy} class="secondary" onclick={() => review({ name })}>
              Verify &amp; preview
            </button>
          </div>
        {:else}<p>No snapshots yet.</p>{/each}
      </div>
    {:else}
      <p>
        Completed writes from the last 30 days. Use the same operation ID to retry an interrupted step from
        chat.
      </p>
      <form
        class="tools"
        onsubmit={(e) => {
          e.preventDefault()
          void operations()
        }}
      >
        <input aria-label="Activity group ID" placeholder="Filter by group ID" bind:value={group} />
        <button class="secondary" disabled={!!busy}>Find steps</button>
      </form>
      <div class="list">
        {#each steps as step}
          <div class="row">
            <span>
              <strong>{label(step.action)}{step.result?.title ? ' · ' + step.result.title : ''}</strong>
              <small>
                {format.format(new Date(step.created_at))} · {step.group_id
                  ? step.group_id + ' / '
                  : ''}<code>{step.operation_id}</code>
              </small>
            </span>
            {#if step.sequence && branches.some((b) => b.branch === step.branch)}
              <button
                class="secondary"
                disabled={!!busy}
                onclick={() => review({ branch: step.branch, sequence: (step.sequence ?? 1) - 1 })}
              >
                Before step
              </button>
            {/if}
          </div>
        {:else}<p>No matching ChatGPT writes.</p>{/each}
        {#if more != null}<button disabled={!!busy} class="secondary" onclick={() => operations(more)}>
            More steps
          </button>{/if}
      </div>
    {/if}
  {/if}
  {#if busy || notice}<p class="feedback" role="status">{busy || notice}</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<dialog
  bind:this={confirmation}
  aria-labelledby="protect-confirm-title"
  oncancel={(e) => {
    if (busy) e.preventDefault()
  }}
>
  <h2 id="protect-confirm-title">{choice ? 'Recover this item?' : 'Restore the entire workspace?'}</h2>
  {#if choice}
    <p>
      Recover <strong>{choice.title}</strong>
      {choice.current_revision == null ? 'as a copy in Personal' : 'as a new revision'}. All other items stay
      as they are.
    </p>
  {:else}
    <p>
      {emergency
        ? 'Tauris will keep the damaged database in a separate folder. Restart after recovery.'
        : 'Later changes will be replaced. Tauris will keep a safety snapshot of the current workspace, pause desktop sync and turn off local MCP. Cloud access stays available.'}
    </p>
  {/if}
  {#if preview}<p>{when(preview.point)}</p>{/if}
  <footer>
    <button class="secondary" disabled={!!busy} onclick={() => confirmation.close()}>Cancel</button>
    <button class="primary" disabled={!!busy} onclick={restore}>
      {busy || (choice ? 'Recover item' : 'Restore workspace')}
    </button>
  </footer>
</dialog>

<style>
  section {
    margin-top: 14px;
  }
  .tools,
  .row,
  .tabs,
  footer,
  button {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tabs {
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
    gap: 2px 14px;
  }
  .tabs button {
    background: none;
    border: 0;
    color: var(--muted);
    font-size: 13px;
    padding: 7px 0;
    border-bottom: 2px solid transparent;
  }
  .tabs button[aria-pressed='true'] {
    color: var(--accent);
    border-color: currentColor;
    font-weight: 600;
  }
  .tools {
    flex-wrap: wrap;
    align-items: end;
    margin: 12px 0;
  }
  .tools strong {
    align-self: center;
    overflow-wrap: anywhere;
    min-width: 0;
    flex: 1;
  }
  label {
    display: grid;
    gap: 5px;
    min-width: 0;
    max-width: 100%;
    font-size: 12px;
    color: var(--muted);
  }
  input,
  select {
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    max-width: 100%;
    min-width: 0;
    padding: 5px 9px;
    font-size: 13px;
  }
  .list {
    max-height: min(430px, 50dvh);
    overflow: auto;
    overscroll-behavior: contain;
    padding-inline: 3px;
  }
  .row {
    border-bottom: 1px solid var(--line);
    padding: 9px 0;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  .row span {
    min-width: 135px;
    flex: 1;
    overflow-wrap: anywhere;
  }
  small {
    font-size: 12px;
    display: block;
    margin-top: 3px;
    color: var(--muted);
  }
  strong {
    font-weight: 550;
  }
  code {
    user-select: text;
  }
  p {
    color: var(--muted);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .feedback {
    color: var(--accent);
  }
  p[role='alert'] {
    color: var(--danger);
  }
  dialog {
    margin: auto;
    background: var(--surface);
    color: var(--ink);
    width: min(430px, calc(100vw - 32px));
    border-radius: 10px;
    border: 1px solid var(--line);
    padding: 20px;
    font-size: 14px;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  h2 {
    font-size: 17px;
    margin: 0;
  }
  footer {
    justify-content: flex-end;
  }
</style>
