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
  import { type Kind, type Target, type Item, navigate } from './project'
  import { startSources, triggerSources, renderSourceImage } from './sources/tasks'
  import { Folder, Sparkles } from './icons'
  import mark from './mark.svg'
  import Dashboard from './Dashboard.svelte'
  import Library from './Library.svelte'
  import Dialog from './Dialog.svelte'

  const navigation = [
    { label: 'Today', icon: Sun },
    { label: 'Calendar', icon: CalendarDays },
    { label: 'Projects', icon: Folder },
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
    | 'Projects'
    | 'Editor'
    | 'Sheets'
    | 'Sheet'
  type Hit = {
    id?: string
    project_id?: string
    document_id?: string
    locator?: string
    block_id?: string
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
  let modal = $state<{ date: string; deadline?: Deadline; draft?: Deadline }>()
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

  let activeProject = $derived(projects.find((p) => p.id === selectedProject))
  let scoped = $state<string>()
  let target = $state<Target>()
  let targetTab = $state<string>()
  let previousTab: string | undefined
  let connect = $state<Target>()
  let issueId = $state<string>()
  let locator = $state<string>()
  let attention = $state<{ kind: string; id: string; title: string }>()
  let rename = $state<{ title: string; word_target: number }>()
  let returnToProject = $state(false)
  const visibleTitle = $derived(page === 'Project' ? activeProject?.name || 'Projects' : page)

  async function loadProjects() {
    const data = await call<{ projects: Project[]; focus: typeof attention }>('get_context')
    projects = data.projects
    attention = data.focus
  }
  async function init() {
    try {
      await Promise.all([loadProjects(), loadTheme()])
      loaded = true
      const path = native
        ? (await call('native_status').catch(() => null))?.initial_target
        : location.hash.slice(1)
      if (path) await followPath(path)
    } catch (e) {
      error = String(e)
    }
  }
  async function flush() {
    if (editor) await editor.flush()
    if (sheetView) await sheetView.flush()
  }
  function route(path: string) {
    if (!native) history.replaceState(null, '', location.pathname + (path ? '#' + path : ''))
  }
  async function go(next: Page, project?: string, link?: Deadline, id?: string) {
    try {
      await flush()
      if (next === 'Projects' || next === 'Project') {
        selectedProject = project ?? (next === 'Project' ? selectedProject : '')
        scoped = selectedProject || undefined
        if (project !== undefined || next === 'Projects') {
          target = undefined
          previousTab = undefined
        }
        targetTab = previousTab
        void loadProjects().catch(fail)
      }
      if (next === 'Sheets') {
        sheetDeadline = link
        if (!link) scoped = undefined
      }
      if (next === 'Sheet' && id) sheetId = id
      if (!['Sheet', 'Editor'].includes(next)) {
        issueId = undefined
        locator = undefined
      }
      if (!['Sheet', 'Editor', 'Project', 'Sheets'].includes(next)) scoped = undefined
      if (next !== 'Editor') deadline = undefined
      focus = false
      mobile = false
      popup = null
      connect = undefined
      page = next
      route(next === 'Project' ? 'project/' + selectedProject : next === 'Sheet' ? 'sheet/' + sheetId : '')
      if (panel) panel.scrollTop = 0
    } catch (e) {
      fail(e)
    }
  }

  async function followPath(path: string) {
    const result = /^(project|issue|document|deadline|sheet|source|note)\/(personal|[a-f0-9-]+)$/.exec(path)
    if (!result) return
    const [, kind, id] = result
    if (kind === 'deadline') return open(id)
    if (kind === 'project') return go('Project', id)
    await visit({ kind: kind as Kind, id })
  }
  async function visit(to: Target) {
    try {
      await flush()
      const { kind, id, projectId, locator: where } = to
      connect = undefined
      popup = null
      if (kind === 'issue') {
        const issue = await call<{ kind: 'document' | 'sheet'; file_id: string }>('get_issue_context', { id })
        if (issue.kind === 'sheet') return await openSheet(issue.file_id, undefined, id, projectId)
        return await open(issue.file_id, undefined, undefined, undefined, id, projectId)
      }
      if (kind === 'document') return await open(id, undefined, undefined, where, undefined, projectId)
      if (kind === 'deadline') return edit(await call<Deadline>('get_deadline', { id }))
      if (kind === 'sheet') return await openSheet(id, where, undefined, projectId)
      const { item, projects: members } = await call<{ item: Item; projects: Project[] }>('get_connections', {
        kind,
        id
      })
      const chosen = members.find((p) => p.id === projectId)?.id || item.project_id || members[0]?.id
      if (!chosen) throw Error('Add this item to a project to view it.')
      await go('Project', chosen)
      if (page === 'Project') {
        targetTab = previousTab = 'library'
        target = { ...to, projectId: chosen }
        route(kind + '/' + id)
      }
    } catch (e) {
      fail(e)
    }
  }
  async function openSheet(id: string, where?: string, issue?: string, scope?: string) {
    try {
      await flush()
      returnToProject = page === 'Project' || (page === 'Sheet' && returnToProject)
      scoped = scope || scoped
      issueId = issue
      locator = where
      await go('Sheet', undefined, undefined, id)
      if (issue) route('issue/' + issue)
    } catch (e) {
      fail(e)
    }
  }
  function openHit(hit: Hit) {
    if (hit.kind === 'project' && hit.id) return go('Project', hit.id)
    if (hit.sheet_id) return openSheet(hit.sheet_id)
    if (hit.note_id) return visit({ kind: 'note', id: hit.note_id, projectId: hit.project_id })
    if (hit.id && ['source', 'issue'].includes(hit.kind))
      return visit({ kind: hit.kind as Kind, id: hit.id, locator: hit.locator })
    return open(hit.document_id || hit.deadline_id, undefined, undefined, hit.block_id)
  }
  async function open(
    id: string,
    noteId?: string,
    figure?: Figure,
    where?: string,
    issue?: string,
    scope?: string
  ) {
    try {
      await flush()
      const info = await call<{
        id: string
        title: string
        project_id?: string
        deadline_id?: string
        word_target: number
        word_count: number
        revision: number
        updated_at: string
      }>('get_document', { document_id: id })
      const home = projects.find((p) => p.id === info.project_id)
      const d: Deadline = info.deadline_id
        ? await call<Deadline>('get_deadline', { id: info.deadline_id })
        : {
            ...info,
            document_id: id,
            description: '',
            project: home?.name || '',
            color: home?.color || colors[0],
            due_local: '',
            due_utc: null,
            timezone: 'UTC',
            reminders: [],
            priority: 'normal',
            status: 'open'
          }
      if (page !== 'Editor') last = page
      deadline = d
      scoped = scope || (page === 'Project' ? selectedProject : info.project_id) || undefined
      initialNote = noteId
      pendingFigure = figure
      issueId = issue
      locator = where
      await go('Editor')
      if (d.status === 'open' && d.due_local) localStorage.setItem('last-open', d.id)
      route(issue ? 'issue/' + issue : (info.deadline_id ? 'deadline/' : 'document/') + id)
    } catch (e) {
      fail(e)
    }
  }
  async function updateDocument(e: SubmitEvent) {
    e.preventDefault()
    if (!deadline || !rename) return
    try {
      await flush()
      await call('update_document_info', {
        id: deadline.id,
        ...rename,
        original_title: deadline.title,
        original_target: deadline.word_target
      })
      deadline = { ...deadline, ...rename, title: rename.title.trim() }
      rename = undefined
      version++
    } catch (e) {
      fail(e)
    }
  }
  function create(date = page === 'Calendar' ? selectedDate : today) {
    mobile = false
    modal = { date }
  }
  async function scheduleDraft() {
    if (!deadline || deadline.due_local) return
    try {
      await flush()
      rename = undefined
      modal = { date: today, draft: deadline }
    } catch (e) {
      fail(e)
    }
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
    const scheduled = modal?.draft
    modal = undefined
    if (scheduled) {
      if (deadline?.id === scheduled.id) {
        deadline = d
        route('deadline/' + d.id)
      }
      version++
      notify('Deadline added to document')
      return
    }
    changed(before, d)
    if (!before && (page === 'Today' || page === 'Project')) void open(d.id)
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
      if (!edited && (page === 'Projects' || page === 'Project')) await go('Project', project.id)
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
    if (event.action === 'render_source_image' && event.id) {
      await renderSourceImage({ id: event.id, page: event.page || 1, image: event.image })
      return
    }
    if (['import_source', 'finish_source_upload', 'refresh'].includes(event.action)) triggerSources()
    if (event.action === 'set_focus') {
      await loadProjects()
      return
    }
    if (event.action.endsWith('_issue')) {
      version++
      if (event.actor === 'assistant')
        notify(event.action === 'reply_to_issue' ? 'ChatGPT replied to an issue' : 'ChatGPT added an issue')
      if (attention) await loadProjects()
      return
    }
    if (
      event.actor === 'user' &&
      [
        'create_source',
        'save_research_note',
        'finish_source_upload',
        'index_source',
        'link_items',
        'unlink_items',
        'add_project_item',
        'remove_project_item',
        'update_document_info',
        'create_document'
      ].includes(event.action)
    ) {
      version++
      if (page === 'Projects') await loadProjects()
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
      if (
        page === 'Sheets' ||
        page === 'Project' ||
        page === 'Projects' ||
        page === 'Editor' ||
        event.actor === 'assistant'
      )
        version++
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
    const stopSources = startSources()
    const onNavigate = (e: Event) => void visit((e as CustomEvent<Target>).detail)
    const onConnect = (e: Event) => {
      connect = (e as CustomEvent<Target>).detail
    }
    window.addEventListener('tauris-navigate', onNavigate)
    window.addEventListener('tauris-connect', onConnect)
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
          listen<string>('open-item', (e) => void followPath(e.payload))
        ]
      : []
    const hash = () => void followPath(location.hash.slice(1))
    window.addEventListener('hashchange', hash)
    void init()
    return () => {
      clearInterval(timer)
      stop()
      stopSources()
      window.removeEventListener('tauris-navigate', onNavigate)
      window.removeEventListener('tauris-connect', onConnect)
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
      Quick access<button
        class="icon"
        title="New project"
        aria-label="New project"
        onclick={() => showProject()}
      >
        <Plus size={16} />
      </button>
    </div>
    <div class="projects">
      {#each projects as project}
        <div class={['project-nav', { active: page === 'Project' && selectedProject === project.id }]}>
          <button onclick={() => go('Project', project.id)}>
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
    {#if attention}
      <div class="chat-focus">
        <button
          class="clip"
          title={attention.title}
          onclick={() =>
            attention?.kind === 'project'
              ? go('Project', attention.id)
              : attention && navigate(attention.kind, attention.id)}
        >
          <Sparkles size={15} /><span class="clip"><small>ChatGPT focus</small>{attention.title}</span>
        </button>
        <button
          class="icon"
          aria-label="Clear ChatGPT focus"
          onclick={() => call('set_focus').then(loadProjects).catch(fail)}
        >
          <X size={14} />
        </button>
      </div>
    {/if}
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
      {:else if page === 'Project' || page === 'Projects'}
        {#await import('./projects/Projects.svelte') then { default: Projects }}
          <Projects
            {projects}
            {version}
            projectId={page === 'Project' ? selectedProject : ''}
            onproject={(id) => go(id ? 'Project' : 'Projects', id)}
            oncreate={() => showProject()}
            onedit={showProject}
            ondeadline={() => create()}
            onstatus={setStatus}
            {target}
            {targetTab}
            ontab={(tab) => (previousTab = tab)}
          />
        {/await}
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
              {issueId}
              {locator}
              projectId={scoped}
              onback={() => go(last)}
              onsheets={() => go('Sheets', undefined, deadline)}
              onopensheet={openSheet}
              {pendingFigure}
              onfigureinserted={() => (pendingFigure = undefined)}
              onedit={() => {
                if (deadline?.due_local) edit(deadline)
                else if (deadline) rename = { title: deadline.title, word_target: deadline.word_target }
              }}
              onfocus={(value) => (focus = value)}
            />
          {/key}
        {/await}
      {:else if page === 'Sheets'}
        {#await import('./sheets/Library.svelte') then { default: SheetLibrary }}
          <SheetLibrary
            {version}
            linked={sheetDeadline}
            projectId={sheetDeadline ? scoped : undefined}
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
              {issueId}
              {locator}
              projectId={scoped}
              onback={() => (returnToProject ? go('Project') : go('Sheets'))}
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
          <Research onopen={(id, block) => open(id, undefined, undefined, block)} {version} />
        {/await}
      {:else if page === 'Settings'}
        {#await import('./Settings.svelte') then { default: Preferences }}
          <Preferences {version} activeTheme={theme ?? 'system'} {themeSaving} {setTheme} />
        {/await}
      {:else}
        {#key visibleTitle}
          <Library
            title={visibleTitle}
            project={''}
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

{#if connect}
  {#await import('./projects/Connections.svelte') then { default: Connections }}
    <Connections {...connect} {version} close={() => (connect = undefined)} />
  {/await}
{/if}
{#if rename}
  <Dialog title="Edit document" close={() => (rename = undefined)}>
    <form class="project-form" onsubmit={updateDocument}>
      <label>Document title<input bind:value={rename.title} required maxlength="500" /></label>
      <label>Word goal<input type="number" bind:value={rename.word_target} required min="0" /></label>
      {#if deadline && rename.title === deadline.title && rename.word_target === deadline.word_target}
        <button type="button" class="secondary" onclick={scheduleDraft}>Add deadline to this document</button>
      {/if}
      <div class="actions">
        <button type="button" class="secondary" onclick={() => (rename = undefined)}>Cancel</button><button
          class="primary"
        >
          Save changes
        </button>
      </div>
    </form>
  </Dialog>
{/if}
{#if modal}
  {#await import('./DeadlineModal.svelte') then { default: DeadlineModal }}
    <DeadlineModal
      {...modal}
      {projects}
      project={page === 'Project' ? activeProject?.name : undefined}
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
        placeholder="Search projects, documents, sheets and sources…"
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
