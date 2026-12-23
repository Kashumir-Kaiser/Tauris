<script lang="ts">
  import FileText from '@lucide/svelte/icons/file-text'
  import Table2 from '@lucide/svelte/icons/table-2'
  import CalendarDays from '@lucide/svelte/icons/calendar-days'
  import List from '@lucide/svelte/icons/list'
  import ChevronRight from '@lucide/svelte/icons/chevron-right'
  import ChevronLeft from '@lucide/svelte/icons/chevron-left'
  import Search from '@lucide/svelte/icons/search'
  import CalendarCheck from '@lucide/svelte/icons/calendar-check'
  import Flag from '@lucide/svelte/icons/flag'
  import {
    type Tab,
    type Deadline,
    type Manifest,
    type FileInfo,
    dateKey,
    due,
    dayOf,
    late,
    remaining,
    show
  } from './phone'
  let { tab, deadlines, manifest, now }: { tab: Tab; deadlines: Deadline[]; manifest: Manifest; now: Date } =
    $props()
  let query = $state('')
  let limit = $state(80)
  let calendar = $state(false)
  let focus = $state(new Date())
  let selected = $derived(dateKey(focus))
  let today = $derived(dateKey(now))
  let first = $derived(new Date(focus.getFullYear(), focus.getMonth(), 1))
  let monthDays = $derived.by(() => {
    const offset = (first.getDay() + 6) % 7
    const n = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate()
    return Array.from(
      { length: 7 * Math.ceil((offset + n) / 7) },
      (_, i) => new Date(first.getFullYear(), first.getMonth(), i - offset + 1)
    )
  })
  const formatDay = new Intl.DateTimeFormat(undefined, { weekday: 'short', month: 'short', day: 'numeric' })
  const formatFull = new Intl.DateTimeFormat(undefined, { dateStyle: 'full' })
  const formatMonth = new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric' })
  const formatDate = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', year: 'numeric' })
  const title = { deadlines: 'Deadlines', documents: 'Documents', sheets: 'Sheets' }
  let filter = $derived(query.trim().toLowerCase())
  let titles = $derived(new Map(deadlines.map((d) => [d.id, d.title])))
  let files = $derived(
    (tab === 'sheets' ? manifest.sheets : manifest.documents)
      .filter((f) => !filter || [f.title, linked(f)].some((s) => s?.toLowerCase().includes(filter)))
      .sort((a, b) => b.updated_at.localeCompare(a.updated_at))
  )
  function linked(f: FileInfo) {
    return f.deadline_id ? titles.get(f.deadline_id) : null
  }
  const matches = $derived(
    deadlines.filter(
      (d) => !filter || [d.title, d.project, d.description].some((s) => s?.toLowerCase().includes(filter))
    )
  )
  const dates = $derived(new Set(matches.map(dayOf)))
  let ordered = $derived(
    (calendar ? matches.filter((d) => dayOf(d) === selected) : matches.slice()).sort(
      (a, b) => dayOf(a).localeCompare(dayOf(b)) || (a.due_utc || '').localeCompare(b.due_utc || '')
    )
  )
  let groups = $derived.by(() => {
    const groups = new Map<string, Deadline[]>()
    for (const d of ordered.slice(0, limit)) {
      const day = dayOf(d)
      const key = calendar
        ? formatFull.format(focus)
        : late(d, now)
          ? 'Overdue'
          : day === today
            ? 'Today'
            : day
      if (!groups.has(key)) groups.set(key, [])
      groups.get(key)!.push(d)
    }
    return groups
  })
  function month(n: number) {
    focus = new Date(first.getFullYear(), first.getMonth() + n, 1)
    limit = 80
  }
</script>

