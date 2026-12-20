<script lang="ts">
  import { onMount } from 'svelte'
  import { listen } from '@tauri-apps/api/event'
  import {
    Sun,
    Moon,
    CalendarDays,
    Files,
    BookOpen,
    Archive,
    Settings2,
    Search,
    Plus,
    ChevronRight,
    PanelLeft,
    Bell,
    X,
    Check,
    HardDrive,
    CircleAlert,
    Undo2,
    PencilLine,
    Menu
  } from './icons'
  import {
    call,
    dateKey,
    fail,
    native,
    notify,
    watch,
    when,
    type Change,
    type Deadline,
    type Project,
    type Settings,
    type Theme,
    type Toast
  } from './api'
  import type { Figure } from './sheets/figure'
  import SheetIcon from '@lucide/svelte/icons/sheet'
  import mark from './mark.svg'
  import Dashboard from './Dashboard.svelte'
  import Library from './Library.svelte'
  import Dialog from './Dialog.svelte'

  const navigation = [
    { label: 'Today', icon: Sun },
    { label: 'Calendar', icon: CalendarDays },
    { label: 'Documents', icon: Files },
    { label: 'Sheets', icon: SheetIcon },
    { label: 'Research', icon: BookOpen }
  ]
  type Page =
    | 'Today'
    | 'Calendar'
    | 'Documents'
    | 'Research'
    | 'Archive'
    | 'Settings'
    | 'Project'
    | 'Editor'
    | 'Sheets'
    | 'Sheet'
  type Hit = {
    sheet_id?: string
    note_id?: string
    deadline_id: string
    title: string
    snippet: string
    kind: string
  }
  type Alarm = { id: string; title: string; deadline_id: string; at: string; status: string }
  type Activity = { action: string; actor: string; created_at: string; deadline_id?: string }
  let page = $state<Page>('Today'),
    last = $state<Page>('Today')
  let today = $state(dateKey(new Date())),
    selectedDate = $state(dateKey(new Date()))
  let projects = $state<Project[]>([]),
    selectedProject = $state('')
  let deadline = $state<Deadline>(),
    editor = $state<{ flush: () => Promise<void> }>(),
    initialNote = $state<string>()
  let pendingFigure = $state.raw<Figure>()
  let sheetId = $state(''),
    sheetDeadline = $state<Deadline>(),
    sheetView = $state<{ flush: () => Promise<void> }>()
  let modal = $state<{ date: string; deadline?: Deadline }>()
  let popup = $state<'search' | 'activity' | 'project' | null>(null)
  let theme = $state<Theme>()
  let themeSaving = $state(false)
  let themeRequest = 0
  let version = $state(0),
    error = $state(''),
    loaded = $state(false)
  let collapsed = $state(false),
    focus = $state(false),
    mobile = $state(false)
  let toast = $state<Toast>(),
    toastTimeout: number
  let query = $state(''),
    hits = $state<Hit[]>([]),
    finding = $state(false)
  let activity = $state<Activity[]>([]),
    reminders = $state<Alarm[]>([])
  const colors = ['#167768', '#6b8f36', '#d08a36', '#c95e4c', '#be6392', '#9070ba', '#537ac4', '#4796a0']
  let edited = $state<Project>(),
    projectName = $state(''),
    color = $state(colors[0]),
    projectError = $state('')
  let panel: HTMLElement
  let visibleTitle = $derived(page === 'Project' ? selectedProject : page)
  const preference = window.matchMedia('(prefers-color-scheme:dark)')
  let systemDark = $state(preference.matches)
  const dark = $derived(theme === 'system' ? systemDark : theme === 'dark')
  const toggleLabel = $derived(dark ? 'Switch to light mode' : 'Switch to dark mode')
  $effect(() => {
    if (!theme) return
    const root = document.documentElement
    root.dataset.theme = dark ? 'dark' : 'light'
    const chrome = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')
    if (chrome) chrome.content = getComputedStyle(root).getPropertyValue('--bg').trim()
    try {
      localStorage.setItem('tauris-theme', theme)
    } catch {
      // The saved preference is still available in SQLite.
    }
  })

  async function loadTheme() {
    if (themeSaving) return
    const request = ++themeRequest
    const settings = await call<Settings>('get_settings')
    if (request === themeRequest) theme = settings.theme ?? 'system'
  }
  async function setTheme(next: Theme) {
    if (themeSaving || theme === next) return
    const previous = theme
    themeRequest++
    themeSaving = true
    theme = next
    try {
      await call('set_preferences', { theme: next })
    } catch (e) {
      theme = previous
      fail(e)
    } finally {
      themeSaving = false
    }
  }

  async function loadProjects() {
    projects = (await call<{ projects: Project[] }>('get_context')).projects
  }
  async function init() {
    try {
      await Promise.all([loadProjects(), loadTheme()])
      loaded = true
      const initial = native
        ? (await call('native_status').catch(() => null))?.initial_id
        : location.hash.match(/^#deadline\/([a-f0-9-]+)$/)?.[1]
      if (initial) await open(initial)
      else if (!native) await followSheetHash()
    } catch (e) {
      error = String(e)
    }
  }
  async function flush() {
    if (editor) await editor.flush()
    if (sheetView) await sheetView.flush()
  }
  async function go(target: Page, project?: string, link?: Deadline, id?: string) {
    try {
      await flush()
      if (project !== undefined) selectedProject = project
      if (target === 'Sheets') sheetDeadline = link
      if (target === 'Sheet' && id) sheetId = id
      focus = false
      mobile = false
      popup = null
      page = target
      if (target !== 'Editor') {
        deadline = undefined
        if (!native && (location.hash || target === 'Sheet'))
          history.replaceState(null, '', location.pathname + (target === 'Sheet' ? '#sheet/' + sheetId : ''))
      }
      if (panel) panel.scrollTop = 0
    } catch (e) {
      fail(e)
    }
  }
  async function followSheetHash() {
    const id = location.hash.match(/^#sheet\/([a-f0-9-]+)$/)?.[1]
    if (id) await openSheet(id)
  }
  function openSheet(id: string) {
    return go('Sheet', undefined, undefined, id)
  }
  function openHit(hit: Hit) {
    if (hit.sheet_id) return openSheet(hit.sheet_id)
    return open(hit.deadline_id, hit.note_id)
  }
  async function open(id: string, noteId?: string, figure?: Figure) {
    try {
      await flush()
      const d = await call<Deadline>('get_deadline', { id })
      if (d.status === 'trashed') return notify('Restore this deadline from the trash first.')
      if (page !== 'Editor') last = page
      deadline = d
      initialNote = noteId
      pendingFigure = figure
      await go('Editor')
      if (d.status === 'open') localStorage.setItem('last-open', d.id)
      if (!native) history.replaceState(null, '', '#deadline/' + id)
    } catch (e) {
      fail(e)
    }
  }
  function create(date = page === 'Calendar' ? selectedDate : today) {
    mobile = false
    modal = { date }
  }
  function edit(d: Deadline) {
    modal = { date: d.due_local.slice(0, 10), deadline: d }
  }
  async function undo(d: Deadline) {
    try {
      const previous = await call<Deadline>('undo_deadline', { id: d.id, revision: d.revision })
      if (deadline?.id === d.id) {
        if (previous.status === 'trashed') await go(last)
        else deadline = previous
      }
      version++
      notify('Change undone')
    } catch (e) {
      fail(e)
    }
  }
  function changed(before?: Deadline, after?: Deadline) {
    version++
    if (!after) return
    if (deadline?.id === after.id) deadline = after
    const message = !before
      ? 'Deadline created'
      : after.status === before.status
        ? 'Deadline updated'
        : {
            completed: 'Marked complete',
            archived: 'Moved to archive',
            trashed: 'Moved to trash',
            open: 'Deadline reopened'
          }[after.status]
    notify(message, false, () => void undo(after))
  }
  async function setStatus(d: Deadline, status: Deadline['status']) {
    try {
      const updated = await call<Deadline>('update_deadline', { id: d.id, revision: d.revision, status })
      changed(d, updated)
    } catch (e) {
      fail(e)
    }
  }
  function saveDeadline(d: Deadline) {
    const before = modal?.deadline
    modal = undefined
    changed(before, d)
    if (!before && page === 'Today') void open(d.id)
  }
  function showProject(p?: Project) {
    edited = p
    projectError = ''
    projectName = p?.name || ''
    color = p?.color || colors[projects.length % colors.length]
    popup = 'project'
  }
  async function saveProject(e: SubmitEvent) {
    e.preventDefault()
    try {
      const project = await call<Project>('save_project', { id: edited?.id, name: projectName.trim(), color })
      if (selectedProject === edited?.name) selectedProject = project.name
      await loadProjects()
      version++
      popup = null
      mobile = false
      notify(edited ? 'Project updated' : 'Project created')
    } catch (e) {
      projectError = e instanceof Error ? e.message : String(e)
    }
  }
  async function showActivity() {
    try {
      ;[activity, reminders] = await Promise.all([
        call('get_activity'),
        call('list_reminders', { limit: 100 })
      ])
      popup = 'activity'
    } catch (e) {
      fail(e)
    }
  }
  function search() {
    mobile = false
    query = ''
    popup = 'search'
  }
  $effect(() => {
    if (popup !== 'search') return
    const q = query.trim()
    let active = true
    finding = true
    const timer = setTimeout(
      async () => {
        try {
          const results = q
            ? await call<Hit[]>('search_workspace', { query: q })
            : (await call<Deadline[]>('list_deadlines', { sort: 'recent', limit: 6 })).map((d) => ({
                deadline_id: d.id,
                title: d.title,
                kind: 'Deadline',
                snippet: when(d, today)
              }))
          if (active) hits = results
        } catch (e) {
          fail(e)
        } finally {
          if (active) finding = false
        }
      },
      q ? 110 : 0
    )
    return () => {
      active = false
      clearTimeout(timer)
    }
  })
  function shortcut(e: KeyboardEvent) {
    if (e.defaultPrevented || document.querySelector('dialog[open]')) return
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault()
      search()
      return
    }
    if (e.key === 'Escape') {
      mobile = false
      return
    }
    if (
      e.ctrlKey ||
      e.altKey ||
      e.metaKey ||
      (e.target as Element)?.closest('input,textarea,select,[contenteditable]')
    )
      return
    if (page !== 'Sheet' && e.key.toLowerCase() === 'n') {
      e.preventDefault()
      create()
    }
  }
  function showToast(e: Event) {
    toast = (e as CustomEvent<Toast>).detail
    clearTimeout(toastTimeout)
    toastTimeout = window.setTimeout(() => (toast = undefined), toast.undo || toast.error ? 6500 : 3500)
  }
  async function onChange(event: Change) {
    if (
      !native &&
      (event.action === 'set_preferences' ||
        event.action === 'restore_backup' ||
        (event.action === 'refresh' && loaded))
    ) {
      await loadTheme()
    }
    if (event.action === 'reminders_changed') {
      if (page === 'Today') version++
      return
    }
    if (event.action === 'notification') {
      if ('Notification' in window && Notification.permission === 'granted')
        new Notification(event.title || 'Tauris', { body: event.body })
      notify([event.title, event.body].join(' · '))
      return
    }
    if (event.sheet_id) {
      if (
        event.action === 'calculate_sheet' ||
        (event.actor === 'assistant' && event.action === 'create_sheet')
      ) {
        const { cacheSheet } = await import('./sheets/results')
        void cacheSheet(event.sheet_id).catch((e) => {
          if (!String(e).includes('Revision conflict')) fail(e)
        })
        if (event.action === 'calculate_sheet') return
        notify('ChatGPT created a sheet')
      }
      if (event.action === 'propose_sheet_edit') notify('New spreadsheet suggestion')
      if (page === 'Sheets' || page === 'Editor' || event.actor === 'assistant') version++
      return
    }
    if (event.actor === 'user' && event.action === 'save_document') return
    if (event.actor === 'assistant' || event.action === 'refresh') {
      version++
      await loadProjects()
      if (event.deadline_id && ['update_deadline', 'create_deadline'].includes(event.action)) {
        const d = await call<Deadline>('get_deadline', { id: event.deadline_id })
        if (deadline?.id === d.id) deadline = d
        notify('ChatGPT saved “' + d.title + '”', false, () => void undo(d))
      } else if (event.actor === 'assistant')
        notify(
          event.action === 'propose_document_edit'
            ? 'New suggestion from ChatGPT'
            : 'ChatGPT updated your workspace'
        )
    }
  }
  onMount(() => {
    const stop = watch((change) => void onChange(change).catch(fail))
    window.addEventListener('tauris-toast', showToast)
    const changedTheme = () => (systemDark = preference.matches)
    preference.addEventListener('change', changedTheme)
    const timer = setInterval(() => {
      today = dateKey(new Date())
    }, 30000)
    const close = async (action: string) => {
      try {
        await flush()
        await call(action)
      } catch (e) {
        fail(e)
      }
    }
    const events = native
      ? [
          listen('prepare-close', () => void close('hide_window')),
          listen('prepare-quit', () => void close('quit_app')),
          listen<string>('open-deadline', (e) => void open(e.payload))
        ]
      : []
    const hash = () => {
      const id = location.hash.split('deadline/')[1]
      if (id) void open(id)
      else void followSheetHash()
    }
    window.addEventListener('hashchange', hash)
    void init()
    return () => {
      clearInterval(timer)
      stop()
      window.removeEventListener('hashchange', hash)
      preference.removeEventListener('change', changedTheme)
      window.removeEventListener('tauris-toast', showToast)
      events.forEach((event) => void event.then((dispose) => dispose()))
    }
  })
</script>

<svelte:window onkeydown={shortcut} />
<svelte:head><title>{deadline?.title || visibleTitle} · Tauris</title></svelte:head>

<div class={['shell', { collapsed: collapsed || focus, mobile }]}>
  {#if mobile}<button class="veil" aria-label="Close menu" onclick={() => (mobile = false)}></button>{/if}
  <aside class="sidebar">
    <div class="brand">
      <img src={mark} width="30" height="30" alt="" />Tauris
      <button class="icon mobile-x" aria-label="Close navigation" onclick={() => (mobile = false)}>
        <X size={17} />
      </button>
    </div>
    <button class="search-btn" onclick={search}>
      <Search size={16} />Search <kbd>{navigator.platform.includes('Mac') ? '⌘ K' : 'Ctrl K'}</kbd>
    </button>
    <nav>
      {#each navigation as item}
        <button
          class={{ active: page === item.label || (page === 'Sheet' && item.label === 'Sheets') }}
          onclick={() => go(item.label as Page)}
        >
          <item.icon size={18} />{item.label}
        </button>
      {/each}
    </nav>
    <div class="project-label">
      Projects<button class="icon" title="New project" aria-label="New project" onclick={() => showProject()}>
        <Plus size={16} />
      </button>
    </div>
    <div class="projects">
      {#each projects as project}
        <div class={['project-nav', { active: page === 'Project' && selectedProject === project.name }]}>
          <button onclick={() => go('Project', project.name)}>
            <span class="project-dot project-tone" style:--project={project.color}></span><span class="clip">
              {project.name}
            </span>
          </button>
          <button
            class="icon project-edit"
            aria-label={'Edit ' + project.name}
            onclick={() => showProject(project)}
          >
            <PencilLine size={14} />
          </button>
        </div>
      {/each}
    </div>
    <nav class="bottom-nav">
      <button class={{ active: page === 'Archive' }} onclick={() => go('Archive')}>
        <Archive size={17} />Archive
      </button>
      <button class={{ active: page === 'Settings' }} onclick={() => go('Settings')}>
        <Settings2 size={18} />Settings
      </button>
    </nav>
    <div class="local"><HardDrive size={15} /> Stored locally <span class="led"></span></div>
  </aside>
  <main>
    {#if page !== 'Editor' && page !== 'Sheet'}
      <header class="topbar">
        <button
          class="icon desktop-toggle"
          title="Toggle navigation"
          aria-label="Toggle navigation"
          onclick={() => (collapsed = !collapsed)}
        >
          <PanelLeft size={18} />
        </button>
        <button class="icon mobile-toggle" aria-label="Open navigation" onclick={() => (mobile = true)}>
          <Menu size={20} />
        </button>
        <span class="divider"></span><span class="crumb">Workspace</span><ChevronRight
          class="crumb"
          size={14}
        /><span class="clip current">{visibleTitle}</span>
        <div class="spacer"></div>
        <button
          class="icon theme-switch"
          title={toggleLabel}
          aria-label={toggleLabel}
          disabled={!loaded || themeSaving}
          onclick={() => setTheme(dark ? 'light' : 'dark')}
        >
          {#if dark}<Sun size={18} />{:else}<Moon size={18} />{/if}
        </button>
        <button
          class="icon bell"
          aria-label="Reminders and activity"
          title="Reminders and activity"
          onclick={showActivity}
        >
          <Bell size={18} />
        </button>
        <button class="primary new" onclick={() => create()} title="New deadline (N)">
          <Plus size={16} />New<span class="long-label">deadline</span>
        </button>
      </header>
    {/if}
    <div class={['pane', { writing: page === 'Editor' || page === 'Sheet' }]} bind:this={panel}>
      {#if error}
        <div class="loader">
          <CircleAlert />{error}<button class="primary" onclick={() => location.reload()}>Retry</button>
        </div>
      {:else if !loaded}
        <div class="loader">Opening Tauris…</div>
      {:else if page === 'Today'}
        <Dashboard
          {today}
          {dark}
          {version}
          {open}
          {edit}
          {setStatus}
          {create}
          calendar={(day) => {
            selectedDate = day
            void go('Calendar')
          }}
          documents={() => go('Documents')}
          settings={() => go('Settings')}
          project={() => showProject()}
        />
      {:else if page === 'Calendar'}
        {#await import('./Calendar.svelte') then { default: Calendar }}
          <Calendar
            bind:date={selectedDate}
            {version}
            {projects}
            onopen={open}
            onnew={create}
            onedit={edit}
            onchanged={changed}
          />
        {/await}
      {:else if page === 'Editor' && deadline}
        {#await import('./Editor.svelte') then { default: Editor }}
          {#key deadline.id}
            <Editor
              bind:this={editor}
              onopen={open}
              {deadline}
              {version}
              {initialNote}
              onback={() => go(last)}
              onsheets={() => go('Sheets', undefined, deadline)}
              onopensheet={openSheet}
              {pendingFigure}
              onfigureinserted={() => (pendingFigure = undefined)}
              onedit={() => edit(deadline!)}
              onfocus={(value) => (focus = value)}
            />
          {/key}
        {/await}
      {:else if page === 'Sheets'}
        {#await import('./sheets/Library.svelte') then { default: SheetLibrary }}
          <SheetLibrary
            {version}
            linked={sheetDeadline}
            onall={() => go('Sheets')}
            onopen={openSheet}
            ondoc={open}
          />
        {/await}
      {:else if page === 'Sheet'}
        {#await import('./sheets/Workspace.svelte') then { default: SheetWorkspace }}
          {#key sheetId}
            <SheetWorkspace
              bind:this={sheetView}
              id={sheetId}
              onback={() => go('Sheets')}
              ondoc={open}
              onopen={openSheet}
              onsend={(doc, fig) => open(doc, undefined, fig)}
              {version}
              onmenu={() => {
                if (window.matchMedia('(max-width:850px)').matches) mobile = true
                else collapsed = !collapsed
              }}
              {dark}
              ontheme={() => setTheme(dark ? 'light' : 'dark')}
            />
          {/key}
        {/await}
      {:else if page === 'Research'}
        {#await import('./Research.svelte') then { default: Research }}
          <Research onopen={open} {version} />
        {/await}
      {:else if page === 'Settings'}
        {#await import('./Settings.svelte') then { default: Preferences }}
          <Preferences {version} activeTheme={theme ?? 'system'} {themeSaving} {setTheme} />
        {/await}
      {:else}
        {#key visibleTitle}
          <Library
            title={visibleTitle}
            project={page === 'Project' ? selectedProject : ''}
            archive={page === 'Archive'}
            {version}
            {today}
            {open}
            {edit}
            {setStatus}
            {create}
          />
        {/key}
      {/if}
    </div>
  </main>
</div>

{#if modal}
  {#await import('./DeadlineModal.svelte') then { default: DeadlineModal }}
    <DeadlineModal
      {...modal}
      {projects}
      project={page === 'Project' ? selectedProject : undefined}
      onsaved={saveDeadline}
      onclose={() => (modal = undefined)}
    />
  {/await}
{/if}
{#if popup === 'project'}
  <Dialog title={edited ? 'Edit project' : 'New project'} close={() => (popup = null)}>
    <form class="project-form" onsubmit={saveProject}>
      <label>
        Project name<input required maxlength="100" bind:value={projectName} placeholder="e.g. Economics" />
      </label>
      <span>Project color</span>
      <div class="colors">
        {#each colors as c}<button
            type="button"
            aria-label={'Select color ' + c}
            aria-pressed={c === color}
            class="project-tone"
            style:--project={c}
            onclick={() => (color = c)}
          >
            {#if c === color}<Check size={17} />{/if}
          </button>{/each}
      </div>
      {#if projectError}<p class="error">{projectError}</p>{/if}
      <div class="actions">
        <button type="button" class="secondary" onclick={() => (popup = null)}>Cancel</button><button
          class="primary"
        >
          {edited ? 'Save changes' : 'Create project'}
        </button>
      </div>
    </form>
  </Dialog>
{:else if popup === 'search'}
  <Dialog title="Search workspace" close={() => (popup = null)}>
    <form
      onsubmit={(e) => {
        e.preventDefault()
        if (hits[0] && !finding) void openHit(hits[0])
      }}
    >
      <input
        class="palette-query"
        type="search"
        placeholder="Search deadlines, drafts, sheets and research…"
        bind:value={query}
      />
    </form>
    <h3 class="eyebrow">{query ? 'Results' : 'Recent documents'}</h3>
    {#if !finding && hits.length === 0}<p class="muted">
        {query ? 'No matches found.' : 'Your latest drafts will appear here.'}
      </p>{/if}
    {#each hits as hit}
      <button class="result" onclick={() => openHit(hit)}>
        {#if hit.sheet_id}<SheetIcon size={17} />{:else}<Files size={17} />{/if}<span>
          <strong>{hit.title}</strong><small>{hit.snippet}</small>
        </span><small>
          {hit.kind}
        </small>
      </button>
    {/each}
  </Dialog>
{:else if popup === 'activity'}
  <Dialog title="Reminders & activity" close={() => (popup = null)}>
    <h3 class="eyebrow">Scheduled reminders</h3>
    {#each reminders as note}
      <button class="result" onclick={() => open(note.deadline_id)}>
        <Bell size={17} /><span>{note.title}<small>{new Date(note.at).toLocaleString()}</small></span><small>
          {note.status}
        </small>
      </button>
    {:else}<p class="muted">No reminders scheduled.</p>{/each}
    <h3 class="eyebrow">Recent changes</h3>
    {#each activity.slice(0, 30) as item}
      <button class="result" disabled={!item.deadline_id} onclick={() => open(item.deadline_id!)}>
        <span>
          {item.action.replaceAll('_', ' ')}<small>{new Date(item.created_at).toLocaleString()}</small>
        </span><small>{item.actor === 'user' ? 'You' : 'ChatGPT'}</small>
      </button>
    {:else}<p class="muted">No changes yet.</p>{/each}
  </Dialog>
{/if}
{#if toast}
  <div class={['toast', { failure: toast.error }]} role="status">
    {#if toast.error}<CircleAlert size={17} />{:else}<Check size={17} />{/if}<span>{toast.message}</span>
    {#if toast.undo}<button
        onclick={() => {
          const fn = toast?.undo
          toast = undefined
          fn?.()
        }}
      >
        <Undo2 size={15} />Undo
      </button>{/if}
    <button aria-label="Dismiss" onclick={() => (toast = undefined)}><X size={16} /></button>
  </div>
{/if}
