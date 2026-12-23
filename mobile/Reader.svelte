<script lang="ts">
  import { onMount, tick } from 'svelte'
  import CalendarDays from '@lucide/svelte/icons/calendar-days'
  import FileText from '@lucide/svelte/icons/file-text'
  import Table2 from '@lucide/svelte/icons/table-2'
  import Settings2 from '@lucide/svelte/icons/settings-2'
  import QrCode from '@lucide/svelte/icons/qr-code'
  import ArrowLeft from '@lucide/svelte/icons/arrow-left'
  import ChevronRight from '@lucide/svelte/icons/chevron-right'
  import RefreshCw from '@lucide/svelte/icons/refresh-cw'
  import WifiOff from '@lucide/svelte/icons/wifi-off'
  import Clock3 from '@lucide/svelte/icons/clock-3'
  import Monitor from '@lucide/svelte/icons/monitor'
  import Smartphone from '@lucide/svelte/icons/smartphone'
  import Unlink from '@lucide/svelte/icons/unlink'
  import ShieldCheck from '@lucide/svelte/icons/shield-check'
  import mark from '../src/mark.svg'
  import {
    call,
    connect,
    defaults,
    due,
    late,
    remaining,
    show,
    back,
    dayOf,
    type Theme,
    type Status,
    type Deadline,
    type Tab,
    type Kind,
    type Document,
    type Sheet
  } from './phone'
  import Library from './Library.svelte'
  import Article from './Article.svelte'
  import Grid from './Grid.svelte'

  const tabs = [
    ['deadlines', 'Deadlines', CalendarDays],
    ['documents', 'Documents', FileText],
    ['sheets', 'Sheets', Table2]
  ] as const
  const themes: Theme[] = ['system', 'light', 'dark']
  const system = matchMedia('(prefers-color-scheme:dark)')
  let dark = $state(system.matches)
  let prefs = $state(defaults())
  let loaded = $state(false)
  let status = $state.raw<Status>()
  let deadlines = $state.raw<Deadline[]>([])
  let problem = $state('')
  let now = $state(new Date())
  let route = $state(location.hash.slice(1) || 'deadlines')
  let [section, id, cell] = $derived(route.split('/'))
  let tab = $derived((tabs.find((t) => section === t[0])?.[0] || 'deadlines') as Tab)
  let manifest = $derived(status?.manifest)
  let workspace = $derived(manifest ? manifest.workspace_id + '/' + manifest.workspace_epoch : '')
  let deadline = $derived(deadlines.find((d) => d.id === id))
  let files = $derived(section === 'document' ? manifest?.documents : manifest?.sheets)
  let info = $derived(files?.find((f) => f.id === id))
  const itemKey = $derived(info ? [workspace, section, info.id, info.hash].join('/') : '')
  let loadedItem = $state.raw<{key:string;file:Document | Sheet}>()
  const item = $derived(loadedItem?.key===itemKey?loadedItem.file:undefined)
  let loadError = $state('')
  let ready = $derived(!!manifest && !!status?.paired)
  let positionKey = $derived(workspace + '/' + section + '/' + id)
  let scroller = $state<HTMLElement>()
  let confirmation: HTMLDialogElement
  let pending = 0
  let observed = ''
  let refreshRequested = $state(false)
  let last = $derived(
    status?.lastSync
      ? new Intl.DateTimeFormat(undefined, {
          month: 'short',
          day: 'numeric',
          hour: 'numeric',
          minute: '2-digit'
        }).format(status.lastSync)
      : 'Never synced'
  )
  let syncText = $derived(
    status?.syncing
      ? 'Syncing…'
      : status?.error
        ? 'Offline'
        : !status?.lastSync
          ? 'Waiting for PC'
          : +now - status.lastSync < 60000
            ? 'Synced just now'
            : 'Synced ' + last
  )
  $effect(() => {
    document.documentElement.dataset.theme =
      prefs.theme === 'system' ? (dark ? 'dark' : 'light') : prefs.theme
  })
  async function apply(next: Status) {
    const token = ++pending
    status = next
    refreshRequested = false
    problem = ''
    const m = next.manifest
    if (!m || !next.paired) {
      observed = ''
      deadlines = []
      return
    }
    const key = m.workspace_id + '/' + m.workspace_epoch + '/' + m.deadlines
    if (key === observed) return
    try {
      const rows = await call('deadlines')
      if (token !== pending) return
      deadlines = rows
      observed = key
    } catch (e) {
      if (token === pending) problem = (e as Error).message
    }
  }
  $effect(() => {
    // A cache hash changes after a successful sync, even if only a sheet's
    // saved values were updated. Ignore late reads after navigation.
    const key = itemKey
    const kind = section
    const fileId = id
    loadedItem = undefined
    loadError = ''
    if (!key || (kind !== 'document' && kind !== 'sheet')) return
    let cancelled = false
    call(kind, fileId)
      .then((result) => {
        if (!cancelled && result.id === fileId) loadedItem = {key,file:result}
      })
      .catch((e) => {
        if (!cancelled) loadError = e.message
      })
    return () => {
      cancelled = true
    }
  })
  let saveTimer: ReturnType<typeof setTimeout>
  function save() {
    clearTimeout(saveTimer)
    if (loaded && status?.paired)
      void call('preferences', JSON.stringify(prefs)).catch(() => {
        problem = 'Reading preferences could not be saved.'
      })
  }
  function remember(key: string, top: number, left = 0) {
    const positions = prefs.positions
    delete positions[key]
    positions[key] = [Math.round(top), Math.round(left)]
    const keys = Object.keys(positions)
    if (keys.length > 100) delete positions[keys[0]]
    clearTimeout(saveTimer)
    saveTimer = setTimeout(save, 250)
  }
  async function action(op: 'refresh' | 'pair' | 'forget') {
    if (op === 'refresh' && (status?.syncing || refreshRequested)) return
    problem = ''
    refreshRequested = op === 'refresh'
    try {
      await call(op)
      if (op === 'forget') {
        prefs = defaults()
        location.replace('#deadlines')
      }
    } catch (e) {
      problem = (e as Error).message
    } finally {
      refreshRequested = false
    }
  }
  onMount(() => {
    const change = () => (dark = system.matches)
    const timer = setInterval(() => (now = new Date()), 30000)
    system.addEventListener('change', change)
    connect((next) => void apply(next))
    const initial = pending
    void call('status')
      .then((data) => {
        if (pending === initial) return apply(data)
      })
      .catch((e) => (problem = e.message))
    void call('preferences')
      .then((data) => {
        if (data) prefs = { ...defaults(), ...JSON.parse(data) }
      })
      .catch(() => {})
      .finally(() => (loaded = true))
    return () => {
      system.removeEventListener('change', change)
      clearInterval(timer)
      clearTimeout(saveTimer)
    }
  })
  function navigate() {
    if (confirmation?.open) confirmation.close()
    route = location.hash.slice(1) || 'deadlines'
    problem = ''
    void tick().then(() => scroller?.scrollTo(0, 0))
  }
  function changeTab(t: Tab) {
    if (route === t) scroller?.scrollTo(0, 0)
    else location.hash = t
  }
  let start = -1
  let pull = $state(0)
  function pullStart(e: TouchEvent) {
    start = scroller?.scrollTop === 0 && e.touches.length === 1 ? e.touches[0].clientY : -1
  }
  function pullMove(e: TouchEvent) {
    if (start < 0 || e.touches.length !== 1 || scroller?.scrollTop !== 0) return
    pull = Math.max(0, e.touches[0].clientY - start)
  }
  function pullEnd() {
    if (pull >= 85 && scroller?.scrollTop === 0) void action('refresh')
    pull = 0
    start = -1
  }
  function dueDay(d: Deadline) {
    return new Date(dayOf(d) + 'T12:00').toLocaleDateString(undefined, {
      weekday: 'long',
      month: 'long',
      day: 'numeric',
      year: 'numeric'
    })
  }