<div class="page">
  <div class="line heading">
    <h1 class="grow">{title[tab]}</h1>
    {#if tab === 'deadlines'}
      <button
        class="link"
        onclick={() => {
          calendar = !calendar
          limit = 80
        }}
      >
        {#if calendar}<List size={18} />Agenda{:else}<CalendarDays size={18} />Calendar{/if}
      </button>
    {/if}
  </div>
  <label class="search">
    <Search size={18} /><input
      type="search"
      aria-label={'Search ' + tab}
      placeholder={'Search ' + tab}
      bind:value={query}
      oninput={() => (limit = 80)}
    />
  </label>
  {#if tab === 'deadlines'}
    {#if calendar}
      <div class="line month">
        <h2 class="grow" aria-live="polite">{formatMonth.format(first)}</h2>
        <button class="link" onclick={() => (focus = new Date())}>Today</button>
        <button aria-label="Previous month" onclick={() => month(-1)}><ChevronLeft size={20} /></button>
        <button aria-label="Next month" onclick={() => month(1)}><ChevronRight size={20} /></button>
      </div>
      <div class="days">
        {#each ['M', 'T', 'W', 'T', 'F', 'S', 'S'] as day}<small>{day}</small>{/each}
        {#each monthDays as day}
          {const key = $derived(dateKey(day))}
          <button
            class={{adjacent:day.getMonth() !== focus.getMonth(),dot:dates.has(key)}}
            aria-label={formatFull.format(day) + (dates.has(key) ? ', deadlines' : '')}
            aria-current={today === key ? 'date' : undefined}
            aria-pressed={selected === key}
            onclick={() => {
              focus = day
              limit = 80
            }}
          >
            {day.getDate()}
          </button>
        {/each}
      </div>
    {/if}
    {#each groups as [label, items]}
      <h2 class={['section',{danger:label === 'Overdue'}]}>
        {!calendar && label !== 'Overdue' && label !== 'Today' ? formatDay.format(new Date(label + 'T12:00')) : label}<span>
          {items.length}
        </span>
      </h2>
      {#each items as d}
        {const missed = $derived(late(d, now))}
        <button class="row" onclick={() => show('deadline', d.id)}>
          <span class="grow">
            <strong>{d.title}</strong>
            <small class="ellipsis">
              {#if d.priority === 'high'}<Flag size={12} class="danger" /> High ·
              {/if}{d.project}{#if d.priority === 'low'}
                · Low{/if}
            </small>
          </span>
          <span class={['when',{danger:missed}]}>
            {missed && !calendar ? formatDay.format(new Date(dayOf(d) + 'T12:00')) : due(d)}
            <small>{remaining(d, now)}</small>
          </span>
          <ChevronRight size={16} />
        </button>
      {/each}
    {:else}
      <div class="empty">
        <CalendarCheck size={30} />
        <h2>{filter ? 'No matches' : calendar ? 'No deadlines on this date' : 'No open deadlines'}</h2>
        {#if !filter && !calendar}<p>New deadlines will appear after you sync with Tauris on your PC.</p>{/if}
      </div>
    {/each}
  {:else}
    <h2 class="section">{filter ? 'Results' : 'Recently updated'}<span>{files.length}</span></h2>
    {#each files.slice(0, limit) as f}
      <button class="row" onclick={() => show(tab === 'documents' ? 'document' : 'sheet', f.id)}>
        {#if tab === 'documents'}<FileText size={22} class="accent" />{:else}<Table2
            size={22}
            class="accent"
          />{/if}
        <span class="grow">
          <strong>{f.title}</strong><small class="ellipsis">
            {formatDate.format(new Date(f.updated_at))}{#if linked(f)}
              · {linked(f)}{/if}
          </small>
        </span>
        <ChevronRight size={16} />
      </button>
    {:else}<div class="empty"><h2>{filter ? 'No matches' : 'No ' + tab + ' yet'}</h2></div>{/each}
  {/if}
  {#if (tab === 'deadlines' ? ordered : files).length > limit}<button
      class="link more"
      onclick={() => (limit += 80)}
    >
      Show more {tab}
    </button>{/if}
</div>

<style>
  .heading {
    margin: 2px 0 14px;
    min-height: 44px;
  }
  .month {
    margin-top: 17px;
    gap: 1px;
  }
  .month h2 {
    font-size: 1rem;
  }
  .days {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 2px;
    text-align: center;
  }
  .days button {
    min-width: 0;
    min-height: 38px;
    position: relative;
    font-size: 0.93rem;
    padding-bottom: 4px;
  }
  .days small {
    margin: 6px;
    color: var(--muted);
  }
  .days .adjacent {
    color: var(--faint);
  }
  .days [aria-current='date'] {
    color: var(--accent);
    font-weight: 700;
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .days [aria-pressed='true'] {
    background: var(--accent);
    color: var(--on-accent);
  }
  .dot::after {
    content: '';
    position: absolute;
    bottom: 4px;
    width: 4px;
    height: 4px;
    background: currentColor;
    border-radius: 50%;
  }
  .when {
    text-align: right;
    font-size: 0.87rem;
    font-variant-numeric: tabular-nums;
    font-weight: 560;
  }
  .when small {
    font-size: 0.79rem;
    font-weight: 440;
  }
  .when.danger small {
    color: inherit;
  }
  .row {
    gap: 10px;
  }
  .more {
    width: 100%;
  }
</style>
