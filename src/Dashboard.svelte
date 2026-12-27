<script lang="ts">
  import { tick, untrack } from 'svelte'
  import {
    ArrowRight,
    ArrowUpRight,
    Bell,
    Check,
    ChevronLeft,
    ChevronRight,
    Circle,
    Clock3,
    Feather,
    FolderPlus,
    MessageSquareText,
    Pencil,
    Plus,
    Sun,
    Moon
  } from './icons'
  import { addDays, call, dateKey, dayOf, fail, when, type Deadline } from './api'
  import { lastOpen, type TodayData } from './startup'
  let {
    today,
    initial,
    dark,
    version,
    open,
    edit,
    setStatus,
    create,
    calendar,
    documents,
    settings,
    project
  }: {
    today: string
    initial?: TodayData | null
    dark: boolean
    version: number
    open: (id: string) => void
    edit: (d: Deadline) => void
    setStatus: (d: Deadline, s: Deadline['status']) => void
    create: () => void
    calendar: (day: string) => void
    documents: () => void
    settings: () => void
    project: () => void
  } = $props()
  const start = (day: string) => new Date(+day.slice(0, 4), +day.slice(5, 7) - 1, 1, 12)
  let month = $state(untrack(() => start(today)))
  // The dashboard always uses US English. Format the whole month without
  // initializing ICU or parsing the same date strings again on each update.
  const weekdays = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']
  const months = [
    'January',
    'February',
    'March',
    'April',
    'May',
    'June',
    'July',
    'August',
    'September',
    'October',
    'November',
    'December'
  ]
  function dayLabel(date: Date) {
    return (
      weekdays[date.getDay()] +
      ', ' +
      months[date.getMonth()] +
      ' ' +
      date.getDate() +
      ', ' +
      date.getFullYear()
    )
  }
  const offsets: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }
  let cursor = $state('')
  const first = $derived(dateKey(month))
  const tabDay = $derived([cursor, today].find((date) => date.startsWith(first.slice(0, 7))) ?? first)
  async function move(event: KeyboardEvent, date: string) {
    if (!offsets[event.key] || event.altKey || event.metaKey || event.ctrlKey) return
    event.preventDefault()
    const grid = (event.currentTarget as HTMLElement).parentElement
    cursor = dateKey(addDays(dayOf(date), offsets[event.key]))
    if (!cursor.startsWith(first.slice(0, 7))) month = start(cursor)
    await tick()
    grid?.querySelector<HTMLButtonElement>('[tabindex="0"]')?.focus()
  }
  const seed = untrack(() => (initial?.day === today ? initial : undefined))
  let data = $state.raw<TodayData | undefined>(seed)
  let dots = $state.raw<Record<string, string>>(seed?.dots ?? {})
  const items = $derived(data?.items ?? [])
  const recent = $derived(data?.recent)
  const alarms = $derived(data?.alarms ?? [])
  const sessions = $derived(data?.sessions ?? [])
  const initialized = $derived(data?.initialized)
  const ready = $derived(!!data)
  const days = $derived.by(() => {
    const offset = (month.getDay() + 6) % 7
    const last = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate()
    return Array.from({ length: Math.ceil((offset + last) / 7) * 7 }, (_, i) => {
      const day = addDays(month, i - offset)
      return { date: dateKey(day), label: dayLabel(day), outside: day.getMonth() !== month.getMonth() }
    })
  })
  const isOverdue = (item: Deadline) =>
    item.due_utc ? Date.parse(item.due_utc) < Date.now() : item.due_local < today
  const progress = $derived(
    recent?.word_target ? Math.min(100, Math.round((recent.word_count / recent.word_target) * 100)) : 0
  )

  // The initial response already includes the visible month. Track only
  // completed requests so a fast month change cannot cancel a needed refresh.
  const loaded = { day: seed?.day, month: seed?.month, version: untrack(() => version) }
  $effect(() => {
    const revision = version
    const key = dateKey(month)
    const dotsOnly = loaded.day === today && loaded.version === revision
    if (dotsOnly && loaded.month === key) return
    let active = true
    call<TodayData | Pick<TodayData, 'day' | 'month' | 'dots'>>('get_today', {
      today,
      month: key,
      dots_only: dotsOnly,
      resume: dotsOnly ? undefined : lastOpen()
    })
      .then((result) => {
        if (!active) return
        if ('items' in result) data = result
        dots = result.dots
        loaded.day = result.day
        loaded.month = result.month
        loaded.version = revision
      })
      .catch((error) => {
        if (active) fail(error)
      })
    return () => (active = false)
  })
  function shift(n: number) {
    month = new Date(month.getFullYear(), month.getMonth() + n, 1, 12)
  }
  const clock = (v: string) => new Date(v).toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' })
