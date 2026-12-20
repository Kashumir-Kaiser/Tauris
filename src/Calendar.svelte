<script lang="ts">
  import { onMount, tick } from 'svelte'
  import {
    CalendarDays,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Clock3,
    Flag,
    Folder,
    PencilLine,
    Plus
  } from './icons'
  import { call, dateKey, notify, type Deadline, type Project, type Session } from './api'
  import {
    day,
    moveMonth,
    organize,
    shift,
    timeOf,
    visibleDays,
    type CalendarItem,
    type SessionDetail,
    type View
  } from './calendar/dates'
  import WorkSession from './calendar/WorkSession.svelte'
  import './calendar/calendar.css'

  let {
    date: selected = $bindable(),
    version,
    projects,
    onopen,
    onnew,
    onedit,
    onchanged
  }: {
    date: string
    version: number
    projects: Project[]
    onopen: (id: string) => void
    onnew: (date: string) => void
    onedit: (deadline: Deadline) => void
    onchanged: (before?: Deadline, after?: Deadline) => void
  } = $props()

  const views: View[] = ['Month', 'Week', 'Agenda']
  const headers = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']
  const hours = Array.from({ length: 24 }, (_, i) => i)
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
  const monthLabel = new Intl.DateTimeFormat('en', { month: 'long', year: 'numeric' })
  const weekLabel = new Intl.DateTimeFormat('en', { month: 'short', day: 'numeric', year: 'numeric' })
  const dayLabel = new Intl.DateTimeFormat('en', { dateStyle: 'full' })
  const miniMonth = new Intl.DateTimeFormat('en', { month: 'short' })
  const offsets: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }

  let calendar: HTMLElement
  let timeline = $state<HTMLDivElement>()
  let height = $state(0)
  let now = $state(new Date())
  let view = $state<View>('Month')
  let project = $state('')
  let status = $state('open')
  let showSessions = $state(true)
  let deadlines = $state.raw<Deadline[]>([])
  let sessions = $state.raw<SessionDetail[]>([])
  let loading = $state(false)
  let error = $state('')
  let reload = $state(0)
  let work = $state<{ date: string; hour?: number; session?: Session }>()
  let jumpTo = $state('')
  let today = $derived(dateKey(now))
  let days = $derived(visibleDays(selected, view))
  let from = $derived(days[0])
  let to = $derived(days[days.length - 1])
  let month = $derived(selected.slice(0, 7))
  let heading = $derived(
    view === 'Week' ? weekLabel.formatRange(day(from), day(to)) : monthLabel.format(day(selected))
  )
  let rows = $derived(days.length / 7)
  let capacity = $derived(Math.max(2, Math.floor((height / rows - 31) / 24)))

  onMount(() => {
    if (calendar.clientWidth < 650) {
      view = 'Agenda'
      jumpTo = selected
    }
    let timer: number | undefined
    function updateClock() {
      window.clearTimeout(timer)
      if (document.hidden) return
      now = new Date()
      timer = window.setTimeout(updateClock, 60_000 - (now.getTime() % 60_000))
    }
    updateClock()
    document.addEventListener('visibilitychange', updateClock)
    return () => {
      document.removeEventListener('visibilitychange', updateClock)
      window.clearTimeout(timer)
    }
  })

  $effect(() => {
    if (timeline) timeline.scrollTop = 7 * 60
  })
  $effect(() => {
    version
    reload
    const range = { from, to }
    let cancelled = false
    loading = true
    error = ''
    async function load() {
      const all: Deadline[] = []
      for (;;) {
        const batch = await call<Deadline[]>('list_deadlines', {
          ...range,
          status: 'all',
          limit: 1000,
          offset: all.length
        })
        if (cancelled) return []
        all.push(...batch)
        if (batch.length < 1000) return all
      }
    }
    Promise.all([load(), call<SessionDetail[]>('list_work_sessions', range)])
      .then(([items, blocks]) => {
        if (!cancelled) {
          deadlines = items
          sessions = blocks
        }
      })
      .catch((problem) => {
        if (!cancelled) error = String(problem)
      })
      .finally(() => {
        if (!cancelled) loading = false
      })
    return () => {
      cancelled = true
    }
  })

  function matches(item: Deadline | SessionDetail) {
    return (
      (item.status === 'open' || item.status === 'completed') &&
      (!status || item.status === status) &&
      (!project || item.project === project)
    )
  }
  let shown = $derived(deadlines.filter(matches))
  let blocks = $derived(showSessions ? sessions.filter(matches) : [])
  let byDay = $derived(organize(days, shown, blocks))
  let agendaDays = $derived(days.filter((key) => byDay.get(key)?.length))
  let count = $derived(
    view === 'Week' ? shown.length : shown.filter((d) => d.due_local.startsWith(month)).length
  )

  $effect(() => {
    if (!jumpTo || loading || view !== 'Agenda') return
    const key = jumpTo
    jumpTo = ''
    tick().then(() =>
      calendar
        ?.querySelector<HTMLElement>('[data-agenda="' + key + '"]')
        ?.scrollIntoView({ block: 'nearest' })
    )
  })

  function step(direction: number) {
    selected = view === 'Week' ? shift(selected, 7 * direction) : moveMonth(selected, direction)
  }

  async function dateKeydown(event: KeyboardEvent, key: string) {
    if (event.altKey || event.metaKey || event.ctrlKey) return
    if (offsets[event.key]) selected = shift(key, offsets[event.key])
    else if (event.key === 'PageUp' || event.key === 'PageDown') step(event.key === 'PageUp' ? -1 : 1)
    else return
    event.preventDefault()
    await tick()
    calendar.querySelector<HTMLElement>('[data-jump="' + selected + '"]')?.focus()
  }

  let moving = $state('')
  let pointer: { x: number; y: number; id: number; deadline: Deadline } | undefined
  let drag = $state<{ x: number; y: number; title: string; key: string; time: string }>()
  let suppressClick = false

  function begin(event: PointerEvent, deadline?: Deadline) {
    if (!deadline || moving || event.button !== 0 || event.pointerType === 'touch') return
    pointer = { x: event.clientX, y: event.clientY, id: event.pointerId, deadline }
  }

  function track(event: PointerEvent) {
    if (!pointer || pointer.id !== event.pointerId) return
    const x = event.clientX,
      y = event.clientY
    if (!drag && Math.hypot(pointer.x - x, pointer.y - y) < 6) return
    const cell = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-drop]')
    const key = cell?.dataset.drop || ''
    let time = ''
    if (cell?.classList.contains('lane')) {
      const minutes = Math.floor((y - cell.getBoundingClientRect().top) / 15) * 15
      time = timeOf(Math.max(0, Math.min(1425, minutes)))
    }
    drag = { x, y, title: pointer.deadline.title, key, time }
  }

  function cancelDrag() {
    pointer = undefined
    drag = undefined
  }

  function drop(event: PointerEvent) {
    if (!pointer || pointer.id !== event.pointerId) return
    if (drag) {
      suppressClick = true
      setTimeout(() => (suppressClick = false), 0)
      if (drag.key) reschedule(pointer.deadline, drag.key, drag.time)
    }
    cancelDrag()
  }

  async function reschedule(deadline: Deadline, key: string, time = '') {
    const due_local = key + (time ? 'T' + time : deadline.due_local.slice(10))
    if (moving || deadline.due_local === due_local) return
    moving = deadline.id
    try {
      const updated = await call<Deadline>('update_deadline', {
        id: deadline.id,
        revision: deadline.revision,
        due_local
      })
      deadlines = deadlines.map((d) => (d.id === updated.id ? updated : d))
      onchanged(deadline, updated)
    } catch (problem) {
      notify(String(problem), true)
      reload++
    } finally {
      moving = ''
    }
  }

  async function eventKeydown(event: KeyboardEvent, deadline?: Deadline) {
    if (!deadline || !event.shiftKey || !offsets[event.key]) return
    event.preventDefault()
    await reschedule(deadline, shift(deadline.due_local, offsets[event.key]))
    await tick()
    if (document.activeElement === document.body) {
      calendar?.querySelector<HTMLElement>('[data-deadline="' + CSS.escape(deadline.id) + '"]')?.focus()
    }
  }

  function openItem(item: CalendarItem) {
    if (suppressClick) return
    if (item.session) work = { date: selected, session: item.session }
    else onopen(item.deadline.id)
  }

  function describe(item: CalendarItem) {
    const d = item.session || item.deadline
    const suffix = item.deadline && item.time ? ' ' + item.deadline.timezone : ''
    return [item.session ? 'Work session' : 'Deadline', d.title, d.project, item.time + suffix]
      .filter(Boolean)
      .join(' · ')
  }
