<script lang="ts">
  import { untrack } from 'svelte'
  import {
    ArrowRight,
    ArrowUpRight,
    Bell,
    CalendarPlus,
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
  import { addDays, call, dateKey, dayOf, fail, when, type Deadline, type Session } from './api'
  let {
    today,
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
  type Alarm = { title: string; deadline_id: string; at: string; status: string }
  const start = (day: string) => new Date(+day.slice(0, 4), +day.slice(5, 7) - 1, 1, 12)
  let month = $state(untrack(() => start(today)))
  let items = $state.raw<Deadline[]>([]),
    recent = $state.raw<Deadline>(),
    alarms = $state.raw<Alarm[]>([]),
    sessions = $state.raw<Session[]>([])
  let dots = $state.raw<Record<string, string>>({})
  let initialized = $state(false),
    ready = $state(false)
  const days = $derived.by(() => {
    const offset = (month.getDay() + 6) % 7
    const last = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate()
    return Array.from({ length: Math.ceil((offset + last) / 7) * 7 }, (_, i) =>
      dateKey(addDays(month, i - offset))
    )
  })
  const isOverdue = (item: Deadline) =>
    item.due_utc ? Date.parse(item.due_utc) < Date.now() : item.due_local < today
  const progress = $derived(
    recent?.word_target ? Math.min(100, Math.round((recent.word_count / recent.word_target) * 100)) : 0
  )

  $effect(() => {
    void version
    const dates = { from: days[0], to: days[days.length - 1], limit: 1000 }
    let active = true
    call<Deadline[]>('list_deadlines', dates)
      .then((result) => {
        if (active) dots = Object.fromEntries(result.map((d) => [d.due_local.slice(0, 10), d.color]))
      })
      .catch(fail)
    return () => (active = false)
  })
  $effect(() => {
    void version
    let active = true
    const resume = localStorage.getItem('last-open')
    Promise.all([
      call<Deadline[]>('list_deadlines', { limit: 8 }),
      call<Deadline[]>('list_deadlines', { sort: 'recent', limit: 1 }),
      call<Alarm[]>('list_reminders', { limit: 4 }),
      call<Session[]>('list_work_sessions', { from: today, to: today }),
      call<Deadline[]>('list_deadlines', { status: 'all', limit: 1 }),
      resume ? call<Deadline>('get_deadline', { id: resume }).catch(() => null) : null
    ])
      .then(([all, last, notices, blocks, any, previous]) => {
        if (!active) return
        items = all
        recent = previous?.status === 'open' ? previous : last[0]
        alarms = notices
        sessions = blocks
        initialized = any.length > 0
        ready = true
      })
      .catch(fail)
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
    <span>
      {#if dark}<Moon size={17} />{:else}<Sun size={17} />{/if}{dayOf(today).toLocaleDateString('en-US', {
        weekday: 'long',
        month: 'long',
        day: 'numeric',
        year: 'numeric'
      })}
    </span>
  </header>
  {#if ready}
    <div class="columns">
      <section class="agenda">
        <div class="feature">
          <div class="tag">
            <Feather size={15} />{recent
              ? 'Continue writing'
              : initialized
                ? 'Your workspace'
                : 'Getting started'}
          </div>
          {#if recent}
            <h2 title={recent.title}>{recent.title}</h2>
            <p>
              {recent.word_count.toLocaleString()}{recent.word_target
                ? ' / ' + recent.word_target.toLocaleString()
                : ''} words <span>·</span>
              {when(recent, today)}
            </p>
            {#if recent.word_target}<div class="progress"><div style:width={progress + '%'}></div></div>{/if}
            <button onclick={() => open(recent!.id)}>
              {recent.word_count ? 'Resume writing' : 'Start writing'}<ArrowRight size={16} />
            </button>
          {:else}
            <h2>{initialized ? 'All caught up' : 'Welcome to Tauris'}</h2>
            <p>
              {initialized
                ? 'You have no open deadlines.'
                : 'Each deadline has a draft, a research notebook and reminders.'}
            </p>
            <button onclick={() => create()}>
              <Plus size={16} />{initialized ? 'New deadline' : 'Create your first deadline'}
            </button>
          {/if}
        </div>

        {#if sessions.length}
          <div class="section-title"><h2>Work sessions</h2></div>
          {#each sessions as session}
            <button class="session" onclick={() => open(session.deadline_id)}>
              <Clock3 size={16} /><span class="clip">{session.title}</span><small>
                {clock(session.start)} – {clock(session.end)}
              </small>
            </button>
          {/each}
        {/if}
        {#if initialized}
          <div class="section-title">
            <h2>Upcoming deadlines</h2>
            <button class="link" onclick={documents}>View all <ArrowUpRight size={14} /></button>
          </div>
          {#each items as d (d.id)}
            <div class="row">
              <button
                class="icon complete"
                aria-label={'Complete ' + d.title}
                title="Mark complete"
                onclick={() => setStatus(d, 'completed')}
              >
                <Circle size={19} /><Check size={12} />
              </button>
              <button class="task-name" onclick={() => open(d.id)}>
                <strong class="clip">{d.title}</strong><small>
                  <i class="project-tone" style:--project={d.color}></i>{d.project}
                </small>
              </button>
              <span class={['due', { overdue: isOverdue(d), soon: d.due_local.startsWith(today) }]}>
                {when(d, today)}
              </span>
              <button
                class="icon edit"
                title="Edit deadline"
                aria-label={'Edit ' + d.title}
                onclick={() => edit(d)}
              >
                <Pencil size={15} />
              </button>
            </div>
          {:else}
            <p class="muted">New deadlines will appear here in due date order.</p>
          {/each}
        {:else}
          <div class="section-title"><h2>Quick actions</h2></div>
          {#each [{ name: 'Plan a deadline', text: 'Set a due date and reminders', icon: CalendarPlus, select: () => create() }, { name: 'Create a project', text: 'Group deadlines by subject or goal', icon: FolderPlus, select: project }, { name: 'Connect ChatGPT', text: 'Manage deadlines and drafts through MCP', icon: MessageSquareText, select: settings }] as action}
            <button class="quick" onclick={action.select}>
              <span class="tile"><action.icon size={19} /></span>
              <span class="task-name"><strong>{action.name}</strong><small>{action.text}</small></span>
              <ChevronRight size={16} />
            </button>
          {/each}
        {/if}
      </section>
      <aside>
        <section class="cal">
          <div class="cal-head">
            <button class="month" title="Return to this month" onclick={() => (month = start(today))}>
              {month.toLocaleDateString('en-US', { month: 'long', year: 'numeric' })}
            </button>
            <div class="spacer"></div>
            <button class="icon" aria-label="Previous month" onclick={() => shift(-1)}>
              <ChevronLeft size={16} />
            </button>
            <button class="icon" aria-label="Next month" onclick={() => shift(1)}>
              <ChevronRight size={16} />
            </button>
          </div>
          <div class="grid">
            {#each ['M', 'T', 'W', 'T', 'F', 'S', 'S'] as day}<span>{day}</span>{/each}
            {#each days as date}
              <button
                class={{ outside: !date.startsWith(dateKey(month).slice(0, 7)), current: date === today }}
                title={date}
                onclick={() => calendar(date)}
              >
                {+date.slice(-2)}
                {#if dots[date]}<i class="project-tone" style:--project={dots[date]}></i>{/if}
              </button>
            {/each}
          </div>
          <button class="link cal-link" onclick={() => calendar(today)}>
            Open calendar <ArrowUpRight size={14} />
          </button>
        </section>
        <section class="reminders">
          <div class="section-title">
            <h2>Reminders</h2>
            <Bell size={17} />
          </div>
          {#each alarms as alarm}
            <button class="alarm" onclick={() => open(alarm.deadline_id)}>
              <i></i><span>
                <strong class="clip">{alarm.title}</strong><small>
                  {alarm.status === 'failed' ? 'Delivery failed · ' : ''}{new Date(
                    alarm.at
                  ).toLocaleDateString('en-US', { month: 'short', day: 'numeric' })} · {clock(alarm.at)}
                </small>
              </span>
            </button>
          {:else}
            <div class="no-alarms">
              <span>No reminders scheduled</span>
              <p>Alerts for upcoming deadlines will appear here.</p>
            </div>
          {/each}
        </section>
      </aside>
    </div>
  {/if}
</div>

<style>
  .dashboard {
    padding: 34px clamp(26px, 4vw, 64px) 48px;
    max-width: 1360px;
    margin: auto;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 18px;
    margin-bottom: 23px;
  }
  h1 {
    font: 540 42px/1.15 var(--serif);
    letter-spacing: -0.055em;
    color: var(--heading);
  }
  header span,
  .tag,
  .cal-head,
  .section-title,
  .row,
  .due,
  small {
    display: flex;
    align-items: center;
  }
  header span {
    font-size: 13px;
    gap: 8px;
    color: var(--muted);
    letter-spacing: -0.01em;
  }
  header :global(svg) {
    color: var(--warning);
    align-self: center;
  }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(274px, 23vw, 324px);
    gap: clamp(25px, 3.2vw, 52px);
  }
  .agenda {
    min-width: 0;
  }
  .feature {
    position: relative;
    isolation: isolate;
    --scene: url('./landscape.svg');
    --wash: #e6eee1;
    --detail: #384f42;
    --progress: #39745c;
    background: var(--wash);
    color: var(--heading);
    padding: clamp(22px, 2.35vw, 36px);
    overflow: hidden;
    border-radius: 17px;
    min-height: clamp(225px, 18.5vw, 292px);
    display: flex;
    align-items: start;
    justify-content: center;
    flex-direction: column;
  }
  :global([data-theme='dark']) .feature {
    --scene: url('./night.svg');
    --wash: #1b3632;
    --detail: #d0e7db;
    --progress: #9eddb4;
  }
  .feature::before {
    content: '';
    position: absolute;
    inset: 0;
    z-index: -1;
    background:
      linear-gradient(
        90deg,
        var(--wash) 2%,
        color-mix(in srgb, var(--wash) 82%, transparent) 51%,
        transparent 76%
      ),
      var(--scene) no-repeat right center;
    background-size: cover;
  }
  .tag {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.115em;
    gap: 8px;
    font-weight: 660;
    color: var(--accent);
    margin-bottom: 16px;
  }
  .feature h2 {
    font: 540 clamp(26px, 2.5vw, 38px)/1.12 var(--serif);
    letter-spacing: -0.05em;
    width: 63%;
    overflow: hidden;
    overflow-wrap: anywhere;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .feature p {
    font-size: 13px;
    color: var(--detail);
    max-width: min(50%, 268px);
    line-height: 1.6;
    margin-top: 8px;
  }
  .feature p span {
    margin: 0 3px;
  }
  .progress {
    width: 34%;
    height: 4px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--progress) 23%, var(--wash));
    margin-top: 10px;
    overflow: hidden;
  }
  .progress div {
    height: 100%;
    border-radius: inherit;
    background: var(--progress);
  }
  .feature button {
    background: var(--accent);
    color: var(--on-accent);
    margin-top: 23px;
    border-radius: 9px;
    padding: 10px 15px;
    font-size: 13px;
    font-weight: 520;
    gap: 9px;
  }
  .feature button:hover {
    background: color-mix(in srgb, var(--accent), var(--ink) 26%);
  }
  .section-title {
    justify-content: space-between;
    margin: 31px 0 9px;
    min-height: 30px;
  }
  .section-title h2 {
    font-size: 18px;
    letter-spacing: -0.04em;
    font-weight: 590;
  }
  .link {
    font-size: 12.5px;
    font-weight: 520;
    color: var(--accent);
    gap: 5px;
  }
  .link:hover,
  .month:hover {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .row,
  .quick,
  .session {
    display: flex;
    width: 100%;
    gap: 12px;
    padding: 16px 2px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    justify-content: start;
  }
  .row {
    gap: 9px;
  }
  .quick:hover strong,
  .task-name:hover strong,
  .alarm:hover strong {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .quick {
    gap: 15px;
    padding: 17px 2px;
    color: var(--muted);
  }
  .tile {
    width: 40px;
    height: 40px;
    display: grid;
    place-items: center;
    background: var(--tint);
    border-radius: 11px;
    color: var(--accent);
  }
  .quick:nth-of-type(2) .tile {
    background: color-mix(in srgb, var(--warning) 13%, var(--surface));
    color: var(--warning);
  }
  .quick:nth-of-type(3) .tile {
    background: color-mix(in srgb, var(--violet) 13%, var(--surface));
    color: var(--violet);
  }
  .task-name,
  .alarm span {
    display: flex;
    text-align: left;
    flex-flow: column;
    align-items: stretch;
    gap: 4px;
    flex: 1;
    min-width: 0;
  }
  strong {
    font-size: 14px;
    font-weight: 560;
    letter-spacing: -0.018em;
    color: var(--ink);
  }
  small {
    gap: 6px;
    color: var(--muted);
    font-size: 12.5px;
  }
  .row small i,
  .alarm i {
    height: 7px;
    width: 7px;
    border-radius: 50%;
    flex: none;
  }
  .project-tone {
    background: var(--project-color);
  }
  .current .project-tone {
    background: var(--on-accent);
  }
  .alarm i {
    background: var(--accent);
  }
  .complete {
    position: relative;
    color: var(--faint);
  }
  .complete :global(svg:nth-child(2)) {
    display: none;
    position: absolute;
  }
  .complete:hover :global(svg:nth-child(2)) {
    display: block;
  }
  .due {
    font-size: 12px;
    color: var(--muted);
    font-weight: 480;
    flex-shrink: 0;
  }
  .due.soon {
    color: var(--warning);
  }
  .due.overdue {
    color: var(--danger);
  }
  .session small {
    margin-left: auto;
    white-space: nowrap;
  }
  .cal {
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 16px;
    padding: 15px 18px 14px;
    text-align: center;
    box-shadow: 0 2px 5px #26342a03;
  }
  .cal-head {
    margin: 0 0 8px 5px;
  }
  .month {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.025em;
  }
  .cal-head .icon {
    width: 26px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    font-size: 12.5px;
    row-gap: 2px;
    font-variant-numeric: tabular-nums;
  }
  .grid span {
    color: var(--muted);
    padding: 5px 0;
    font-size: 11px;
    font-weight: 520;
  }
  .grid button {
    width: 31px;
    height: 31px;
    position: relative;
    border-radius: 50%;
    justify-self: center;
  }
  .grid button:hover {
    background: var(--tint);
  }
  .grid button.outside {
    color: var(--faint);
    font-weight: 400;
  }
  .grid button.current {
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 570;
    opacity: 1;
  }
  .grid i {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    position: absolute;
    bottom: 2px;
  }
  .cal-link {
    margin-top: 12px;
    padding-top: 13px;
    border-top: 1px solid var(--line);
    width: 100%;
  }
  .reminders {
    padding: 0 3px;
  }
  .reminders .section-title {
    margin-top: 25px;
  }
  .reminders :global(svg) {
    color: var(--muted);
  }
  .alarm {
    display: flex;
    align-items: baseline;
    gap: 11px;
    padding: 12px 0;
    text-align: left;
    width: 100%;
    border-bottom: 1px solid var(--line);
  }
  .alarm strong {
    font-size: 13px;
    font-weight: 540;
  }
  .no-alarms {
    padding: 12px 0;
    font-size: 13px;
  }
  .no-alarms span {
    font-weight: 510;
  }
  .no-alarms p {
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.6;
    margin-top: 5px;
    max-width: 230px;
  }
  @media (min-width: 1400px) {
    .grid button {
      width: 34px;
      height: 34px;
    }
  }
  @media (max-width: 1190px) {
    .feature::before {
      background-position: 76% center;
    }
    .feature {
      aspect-ratio: auto;
    }
    .feature p {
      max-width: 63%;
    }
    .dashboard {
      padding-inline: 28px;
    }
    .columns {
      gap: 25px;
    }
  }
  @media (max-width: 1000px) {
    .columns {
      grid-template-columns: minmax(0, 1fr) 248px;
    }
    .cal {
      padding: 12px;
    }
    .row {
      flex-wrap: wrap;
      gap: 5px;
    }
    .feature::before {
      background-image:
        linear-gradient(
          90deg,
          var(--wash),
          color-mix(in srgb, var(--wash) 83%, transparent) 64%,
          transparent 98%
        ),
        var(--scene);
      background-position: 70% center;
    }
    .feature p {
      max-width: 70%;
    }
    .feature h2 {
      width: 71%;
    }
  }
  @media (max-width: 740px) {
    .dashboard {
      padding: 24px 18px;
    }
    .columns {
      display: block;
    }
    .columns > aside {
      margin-top: 30px;
      display: grid;
      gap: 20px;
      grid-template-columns: repeat(auto-fit, minmax(min(242px, 100%), 1fr));
    }
    .feature::before {
      background-position: 70% center;
    }
    .reminders .section-title {
      margin-top: 0;
    }
    header {
      align-items: start;
      flex-direction: column;
      gap: 5px;
      margin-bottom: 18px;
    }
    h1 {
      font-size: 35px;
    }
  }
  @media (max-width: 480px) {
    .feature {
      padding: 21px;
    }
    .feature p {
      max-width: 71%;
    }
    .task-name {
      width: 100%;
    }
    .row .task-name {
      flex-basis: 65%;
    }
    .row .due {
      order: 4;
      margin-left: 36px;
      flex-basis: calc(100% - 36px);
    }
    .quick small {
      font-size: 12px;
    }
  }
</style>