</script>

<div class="dashboard">
  <header>
    <h1>Today</h1>
    <time datetime={today}>
      {#if dark}<Moon size={14} />{:else}<Sun size={14} />{/if}
      {dayLabel(dayOf(today))}
    </time>
  </header>
  {#if ready}
    <div class="columns">
      <section class="agenda" aria-label="Today's agenda">
        {#if recent}
          <div class="resume">
            <Feather size={16} />
            <div>
              <strong class="clip" title={recent.title}>{recent.title}</strong>
              <small>
                {recent.word_count.toLocaleString()}{recent.word_target
                  ? ' / ' + recent.word_target.toLocaleString()
                  : ''} words
                {#if recent.word_target}
                  <progress aria-label="Writing progress" value={progress} max="100"></progress>
                {/if}
              </small>
            </div>
            <button class="secondary" onclick={() => open(recent!.id)}>
              {recent.word_count ? 'Resume writing' : 'Start writing'}<ArrowRight size={14} />
            </button>
          </div>
        {/if}

        {#if sessions.length}
          <section>
            <div class="section-title">
              <h2>Work sessions</h2>
              <button class="link" onclick={() => calendar(today)}>
                View calendar <ArrowUpRight size={13} />
              </button>
            </div>
            {#each sessions as session}
              <button class="session" onclick={() => open(session.deadline_id)}>
                <Clock3 size={15} /><strong class="clip">{session.title}</strong>
                <small>{clock(session.start)} – {clock(session.end)}</small>
              </button>
            {/each}
          </section>
        {/if}
        <section>
          <div class="section-title">
            <h2>Upcoming deadlines</h2>
            {#if items.length}
              <button class="link" onclick={documents}>View all <ArrowUpRight size={13} /></button>
            {/if}
          </div>
          {#each items as d (d.id)}
            <div class="row">
              <button
                class="icon complete"
                aria-label={'Complete ' + d.title}
                title="Mark complete"
                onclick={() => setStatus(d, 'completed')}
              >
                <Circle size={16} /><Check size={10} />
              </button>
              <button class="task-name" onclick={() => open(d.id)} title={d.title}>
                <strong class="clip">{d.title}</strong>
                <small>
                  <i class="project-tone" style:--project={d.color}></i><span class="clip">{d.project}</span>
                </small>
              </button>
              <time
                datetime={d.due_local}
                class={['due', { overdue: isOverdue(d), soon: d.due_local.startsWith(today) }]}
              >
                {when(d, today)}
              </time>
              <button
                class="icon edit"
                title="Edit deadline"
                aria-label={'Edit ' + d.title}
                onclick={() => edit(d)}
              >
                <Pencil size={14} />
              </button>
            </div>
          {:else}
            <div class="empty">
              <strong>{initialized ? 'No open deadlines' : 'Plan your first deadline'}</strong>
              <p>
                {initialized
                  ? 'Add a deadline when you’re ready to start another draft.'
                  : 'Each deadline includes a draft, research notes and reminders.'}
              </p>
              <button class="primary" onclick={() => create()}>
                <Plus size={15} />{initialized ? 'Add deadline' : 'Create your first deadline'}
              </button>
            </div>
          {/each}
        </section>
        {#if !initialized}
          <section>
            <div class="section-title"><h2>Quick actions</h2></div>
            {#each [{ name: 'Create a project', text: 'Organize related drafts, sources and deadlines', icon: FolderPlus, select: project }, { name: 'Connect ChatGPT', text: 'Set up Tauris Cloud in Settings', icon: MessageSquareText, select: settings }] as action}
              <button class="quick" onclick={action.select}>
                <action.icon size={16} />
                <span>
                  <strong>{action.name}</strong>
                  <small>{action.text}</small>
                </span>
                <ChevronRight size={14} />
              </button>
            {/each}
          </section>
        {/if}
      </section>
      <aside aria-label="Calendar and reminders">
        <section class="cal" aria-label="Mini calendar">
          <div class="cal-head">
            <button
              class="month"
              aria-live="polite"
              title="Return to this month"
              onclick={() => {
                cursor = ''
                month = start(today)
              }}
            >
              {months[month.getMonth()] + ' ' + month.getFullYear()}
            </button>
            <div class="spacer"></div>
            <button class="icon" aria-label="Previous month" onclick={() => shift(-1)}>
              <ChevronLeft size={15} />
            </button>
            <button class="icon" aria-label="Next month" onclick={() => shift(1)}>
              <ChevronRight size={15} />
            </button>
          </div>
          <div class="grid">
            {#each ['M', 'T', 'W', 'T', 'F', 'S', 'S'] as day}<span>{day}</span>{/each}
            {#each days as { date, label, outside }}
              <button
                class={{ outside, current: date === today }}
                title={date}
                aria-label={'Open calendar on ' + label + (dots[date] ? ', deadlines scheduled' : '')}
                aria-current={date === today ? 'date' : undefined}
                tabindex={date === tabDay ? 0 : -1}
                onkeydown={(event) => move(event, date)}
                onclick={() => calendar(date)}
              >
                {+date.slice(-2)}
                {#if dots[date]}<i class="project-tone" style:--project={dots[date]}></i>{/if}
              </button>
            {/each}
          </div>
          <button class="link cal-link" onclick={() => calendar(today)}>
            Open calendar <ArrowUpRight size={13} />
          </button>
        </section>
        <section class="reminders">
          <div class="section-title"><h2><Bell size={14} />Reminders</h2></div>
          {#each alarms as alarm}
            <button class="alarm" onclick={() => open(alarm.deadline_id)}>
              <span>
                <strong class="clip">{alarm.title}</strong>
                <small class={{ failed: alarm.status === 'failed' }}>
                  {alarm.status === 'failed' ? 'Delivery failed · ' : ''}{new Date(
                    alarm.at
                  ).toLocaleDateString('en-US', { month: 'short', day: 'numeric' })} · {clock(alarm.at)}
                </small>
              </span>
              <ChevronRight size={14} />
            </button>
          {:else}
            <p>No reminders scheduled.</p>
          {/each}
        </section>
      </aside>
    </div>
  {/if}
</div>

<style>
  .dashboard {
    container-type: inline-size;
    padding: var(--page-gutter);
    max-width: 1440px;
    margin-inline: auto;
  }
  header,
  .section-title,
  .cal-head,
  .row,
  .quick,
  .session,
  .alarm,
  .resume,
  header time,
  h2,
  small {
    display: flex;
    align-items: center;
  }
  header {
    gap: 14px;
    flex-wrap: wrap;
    row-gap: 4px;
    margin-bottom: 18px;
  }
  h1 {
    font-size: var(--page-title);
  }
  h2,
  .month {
    font-size: 14px;
    line-height: 1.4;
    font-weight: 600;
    letter-spacing: -0.02em;
    gap: 7px;
  }
  header time,
  small,
  p,
  .due {
    color: var(--muted);
    font-size: 12px;
    gap: 6px;
  }
  header time,
  p {
    font-size: 13px;
  }
  time,
  small,
  .grid {
    font-variant-numeric: tabular-nums;
  }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(246px, 26cqw, 296px);
    gap: var(--page-gutter);
  }
  .agenda {
    min-width: 0;
    container: agenda / inline-size;
  }
  aside {
    padding-left: var(--page-gutter);
    border-left: 1px solid var(--line);
    min-width: 0;
  }
  section + section,
  .resume + section {
    margin-top: 22px;
  }
  .section-title {
    justify-content: space-between;
    min-height: 34px;
    border-bottom: 1px solid var(--line);
  }
  .resume {
    gap: 12px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    background: var(--surface);
    border-radius: var(--radius);
    color: var(--accent);
  }
  .resume > div,
  .alarm span,
  .quick span {
    flex: 1;
    min-width: 0;
  }
  .resume strong,
  .alarm strong {
    display: block;
  }
  .resume button {
    color: var(--accent);
    font-size: 12px;
  }
  progress {
    width: min(72px, 18cqw);
    height: 5px;
    border: 0;
    border-radius: 6px;
    overflow: hidden;
    background: var(--line);
  }
  progress::-webkit-progress-bar {
    background: var(--line);
  }
  progress::-webkit-progress-value {
    background: var(--accent);
  }
  progress::-moz-progress-bar {
    background: var(--accent);
  }
  .link {
    font-size: 12px;
    font-weight: 520;
    color: var(--accent);
    gap: 4px;
    padding: 5px 0;
  }
  .link:hover,
  .month:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .row,
  .quick,
  .session,
  .alarm {
    width: 100%;
    justify-content: start;
    gap: 8px;
    min-height: 41px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    padding: 5px 0;
  }
  .row:hover,
  .quick:hover,
  .session:hover,
  .alarm:hover,
  .row:focus-within {
    background: var(--hover);
  }
  strong {
    font-size: 13px;
    font-weight: 540;
    letter-spacing: -0.01em;
    color: var(--ink);
  }
  .quick,
  .alarm,
  .session {
    color: var(--muted);
    padding: 8px 5px;
    gap: 10px;
  }
  .session small {
    margin-left: auto;
    white-space: nowrap;
  }
  .alarm {
    padding-inline: 1px;
  }
  .task-name {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(95px, 29%);
    gap: 10px;
    text-align: left;
    min-height: 30px;
    align-items: center;
  }
  .task-name:hover strong {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .task-name small {
    min-width: 0;
  }
  .task-name i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex: none;
  }
  .project-tone {
    background: var(--project-color);
  }
  .due {
    min-width: 132px;
    text-align: right;
    font-weight: 480;
  }
  .due.soon {
    color: var(--warning);
  }
  .due.overdue,
  .failed {
    color: var(--danger);
  }
  .complete {
    position: relative;
  }
  .complete :global(svg:nth-child(2)) {
    display: none;
    position: absolute;
  }
  .complete:hover :global(svg:nth-child(2)) {
    display: block;
  }
  .empty {
    padding: 20px 0;
    border-bottom: 1px solid var(--line);
  }
  .empty strong {
    font-size: 14px;
  }
  .empty p {
    margin: 5px 0 12px;
  }
  .cal,
  .reminders {
    min-width: 0;
  }
  .cal {
    text-align: center;
  }
  .cal-head {
    margin-bottom: 4px;
    gap: 2px;
  }
  .cal-head .icon {
    width: 26px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    font-size: 12px;
    row-gap: 2px;
  }
  .grid span {
    padding: 3px 0;
    font-size: 11px;
    color: var(--muted);
    font-weight: 540;
  }
  .grid button {
    width: min(100%, 29px);
    height: 29px;
    position: relative;
    border-radius: var(--radius);
    justify-self: center;
  }
  .grid button:hover {
    background: var(--hover);
  }
  .grid .outside {
    color: var(--faint);
  }
  .grid .current {
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 580;
  }
  .grid i {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    position: absolute;
    bottom: 2px;
  }
  .current .project-tone {
    background: var(--on-accent);
  }
  .cal-link {
    margin-top: 6px;
  }
  .reminders p {
    padding: 12px 0;
  }
  @container (max-width:680px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
    aside {
      border: 0;
      padding: 0;
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 235px), 1fr));
      gap: var(--page-gutter);
    }
    .reminders {
      margin: 0;
    }
  }
  @container agenda (max-width: 605px) {
    .row {
      gap: 3px;
    }
    .task-name {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }
    .due {
      min-width: 0;
      max-width: 34%;
    }
  }
  @container agenda (max-width:420px) {
    .resume {
      gap: 7px;
      padding: 9px;
    }
    .resume > :global(svg),
    .resume button :global(svg),
    progress {
      display: none;
    }
    .resume button {
      padding-inline: 8px;
    }
    .session small {
      font-size: 11px;
    }
  }
</style>