</script>

<svelte:window
  onpointermove={track}
  onpointerup={drop}
  onpointercancel={cancelDrag}
  onblur={cancelDrag}
  onkeydown={(e) => {
    if (e.key === 'Escape') cancelDrag()
  }}
/>

{#snippet entry(item: CalendarItem, full = false)}
  {const d = $derived(item.session || item.deadline)}
  {const info = $derived(describe(item))}
  <div
    class={[
      'event project-tone',
      { work: !!item.session, done: d.status === 'completed', pending: moving === item.id, full }
    ]}
    style:--project={d.color}
    aria-busy={moving === item.id}
  >
    <button
      class="open-event"
      aria-label={info}
      title={info}
      data-deadline={item.deadline?.id}
      aria-describedby={item.deadline ? 'calendar-shortcuts' : undefined}
      onpointerdown={(e) => begin(e, item.deadline)}
      onkeydown={(e) => eventKeydown(e, item.deadline)}
      onclick={() => openItem(item)}
    >
      {#if full}
        <span class="agenda-time">{item.time || 'All day'}</span>
      {/if}
      {#if item.session}<Clock3 size={13} />
      {:else if d.status === 'completed'}<Check size={13} />
      {:else if item.deadline?.priority === 'high'}<Flag size={12} fill="currentColor" />
      {:else if full}<i></i>{/if}
      {#if !full && item.time}<span class="event-time">{item.time.slice(0, 5)}</span>{/if}
      <span class="event-title">{d.title}</span>
      {#if full}
        {#if item.deadline && item.time && item.deadline.timezone !== zone}
          <span class="event-zone">{item.deadline.timezone}</span>
        {/if}
        <span class="project-name">{d.project}</span>
      {/if}
    </button>
    {#if item.deadline}
      <button
        class="edit-event"
        aria-label={'Edit ' + d.title}
        title="Edit deadline"
        onclick={() => onedit(item.deadline!)}
      >
        <PencilLine size={13} />
      </button>
    {/if}
  </div>
{/snippet}

{#snippet dateButton(key: string, week = false)}
  {const value = $derived(day(key))}
  <button
    class="date"
    aria-current={key === today ? 'date' : undefined}
    aria-label={'New deadline on ' + dayLabel.format(value)}
    title={'New deadline on ' + dayLabel.format(value)}
    tabindex={key === selected ? 0 : -1}
    data-jump={key}
    onkeydown={(e) => dateKeydown(e, key)}
    onclick={() => onnew(key)}
  >
    {#if week}<span>{headers[days.indexOf(key)]}</span>
    {:else if value.getDate() === 1}<span>{miniMonth.format(value)}</span>{/if}
    <b>{value.getDate()}</b>
    <Plus size={14} />
  </button>
{/snippet}

<section class="planner" bind:this={calendar} aria-label="Calendar">
  <header class="planner-title">
    <div class="calendar-heading">
      <h1 aria-live="polite">{heading}</h1>
      <div class="nav-dates">
        <button class="icon" aria-label="Previous" title="Previous" onclick={() => step(-1)}>
          <ChevronLeft size={17} />
        </button>
        <button class="icon" aria-label="Next" title="Next" onclick={() => step(1)}>
          <ChevronRight size={17} />
        </button>
      </div>
      <button
        class="secondary today-button"
        onclick={() => {
          selected = today
          if (view === 'Agenda') jumpTo = today
        }}
      >
        Today
      </button>
    </div>
    <div class="calendar-actions">
      <div class="view-switch" role="group" aria-label="Calendar view">
        {#each views as mode}
          <button aria-pressed={mode === view} onclick={() => (view = mode)}>{mode}</button>
        {/each}
      </div>

      <button class="secondary" onclick={() => (work = { date: selected })}>
        <Clock3 size={15} />Work session
      </button>
    </div>
  </header>

  <div class="planner-controls">
    <div class="filters">
      <label class="select-filter">
        <Folder size={14} />
        <span>{project || 'All projects'}</span>
        <ChevronDown size={13} />
        <select aria-label="Filter by project" bind:value={project}>
          <option value="">All projects</option>
          {#each projects as p (p.id)}<option value={p.name}>{p.name}</option>{/each}
        </select>
      </label>
      <label class="select-filter">
        <span>{status === 'open' ? 'Open' : status === 'completed' ? 'Completed' : 'All statuses'}</span>
        <ChevronDown size={13} />
        <select aria-label="Filter by status" bind:value={status}>
          <option value="open">Open</option>
          <option value="completed">Completed</option>
          <option value="">All statuses</option>
        </select>
      </label>
      <button
        class="sessions-toggle"
        aria-pressed={showSessions}
        onclick={() => (showSessions = !showSessions)}
      >
        <span>
          {#if showSessions}<Check size={11} strokeWidth={3} />{/if}
        </span>Sessions
      </button>
    </div>
    <span class="totals" aria-live="polite">
      {loading ? 'Updating…' : count + (count === 1 ? ' deadline' : ' deadlines')}
    </span>
  </div>

  <div class="calendar-body" aria-busy={loading}>
    {#if error}
      <div class="blank">
        <p role="alert">{error}</p>
        <button class="secondary" onclick={() => reload++}>Try again</button>
      </div>
    {:else if view === 'Month'}
      <div class="month-view">
        <div class="day-names">
          {#each headers as label}<span>{label}</span>{/each}
        </div>
        <div class="month-days" style:--rows={rows} bind:clientHeight={height}>
          {#each days as key, i (key)}
            {const entries = $derived(byDay.get(key) || [])}
            {const visible = $derived(entries.length > capacity ? capacity - 1 : capacity)}
            <div
              data-drop={key}
              class={[
                'month-day',
                {
                  other: !key.startsWith(month),
                  weekend: i % 7 > 4,
                  today: key === today,
                  over: drag?.key === key
                }
              ]}
            >
              {@render dateButton(key)}
              {#if entries.length}
                <button
                  class="day-count"
                  aria-label={'View ' + entries.length + ' scheduled on ' + key}
                  onclick={() => {
                    selected = key
                    view = 'Agenda'
                    jumpTo = key
                  }}
                >
                  {entries.length}
                </button>
              {/if}
              {#each entries.slice(0, visible) as item (item.id)}{@render entry(item)}{/each}
              {#if entries.length > visible}
                <button
                  class="more"
                  onclick={() => {
                    selected = key
                    view = 'Agenda'
                    jumpTo = key
                  }}
                >
                  +{entries.length - visible} more
                </button>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {:else if view === 'Week'}
      <div class="week-view" bind:this={timeline}>
        <div class="week-head">
          <div class="day-strip">All day</div>
          {#each days as key (key)}
            <div
              data-drop={key}
              class={['day-strip', { today: key === today, over: drag?.key === key && !drag?.time }]}
            >
              {@render dateButton(key, true)}
              {#each (byDay.get(key) || []).filter((e) => e.start < 0) as item (item.id)}{@render entry(
                  item
                )}{/each}
            </div>
          {/each}
        </div>
        <div class="week-grid">
          <div class="hour-labels">
            {#each hours as hour}<span>{timeOf(hour * 60)}</span>{/each}
          </div>
          {#each days as key (key)}
            <div class={['lane', { today: key === today }]} data-drop={key}>
              {#each hours as hour}
                <button
                  class="hour"
                  title={'Schedule work at ' + timeOf(hour * 60)}
                  aria-label={'Schedule work on ' + key + ' at ' + timeOf(hour * 60)}
                  tabindex="-1"
                  onclick={() => {
                    if (!suppressClick) work = { date: key, hour }
                  }}
                ></button>
              {/each}
              {#each (byDay.get(key) || []).filter((e) => e.start >= 0) as item (item.id)}
                <div
                  class="timed"
                  style:top={Math.min(1410, item.start) + 'px'}
                  style:left={(100 * item.column) / item.columns + '%'}
                  style:width={100 / item.columns + '%'}
                  style:height={Math.max(30, item.end - item.start) + 'px'}
                >
                  {@render entry(item)}
                </div>
              {/each}
              {#if key === today}<div
                  class="now-line"
                  style:top={now.getHours() * 60 + now.getMinutes() + 'px'}
                ></div>{/if}
              {#if drag?.key === key && drag.time}
                <div
                  class="drop-line"
                  style:top={Number(drag.time.slice(0, 2)) * 60 + Number(drag.time.slice(3)) + 'px'}
                ></div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {:else}
      <div class="agenda-view">
        {#each agendaDays as key (key)}
          <div
            class={['agenda-day', { today: key === today, over: drag?.key === key }]}
            data-agenda={key}
            data-drop={key}
          >
            <button class="agenda-date" title="New deadline" onclick={() => onnew(key)}>
              <b>{day(key).getDate()}</b><span>
                {key === today ? 'Today' : headers[(day(key).getDay() + 6) % 7]}
              </span>
            </button>
            <div>
              {#each byDay.get(key) || [] as item (item.id)}{@render entry(item, true)}{/each}
            </div>
          </div>
        {:else}
          <div class="blank">
            {#if loading}Loading…
            {:else}
              <CalendarDays size={28} strokeWidth={1.4} />
              <strong>Nothing scheduled here</strong>
              {#if project || status !== 'open' || !showSessions}
                <button
                  class="secondary"
                  onclick={() => {
                    project = ''
                    status = 'open'
                    showSessions = true
                  }}
                >
                  Reset filters
                </button>
              {:else}
                <button class="secondary" onclick={() => onnew(selected)}>
                  <Plus size={14} />Add deadline
                </button>
              {/if}
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <footer class="planner-footer">
    <span id="calendar-shortcuts">Move a deadline by dragging or pressing Shift + an arrow key.</span>
  </footer>
</section>

{#if drag}
  <div class="calendar-drag" style:left={drag.x + 12 + 'px'} style:top={drag.y + 12 + 'px'}>
    <strong>{drag.title}</strong>
    {#if drag.key}{drag.key} {drag.time}{/if}
  </div>
{/if}

{#if work}
  <WorkSession
    {...work}
    onclose={() => (work = undefined)}
    onopen={(id) => {
      work = undefined
      onopen(id)
    }}
    onsaved={(scheduled, sessionProject) => {
      notify(work?.session ? 'Work session removed' : 'Work session scheduled')
      if (scheduled) {
        selected = scheduled
        showSessions = true
        if (status === 'completed') status = 'open'
        if (project && project !== sessionProject) project = ''
      }
      work = undefined
      onchanged()
    }}
  />
{/if}
