<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { ArrowUpRight, Clock3, Search, Trash2, X } from '../icons'
  import { call, dateKey, type Deadline, type Session } from '../api'
  import { localTimestamp, toInstant } from './dates'
  import './forms.css'

  let {
    date,
    hour,
    session,
    onopen,
    onclose,
    onsaved
  }: {
    date: string
    hour?: number
    session?: Session
    onopen: (id: string) => void
    onclose: () => void
    onsaved: (date?: string, project?: string) => void
  } = $props()

  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
  const initial = untrack(() => {
    const now = new Date()
    const start = new Date(date + 'T12:00:00')
    const nextHour = date === dateKey(now) ? now.getHours() + 1 : 9
    start.setHours(hour ?? nextHour)
    return { start: localTimestamp(start), end: localTimestamp(new Date(+start + 3600000)) }
  })
  let dialog: HTMLDialogElement
  let searchInput = $state<HTMLInputElement>()
  let query = $state('')
  let results = $state<Deadline[]>([])
  let selected = $state<Deadline>()
  let start = $state(initial.start)
  let end = $state(initial.end)
  let loading = $state(true)
  let error = $state('')
  let saving = $state(false)
  let removing = $state(false)

  onMount(() => {
    const el = dialog
    el.showModal()
    searchInput?.focus()
    return () => el.close()
  })

  $effect(() => {
    if (session || selected) return
    const search = query.trim()
    let current = true
    loading = true
    error = ''
    const timer = setTimeout(
      async () => {
        try {
          const matches = await call<Deadline[]>('list_deadlines', { query: search, limit: 50 })
          if (current) results = matches
        } catch (problem) {
          if (current) error = String(problem)
        } finally {
          if (current) loading = false
        }
      },
      search ? 120 : 0
    )
    return () => {
      current = false
      clearTimeout(timer)
    }
  })

  async function apply(event: SubmitEvent) {
    event.preventDefault()
    if (saving || (session && !removing)) return
    saving = true
    try {
      if (session) {
        await call('delete_work_session', { id: session.id })
      } else {
        if (!selected) throw new Error('Choose a deadline for this session.')
        const a = toInstant(start)
        const b = toInstant(end)
        if (b <= a) throw new Error('The session must end after it starts.')
        await call('schedule_work_session', { deadline_id: selected.id, start: a, end: b })
      }
      onsaved(session ? undefined : start.slice(0, 10), selected?.project)
    } catch (problem) {
      error = String(problem)
    } finally {
      saving = false
    }
  }
</script>

<dialog
  class="calendar-dialog"
  bind:this={dialog}
  aria-labelledby="session-title"
  oncancel={(event) => {
    event.preventDefault()
    if (!saving) onclose()
  }}
>
  <form onsubmit={apply}>
    <header>
      <h2 id="session-title">{session ? 'Work session' : 'Schedule work session'}</h2>
      <button type="button" class="icon" aria-label="Close" onclick={onclose} disabled={saving}>
        <X size={17} />
      </button>
    </header>
    {#if session}
      <div class="fields">
        <strong>{session.title}</strong>
        <span class="inline">
          <Clock3 size={16} />
          {new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' }).formatRange(
            new Date(session.start),
            new Date(session.end)
          )}
        </span>
        <small>{zone}</small>
      </div>
    {:else}
      <div class="fields">
        {#if selected}
          <button type="button" class="selected" onclick={() => (selected = undefined)}>
            <span class="dot project-tone" style:--project={selected.color}></span>
            <span>{selected.title}</span>
            <small>Change</small>
          </button>
        {:else}
          <div class="choose">
            <span class="inline">
              <Search size={16} />
              <input
                bind:this={searchInput}
                aria-label="Search deadlines for work session"
                type="search"
                placeholder="Search open deadlines…"
                bind:value={query}
              />
            </span>
            <div class="results">
              {#if loading}
                <small>Finding deadlines…</small>
              {:else}
                {#each results as item (item.id)}
                  <button type="button" onclick={() => (selected = item)}>
                    <span class="dot project-tone" style:--project={item.color}></span>
                    <span>{item.title}</span>
                    <small>{item.project} · {item.due_local.slice(0, 10)}</small>
                  </button>
                {:else}
                  <small>
                    {query ? 'No matching deadlines.' : 'Create a deadline before scheduling a work session.'}
                  </small>
                {/each}
              {/if}
            </div>
          </div>
        {/if}
        <div class="pair">
          <label>
            Starts<input
              type="datetime-local"
              required
              bind:value={start}
              onchange={(e) => {
                const value = new Date(e.currentTarget.value)
                if (Number.isFinite(+value)) end = localTimestamp(new Date(+value + 3600000))
              }}
            />
          </label>
          <label>Ends<input type="datetime-local" required bind:value={end} /></label>
        </div>
        <small>{zone} · Scheduling time to work leaves your due date unchanged.</small>
      </div>
    {/if}
    {#if error}<p role="alert" class="problem">{error}</p>{/if}
    <footer>
      {#if session}
        {#if removing}
          <span class="warning">Remove this session?</span>
          <button type="button" class="quiet" disabled={saving} onclick={() => (removing = false)}>
            Cancel
          </button>
          <button class="secondary danger" disabled={saving}>Remove session</button>
        {:else}
          <button type="button" class="quiet danger inline" onclick={() => (removing = true)}>
            <Trash2 size={14} /> Remove
          </button>
          <button type="button" class="primary" onclick={() => onopen(session!.deadline_id)}>
            Open draft <ArrowUpRight size={14} />
          </button>
        {/if}
      {:else}
        <button type="button" class="quiet" disabled={saving} onclick={onclose}>Cancel</button>
        <button class="primary" disabled={saving || !selected}>
          {saving ? 'Scheduling…' : 'Schedule session'}
        </button>
      {/if}
    </footer>
  </form>
</dialog>

<style>
  .choose {
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
  }
  .choose .inline {
    color: var(--muted);
    padding: 2px 9px;
    border-bottom: 1px solid var(--control-border);
    gap: 0;
  }
  .calendar-dialog .choose input {
    border: 0;
  }
  .calendar-dialog .choose input:focus {
    outline: none;
  }
  .choose .inline:focus-within {
    box-shadow: inset 0 0 0 2px var(--accent);
    border-radius: var(--radius) var(--radius) 0 0;
  }
  .results {
    max-height: min(30vh, 210px);
    overflow: auto;
    padding: 4px;
  }
  .results > small {
    display: block;
    padding: 12px;
  }
  .results button,
  .selected {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--control-height);
    padding: 5px 8px;
    width: 100%;
    text-align: left;
    border-radius: 6px;
    font-size: 13px;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex: none;
    background: var(--project-color);
  }
  .results button span + span,
  .selected span + span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    flex: 1;
  }
  .results button small {
    flex-shrink: 0;
    max-width: 50%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .results button:is(:hover, :focus-visible),
  .selected {
    background: var(--tint);
  }
  .results button:is(:hover, :focus-visible) small,
  .selected small {
    color: var(--accent);
  }
  .selected:hover {
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .danger {
    margin-right: auto;
  }
  strong {
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
</style>
