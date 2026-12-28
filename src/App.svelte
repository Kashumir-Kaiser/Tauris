<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { listen } from '@tauri-apps/api/event'
  import { Sun, Moon, Plus, ChevronRight, Bell, X, Check, CircleAlert, Undo2, Menu } from './icons'
  import {
    call,
    decodeAnchor,
    encodeAnchor,
    lockWorkspace,
    dateKey,
    fail,
    native,
    notify,
    watch,
    type Change,
    type Deadline,
    type Project,
    type Settings,
    type Theme,
    type Toast
  } from './api'
  import type { Figure } from './sheets/figure'
  import { capturePending, flushEmbedded, listCheckpoints, type Checkpoint } from './checkpoints'
  import Sidebar from './Sidebar.svelte'
  import { readSidebar, saveSidebar } from './sidebar'
  import { lastOpen, type Bootstrap, type TodayData } from './startup'
  import type { Hit } from './WorkspaceSearch.svelte'
  import { type Kind, type Target, type Item, navigate } from './project'
  import { startSources, triggerSources, renderSourceImage } from './sources/tasks'
  import Dashboard from './Dashboard.svelte'
  import Dialog from './Dialog.svelte'
  import CloudReviews from './CloudReviews.svelte'
  import { entityVersion } from './entities/changes'

  type Page =
    | 'Today'
    | 'Calendar'
    | 'Documents'
    | 'Research'
    | 'Entities'
    | 'Archive'
    | 'Settings'
    | 'Project'
    | 'Projects'
    | 'Editor'
    | 'Sheets'
    | 'Sheet'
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
  type Followup = {
    title: string
    description?: string
    projectId?: string
    sourceId?: string
    noteId?: string
    locator?: string
  }
  let modal = $state<{ date: string; deadline?: Deadline; draft?: Deadline; followup?: Followup }>()
  let entityId = $state('')
  let reopened = $state(0)
  let emergency = $state(false),
    stale = $state(false),
    captured = $state(false)
  let drafts = $state.raw<Checkpoint[]>([]),
    reviewing = $state(false)
  let stopSources = () => {}
  let popup = $state<'search' | 'activity' | 'project' | null>(null)
  let theme = $state<Theme>()
  let themeSaving = $state(false)
  let themeRequest = 0
  let reviewRefresh = $state(0)
  let version = $state(0),
    error = $state(''),
    loaded = $state(false)
  const sidebar = $state(readSidebar())
  const shortcutKey = 'tauris-deadline-shortcut'
  let deadlineShortcut = $state(true)
  let main = $state<HTMLElement>()
  onMount(() => {
    try {
      deadlineShortcut = localStorage.getItem(shortcutKey) !== 'off'
    } catch {
      // This window can still change shortcuts without browser storage.
    }
    const syncShortcut = (e: StorageEvent) => {
      if (e.key === shortcutKey || e.key === null) deadlineShortcut = e.newValue !== 'off'
    }
    window.addEventListener('storage', syncShortcut)
    return () => window.removeEventListener('storage', syncShortcut)
  })
  function toggleDeadlineShortcut() {
    deadlineShortcut = !deadlineShortcut
    try {
      localStorage.setItem(shortcutKey, deadlineShortcut ? 'on' : 'off')
    } catch {
      notify('Shortcut changed for this window only. Browser storage is unavailable.')
    }
  }
  let initialToday = $state.raw<TodayData | null>(null)
  let focus = $state(false),
    mobile = $state(false)
  let toast = $state<Toast>(),
    toastTimeout: number
  let activity = $state<Activity[]>([]),
    reminders = $state<Alarm[]>([])
  const colors = ['#167768', '#6b8f36', '#d08a36', '#c95e4c', '#be6392', '#9070ba', '#537ac4', '#4796a0']
  let edited = $state<Project>(),
    projectName = $state(''),
    color = $state(colors[0]),
    projectError = $state('')
  let panel = $state<HTMLElement>()
  let researchNote = $state<string>()

  const preference = window.matchMedia('(prefers-color-scheme:dark)')
  let systemDark = $state(preference.matches)
  const dark = $derived(theme === 'system' ? systemDark : theme === 'dark')
  const toggleLabel = $derived(dark ? 'Switch to light mode' : 'Switch to dark mode')
  $effect(() => {
    if (!theme) return
    const root = document.documentElement
    const mode = dark ? 'dark' : 'light'
    if (root.dataset.theme !== mode) root.dataset.theme = mode
    const chrome = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')
    // Match --bg without forcing style resolution during the initial render.
    if (chrome) chrome.content = dark ? '#151918' : '#fcfcfa'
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

  function toggleSidebar() {
    sidebar.collapsed = !sidebar.collapsed
    saveSidebar(sidebar)
  }
  function togglePin(id: string) {
    sidebar.pinned = sidebar.pinned.includes(id)
      ? sidebar.pinned.filter((p) => p !== id)
      : [...sidebar.pinned, id]
    saveSidebar(sidebar)
  }
  function remember(id: string) {
    if (!id || sidebar.recent[0] === id) return
    sidebar.recent = [id, ...sidebar.recent.filter((p) => p !== id)].slice(0, 100)
    saveSidebar(sidebar)
  }
  function showFocus() {
    if (!attention) return
    if (attention.kind === 'project') void go('Project', attention.id)
    else navigate(attention.kind, attention.id)
  }
  function updateShell(data: Bootstrap) {
    projects = data.projects
    attention = data.focus ?? undefined
  }
  let projectRequest = 0
  async function loadProjects(counts = page === 'Projects') {
    const request = ++projectRequest
    const data = await call<Bootstrap>('get_bootstrap', { counts })
    if (request === projectRequest) updateShell(data)
  }
  async function init() {
    try {
      const path = native ? await call<string | null>('initial_target') : location.hash.slice(1)
      const data = await call<Bootstrap>('get_bootstrap', path ? {} : { today, resume: lastOpen() })
      if (data.recovery_only) {
        emergency = true
        return
      }
      updateShell(data)
      theme = data.theme ?? 'system'
      initialToday = data.today
      if (path) await followPath(path)
      loaded = true
      stopSources = startSources()
      void listCheckpoints().then((items) => {
        drafts = items
        reviewing = items.length > 0
      })
    } catch (e) {
      error = String(e)
    } finally {
      await tick()
      if (native) void call('show_when_ready').catch(fail)
    }
  }
  async function flush() {
    await flushEmbedded()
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
        if (next === 'Project') remember(selectedProject)
        if (next === 'Projects') void loadProjects(true).catch(fail)
      }
      if (next === 'Sheets') {
        sheetDeadline = link
        if (!link) scoped = undefined
      }
      if (next === 'Sheet' && id) sheetId = id
      if (next === 'Entities') entityId = id ?? ''
      if (next === 'Research') researchNote = id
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
      if (next !== 'Today') initialToday = null
      page = next
      route(
        next === 'Project'
          ? 'project/' + selectedProject
          : next === 'Sheet'
            ? 'sheet/' + sheetId
            : next === 'Entities' && entityId
              ? 'entity/' + entityId
              : ''
      )
      if (panel) panel.scrollTop = 0
    } catch (e) {
      fail(e)
    }
  }

  async function followPath(path: string) {
    const result =
      /^(project|issue|document|deadline|sheet|source|note|entity)\/(personal|[a-f0-9-]+)(?:\?([^#]+))?$/.exec(
        path
      )
    if (!result) return
    const [, kind, id, query] = result
    const anchor = decodeAnchor(query)
    if (query && (kind !== 'source' || !anchor)) return
    if (kind === 'deadline') return open(id)
    if (kind === 'project') return go('Project', id)
    await visit({ kind: kind as Kind, id, locator: anchor ? encodeAnchor(anchor) : undefined })
  }
  async function visit(to: Target | { kind: 'project'; id: string; locator?: string; projectId?: string }) {
    try {
      await flush()
      const { kind, id, projectId, locator: where } = to
      connect = undefined
      popup = null
      if (to.kind === 'project') return go('Project', id)
      if (kind === 'entity') return go('Entities', undefined, undefined, id)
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
      if (!chosen && kind === 'note') {
        await go('Research', undefined, undefined, id)
        route('note/' + id)
        return
      }
      if (!chosen) throw Error('Add this item to a project to view it.')
      await go('Project', chosen)
      if (page === 'Project') {
        targetTab = previousTab = 'library'
        target = { ...to, projectId: chosen }
        const anchor = kind === 'source' && decodeAnchor(where)
        route(kind + '/' + id + (anchor ? '?' + encodeAnchor(anchor) : ''))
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
    if (hit.sheet_id) return openSheet(hit.sheet_id, hit.locator)
    if (hit.note_id) return visit({ kind: 'note', id: hit.note_id, projectId: hit.project_id })
    if (hit.kind === 'source' && hit.id && hit.page)
      return visit({
        kind: 'source',
        id: hit.id,
        locator: encodeAnchor({ page: hit.page }),
        projectId: hit.project_id
      })
    if (hit.id && ['source', 'issue', 'entity'].includes(hit.kind))
      return visit({ kind: hit.kind as Kind, id: hit.id, locator: hit.locator })
    if (hit.id && (hit.kind === 'sheet' || hit.kind === 'note'))
      return visit({ kind: hit.kind, id: hit.id, projectId: hit.project_id })
    const draft = hit.document_id || hit.deadline_id || hit.id
    if (draft) return open(draft, undefined, undefined, hit.block_id)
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
      if (d.status === 'open' && d.due_local) {
        try {
          localStorage.setItem('last-open', d.id)
        } catch {
          /* Optional resume shortcut. */
        }
      }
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
    const followup = modal?.followup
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
    if (followup) {
      void linkFollowup(d, followup)
      return
    }
    if (!before && (page === 'Today' || page === 'Project')) void open(d.id)
  }
  async function linkFollowup(d: Deadline, detail: Followup) {
    try {
      const base = { from_kind: 'deadline', from_id: d.id, label: 'Follow-up' }
      if (detail.sourceId)
        await call('link_items', {
          ...base,
          to_kind: 'source',
          to_id: detail.sourceId,
          locator: detail.locator
        })
      if (detail.noteId) await call('link_items', { ...base, to_kind: 'note', to_id: detail.noteId })
      if (detail.sourceId || detail.noteId) notify('Deadline connected to your research')
      version++
    } catch (e) {
      notify('Deadline saved. Could not connect all references. ' + String(e), true)
    }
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
      if (!edited) remember(project.id)
      if (!edited && (page === 'Projects' || page === 'Project')) await go('Project', project.id)
      // Use the committed reply immediately, including when the event stream
      // is reconnecting. A concurrent refresh can still supply updated counts.
      const row = projects.find((p) => p.id === project.id)
      if (row) Object.assign(row, project)
      else projects.push(project)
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
    popup = 'search'
  }
  function shortcut(e: KeyboardEvent) {
    if (!loaded || stale || emergency || e.isComposing) return
    if (e.defaultPrevented || document.querySelector('dialog[open]')) return
    if ((e.metaKey || e.ctrlKey) && e.key === '\\' && !focus && matchMedia('(min-width:851px)').matches) {
      e.preventDefault()
      toggleSidebar()
      return
    }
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
    if (deadlineShortcut && page !== 'Sheet' && e.key.toLowerCase() === 'n') {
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
    if (emergency || stale) return
    if (event.action === 'restore_backup' || event.action === 'restore_point') {
      lockWorkspace()
      return
    }
    // The initial stream connection overlaps the bootstrap request. Reconnects
    // after mounting still refresh the active workspace.
    if (event.action === 'refresh' && !loaded) return
    if (loaded && (event.action === 'cloud_review_requested' || event.action === 'refresh')) {
      reviewRefresh++
      if (event.action === 'cloud_review_requested') return
    }
    if (
      (event.action === 'set_preferences' && (!native || event.actor === 'assistant')) ||
      (!native && event.action === 'refresh')
    ) {
      await loadTheme()
    }
    if (event.action === 'backup_changed') {
      if (page === 'Settings') version++
      return
    }
    if (['trash_entity', 'restore_entity', 'purge_entity', 'refresh'].includes(event.action)) {
      entityVersion.update((n) => n + 1)
      if (event.action === 'trash_entity' && connect?.kind === 'entity' && connect.id === event.id)
        connect = undefined
      if (
        event.action !== 'refresh' &&
        (event.action === 'restore_entity' || attention?.kind === 'entity' || page === 'Projects')
      ) {
        void loadProjects().catch(fail)
      }
    }
    if (
      event.action.includes('entity') ||
      event.action === 'reindex_entities' ||
      event.action.includes('mention') ||
      event.action === 'restore_item'
    ) {
      version++
      return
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
    if (['import_source', 'finish_source_upload', 'refresh'].includes(event.action))
      triggerSources(event.action === 'refresh')
    if (event.action === 'set_focus' || event.action === 'save_project') {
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
    if (['bulk_add_project_items', 'bulk_link_items', 'save_position'].includes(event.action)) {
      // One invalidation per committed map batch, including remote placements.
      version++
      if (page === 'Projects' && event.action === 'bulk_add_project_items') await loadProjects()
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
    function workspaceChanged() {
      stale = true
      mobile = false
      stopSources()
      void capturePending().then(() => {
        captured = true
      })
    }
    function followup(e: Event) {
      const detail = (e as CustomEvent<Followup>).detail
      modal = { date: today, followup: detail }
    }
    window.addEventListener('tauris-workspace-changed', workspaceChanged)
    window.addEventListener('tauris-deadline', followup)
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
    // Wake once at local midnight, and resync after sleep or a tray restore.
    let midnight: number
    function updateDate() {
      clearTimeout(midnight)
      if (document.hidden) return
      const now = new Date()
      today = dateKey(now)
      midnight = window.setTimeout(
        updateDate,
        new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime()
      )
    }
    document.addEventListener('visibilitychange', updateDate)
    window.addEventListener('focus', updateDate)
    updateDate()
    const close = async (action: string) => {
      try {
        if (stale) await capturePending()
        else await flush()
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
      clearTimeout(midnight)
      document.removeEventListener('visibilitychange', updateDate)
      window.removeEventListener('focus', updateDate)
      stop()
      stopSources()
      window.removeEventListener('tauris-deadline', followup)
      window.removeEventListener('tauris-workspace-changed', workspaceChanged)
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
<svelte:head>
  <title>{emergency ? 'Recovery' : page === 'Editor' ? 'Document' : page} · Tauris</title>
</svelte:head>

{#if emergency}
  {#await import('./Emergency.svelte') then { default: Emergency }}
    <Emergency />
  {/await}
{:else}
  <div
    class={['shell', { collapsed: sidebar.collapsed, focused: focus, mobile }]}
    inert={(!loaded && !error) || stale}
  >
    {#if !mobile}
      <button class="primary skip-main" onclick={() => main?.focus()}>Skip to main content</button>
    {/if}
    <Sidebar
      {page}
      {projects}
      {selectedProject}
      {attention}
      {go}
      {search}
      {showProject}
      preferences={sidebar}
      ready={loaded}
      bind:mobile
      toggle={toggleSidebar}
      openFocus={showFocus}
      clearFocus={() =>
        call('set_focus')
          .then(() => loadProjects())
          .catch(fail)}
    />
    <main bind:this={main} tabindex="-1" inert={mobile}>
      {#if page !== 'Editor' && page !== 'Sheet'}
        <header class="topbar">
          <button class="icon mobile-toggle" aria-label="Open navigation" onclick={() => (mobile = true)}>
            <Menu size={20} />
          </button>
          {#if page === 'Project'}
            <button class="crumb" onclick={() => go('Projects')}>Projects</button>
            <ChevronRight class="crumb" size={14} />
          {:else}
            <span class="crumb">Workspace</span><ChevronRight class="crumb" size={14} />
          {/if}
          <span class="clip current">{visibleTitle}</span>
          <div class="spacer"></div>
          {#if drafts.length}
            <button class="secondary" onclick={() => (reviewing = true)}>Recover ({drafts.length})</button>
          {/if}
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
          <button
            class="primary new"
            onclick={() => create()}
            aria-label="New deadline"
            aria-keyshortcuts={deadlineShortcut ? 'N' : undefined}
            title={deadlineShortcut ? 'New deadline (N)' : 'New deadline'}
          >
            <Plus size={16} />New{' '}<span class="long-label">deadline</span>
          </button>
        </header>
      {/if}
      {#if loaded && !stale}
        <CloudReviews
          refresh={reviewRefresh}
          {flush}
          applied={({ request }) => {
            version++
            if (
              (editor && (request.document_id === deadline?.id || request.id === deadline?.id)) ||
              (request.id === sheetId && sheetView)
            )
              reopened++
            void loadProjects().catch(fail)
          }}
        />
      {/if}
      <div class={['pane', { writing: page === 'Editor' || page === 'Sheet' }]} bind:this={panel}>
        {#if error}
          <div class="loader">
            <CircleAlert />{error}<button class="primary" onclick={() => location.reload()}>Retry</button>
          </div>
        {:else if !loaded}
          <div class="loader" role="status">Opening Tauris…</div>
        {:else if page === 'Today'}
          <Dashboard
            initial={initialToday}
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
              pinned={sidebar.pinned}
              onpin={togglePin}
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
            {#key deadline.id + ':' + reopened}
              <Editor
                bind:this={editor}
                onmenu={() => (mobile = true)}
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
            {#key sheetId + ':' + reopened}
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
                onmenu={() => (mobile = true)}
                {dark}
                ontheme={() => setTheme(dark ? 'light' : 'dark')}
              />
            {/key}
          {/await}
        {:else if page === 'Research'}
          {#await import('./Research.svelte') then { default: Research }}
            <Research
              {projects}
              initialNote={researchNote}
              onopen={(id, block) => open(id, undefined, undefined, block)}
              {version}
            />
          {/await}
        {:else if page === 'Entities'}
          {#await import('./entities/Entities.svelte') then { default: Entities }}
            <Entities id={entityId || undefined} {version} {projects} onchanged={() => version++} />
          {/await}
        {:else if page === 'Settings'}
          {#await import('./Settings.svelte') then { default: Preferences }}
            <Preferences
              {version}
              activeTheme={theme ?? 'system'}
              {themeSaving}
              {setTheme}
              {deadlineShortcut}
              {toggleDeadlineShortcut}
            />
          {/await}
        {:else}
          {#await import('./Library.svelte') then { default: Library }}
            {#key visibleTitle}
              <Library
                {projects}
                title={visibleTitle}
                project={''}
                archive={page === 'Archive'}
                onchanged={() => version++}
                {version}
                {today}
                {open}
                {edit}
                {setStatus}
                {create}
              />
            {/key}
          {/await}
        {/if}
      </div>
    </main>
  </div>
{/if}
{#if stale}
  <Dialog
    title="Workspace restored"
    close={() => {
      if (captured) location.reload()
    }}
  >
    <p>Another window restored the workspace. Reload to review local drafts before continuing.</p>
    <button class="primary" disabled={!captured} onclick={() => location.reload()}>Reload Tauris</button>
  </Dialog>
{:else if reviewing && drafts.length}
  {#await import('./DraftRecovery.svelte') then { default: Recovery }}
    <Recovery
      {drafts}
      {flush}
      close={() => (reviewing = false)}
      resolved={(resolved, applied) => {
        drafts = drafts.filter((item) => item.key !== resolved.key)
        if (
          applied &&
          ((page === 'Sheet' && sheetId === resolved.id) ||
            (page === 'Editor' && deadline?.id === resolved.id))
        )
          reopened++
        if (!drafts.length) reviewing = false
        version++
      }}
    />
  {/await}
{/if}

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
      project={projects.find((p) => p.id === modal?.followup?.projectId)?.name ??
        (page === 'Project' ? activeProject?.name : undefined)}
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
  {#await import('./WorkspaceSearch.svelte') then { default: WorkspaceSearch }}
    <WorkspaceSearch close={() => (popup = null)} {openHit} />
  {/await}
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