</script>

<svelte:window onhashchange={navigate} onpagehide={save} />
<svelte:document
  onvisibilitychange={() => {
    if (document.hidden) save()
    else now = new Date()
  }}
/>

{#if problem}<div class="problem" role="alert">{problem}</div>{/if}
{#if !status || !loaded}
  <div class="loading" role="status">
    <img src={mark} width="52" height="52" alt="Tauris" />{problem ? '' : 'Opening Tauris…'}
  </div>
{:else if !ready}
  <main class="scroller">
    <div class="welcome page">
      <img src={mark} alt="" width="72" height="72" />
      <h1>Tauris</h1>
      <p class="subtle">Read your deadlines, documents and spreadsheets offline.</p>
      <section>
        <h2>Connect your PC</h2>
        <div>
          <Monitor size={22} />
          <p>Open <strong>Settings → Phone access</strong> in Tauris on your PC.</p>
        </div>
        <div>
          <Smartphone size={22} />
          <p>Join the same Wi-Fi, then scan the QR code on your PC.</p>
        </div>
      </section>
      {#if status.syncing}
        <p role="status">
          {status.paired ? 'Saving your first offline copy…' : 'Approve this phone in Tauris on your PC.'}
        </p>
      {:else if status.paired}
        <button class="primary" onclick={() => action('refresh')}><RefreshCw size={18} />Retry sync</button>
        <button class="link" onclick={() => confirmation.showModal()}>Disconnect phone</button>
      {:else}
        <button class="primary" onclick={() => action('pair')}><QrCode size={20} />Scan pairing code</button>
      {/if}
      {#if status.error}<p class="danger" role="alert">{status.error}</p>{/if}
      <small><ShieldCheck size={16} />Private, read-only access</small>
    </div>
  </main>
{:else if manifest}
  {#if section === 'settings'}
    <header class="bar">
      <button aria-label="Back" onclick={back}><ArrowLeft size={22} /></button>
      <h1>Reading settings</h1>
    </header>
    <main class="scroller">
      <div class="page">
        <h2 class="section">Offline copy</h2>
        <div class="line">
          <p class="grow">Last successful sync<br /><small>{last}</small></p>
          <button class="link" disabled={status.syncing} onclick={() => action('refresh')}>
            <RefreshCw size={17} />{status.syncing ? 'Syncing…' : 'Sync now'}
          </button>
        </div>
        {#if status.error}<p class="danger">{status.error}</p>{/if}
        <p class="small note">
          Open Tauris on your PC and connect to the same Wi-Fi to refresh. This phone can only read saved
          content.
        </p>
        <h2 class="section">Appearance</h2>
        <div class="themes">
          {#each themes as t}
            <button
              class={{selected:prefs.theme === t}}
              aria-pressed={prefs.theme === t}
              onclick={() => {
                prefs.theme = t
                save()
              }}
            >
              {t}
            </button>
          {/each}
        </div>
        <h2 class="section">This phone</h2>
        <button class="danger" onclick={() => confirmation.showModal()}>
          <Unlink size={18} />Disconnect and erase offline copy
        </button>
      </div>
    </main>
  {:else if section === 'deadline' || section === 'document' || section === 'sheet'}
    <header class="bar">
      <button aria-label="Back" onclick={back}><ArrowLeft size={22} /></button>
      <h1 class="ellipsis grow">{section === 'deadline' ? 'Deadline' : (info?.title ?? 'Reader')}</h1>
      {#if status.error}<WifiOff size={17} aria-label="Offline" />{/if}
      <button
        aria-label="Refresh offline copy"
        disabled={status.syncing || refreshRequested}
        onclick={() => action('refresh')}
      >
        <RefreshCw size={18} class={status.syncing ? 'spinning' : ''} />
      </button>
    </header>
    {#if section === 'deadline' && deadline}
      <main class="scroller">
        <div class="page detail">
          <p class="line small">
            {deadline.project} · {deadline.priority[0].toUpperCase() + deadline.priority.slice(1)} priority
          </p>
          <h2>{deadline.title}</h2>
          <p class={['line',{danger:late(deadline, now)}]}>
            <Clock3 size={18} />{remaining(deadline, now)}
          </p>
          <p class="small">{dueDay(deadline)} · {due(deadline)}</p>
          {#if deadline.due_utc && deadline.timezone && deadline.timezone !== Intl.DateTimeFormat().resolvedOptions().timeZone}
            <small>Original time · {deadline.due_local.replace('T', ' ')} {deadline.timezone}</small>
          {/if}
          {#if deadline.description}<p class="body">{deadline.description}</p>{/if}
          <h3 class="section">Related work</h3>
          {#each [...manifest.documents.filter((f) => f.deadline_id === id), ...manifest.sheets.filter((f) => f.deadline_id === id)] as f}
            {const doc = $derived(manifest.documents.includes(f))}
            <button class="row" onclick={() => show(doc ? 'document' : 'sheet', f.id)}>
              {#if doc}<FileText size={21} class="accent" />{:else}<Table2 size={21} class="accent" />{/if}
              <span class="grow">
                <strong>{f.title}</strong><small>{doc ? 'Document' : 'Spreadsheet'}</small>
              </span>
              <ChevronRight size={17} />
            </button>
          {:else}<p class="small note">No documents or sheets attached.</p>{/each}
        </div>
      </main>
    {:else if section !== 'deadline' && info}
      {#if loadError}<p class="empty danger" role="alert">{loadError}</p>
      {:else if item}
        {#key positionKey}
          {#if 'content' in item}
            <Article
              doc={item}
              {manifest}
              {deadlines}
              size={prefs.text}
              resize={(n) => {
                prefs.text = n
                save()
              }}
              top={prefs.positions[positionKey]?.[0] ?? 0}
              remember={(top) => remember(positionKey, top)}
            />
          {:else}
            <Grid
              sheet={item}
              zoom={prefs.zoom}
              resize={(n) => {
                prefs.zoom = n
                save()
              }}
              initial={prefs.positions[positionKey]}
              jump={cell}
              remember={(top, left) => remember(positionKey, top, left)}
            />
          {/if}
        {/key}
      {:else}<p class="empty" role="status">Opening…</p>{/if}
    {:else}<p class="empty">This item is no longer in your offline copy.</p>{/if}
  {:else}
    <header class="bar home">
      <img src={mark} width="28" height="28" alt="" /><strong>Tauris</strong>
      <button
        class="sync grow"
        aria-label={'Refresh offline copy. ' + syncText}
        disabled={status.syncing || refreshRequested}
        onclick={() => action('refresh')}
      >
        {#if status.error}<WifiOff size={15} />{:else}<RefreshCw
            size={14}
            class={status.syncing ? 'spinning' : ''}
          />{/if}
        <span class="ellipsis" aria-live="polite">{syncText}</span>
      </button>
      <button aria-label="Reading settings" onclick={() => (location.hash = 'settings')}>
        <Settings2 size={21} />
      </button>
    </header>
    {#if pull > 20}<div class="pull">{pull >= 85 ? 'Release to refresh' : 'Pull to refresh'}</div>{/if}
    <main
      bind:this={scroller}
      class="scroller"
      ontouchstart={pullStart}
      ontouchmove={pullMove}
      ontouchend={pullEnd}
      ontouchcancel={() => {
        pull = 0
        start = -1
      }}
    >
      {#key tab}<Library {tab} {deadlines} {manifest} {now} />{/key}
    </main>
    <nav aria-label="Library">
      {#each tabs as [key, label, Icon]}
        <button aria-current={tab === key ? 'page' : undefined} onclick={() => changeTab(key)}>
          <span><Icon size={20} /></span>{label}
        </button>
      {/each}
    </nav>
  {/if}
{/if}
<dialog bind:this={confirmation} aria-labelledby="disconnect">
  <h2 id="disconnect">Erase this phone’s copy?</h2>
  <p>This removes the pairing and offline data from this phone. Your PC keeps all your work.</p>
  <div class="line">
    <button class="secondary" onclick={() => confirmation.close()}>Cancel</button>
    <button
      class="danger grow"
      onclick={() => {
        confirmation.close()
        void action('forget')
      }}
    >
      Disconnect and erase
    </button>
  </div>
</dialog>

<style>
  .loading,
  .welcome {
    display: flex;
    flex-direction: column;
    justify-content: center;
    align-items: center;
    gap: 14px;
    margin: auto;
  }
  .welcome {
    max-width: 430px;
    min-height: min-content;
    text-align: center;
    padding-block: 34px;
  }
  .welcome h1 {
    font-size: 2.08rem;
  }
  .welcome section {
    margin: 14px 0 8px;
    width: 100%;
    text-align: left;
    border-block: 1px solid var(--line);
    padding: 22px 0;
  }
  .welcome section div {
    display: flex;
    gap: 14px;
    margin-top: 18px;
    align-items: flex-start;
  }
  .welcome section :global(svg) {
    color: var(--accent);
    margin-top: 2px;
  }
  .welcome small {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .welcome button.primary {
    width: 100%;
    min-height: 48px;
  }
  .home {
    padding-left: var(--page);
    gap: 8px;
  }
  .home strong {
    font-size: 1.17rem;
  }
  .sync {
    font-size: 0.79rem;
    color: var(--muted);
    justify-content: flex-end;
    gap: 5px;
  }
  .pull,
  .problem {
    text-align: center;
    padding: 8px 16px;
    font-size: 0.88rem;
    color: var(--accent);
  }
  .problem {
    color: var(--danger);
    background: var(--paper);
  }
  nav {
    display: flex;
    justify-content: space-around;
    padding-block: 5px 7px;
    border-top: 1px solid var(--line);
    background: var(--surface);
  }
  nav button {
    flex: 1;
    max-width: 180px;
    flex-direction: column;
    gap: 3px;
    font-size: 0.8rem;
    font-weight: 520;
    color: var(--muted);
  }
  nav button span {
    display: grid;
    place-items: center;
    border-radius: 20px;
    width: 60px;
    height: 30px;
  }
  nav button[aria-current] {
    color: var(--accent);
    font-weight: 650;
  }
  nav button[aria-current] span {
    background: var(--tint);
  }
  .detail {
    padding-top: 26px;
    overflow-wrap: anywhere;
  }
  .detail h2 {
    margin-block: 10px 22px;
    font-size: 1.75rem;
  }
  .detail .line + .small {
    margin-top: 6px;
  }
  .body {
    white-space: pre-wrap;
    margin-top: 24px;
    line-height: 1.6;
  }
  .section {
    margin-bottom: 12px;
  }
  .note {
    margin-top: 14px;
  }
  .themes {
    display: flex;
    padding: 3px;
    border-radius: 10px;
    background: var(--paper);
  }
  .themes button {
    flex: 1;
    text-transform: capitalize;
  }
  dialog {
    padding: 24px;
  }
  dialog p {
    margin: 12px 0 20px;
  }
  :global(.spinning) {
    animation: spin 1.4s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (max-height: 500px) {
    nav button {
      flex-direction: row;
      gap: 6px;
      max-width: none;
    }
    nav button span {
      width: 38px;
    }
    nav {
      padding: 0;
    }
  }
</style>
