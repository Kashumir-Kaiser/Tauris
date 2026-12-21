<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { createCheckpoint } from './checkpoints'
  import { entitySuggestions } from './editor/entitySuggestions'
  import { Editor } from '@tiptap/core'
  import {
    ArrowLeft,
    CalendarDays,
    CheckCheck,
    ChevronDown,
    Download,
    FileText,
    History,
    ListTree,
    Maximize2,
    Minimize2,
    NotebookText,
    Printer,
    Sparkles,
    X,
    BookOpen,
    PanelLeft,
    PenLine
  } from './icons'
  import Sheet from '@lucide/svelte/icons/sheet'
  import FileType from '@lucide/svelte/icons/file-type'
  import FileCode from '@lucide/svelte/icons/file-code'
  import FileSpreadsheet from '@lucide/svelte/icons/file-spreadsheet'
  import FileDown from '@lucide/svelte/icons/file-down'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import type { Format } from './editor/exports'
  import { call, notify, type Deadline } from './api'
  import { type Draft, type Suggestion, extensions, snapshot } from './editor/document'
  import { type Note, type Trail, exportTrail, bibliography, download, label, fail } from './editor/research'
  import NoteDialog from './editor/NoteDialog.svelte'
  import NoteList from './editor/NoteList.svelte'
  import Review from './editor/Review.svelte'
  import More from './editor/More.svelte'
  import type { Action } from './editor/actions'
  import Toolbar from './editor/Toolbar.svelte'
  import Insert from './editor/Insert.svelte'
  import type { Figure } from './sheets/figure'
  import type { Sheet as Spreadsheet, SheetMeta } from './sheets/model'
  import { findFigure, insertFigure, sameSnapshot } from './editor/figure'
  import { figureTrail } from './editor/figure-media'
  import FigureDialog from './editor/FigureDialog.svelte'
  import { connections, navigate } from './project'
  import { highlight, selectionSegments } from './issues/anchors'
  import type { Issue, Reference } from './issues/model'
  import IssuePanel from './issues/IssuePanel.svelte'
  import LinkPicker from './issues/LinkPicker.svelte'
  import { MessageSquareText } from './icons'
  import './editor/editor.css'

  let {
    deadline,
    embedded = false,
    onready,
    issueId,
    projectId,
    locator,
    onedit,
    onmenu,
    onsheets,
    onopensheet,
    pendingFigure,
    onfigureinserted,
    onback,
    version,
    initialNote,
    onfocus,
    onopen
  }: {
    deadline: Deadline
    embedded?: boolean
    onready?: () => void
    issueId?: string
    projectId?: string
    locator?: string
    onedit: () => void
    onmenu: () => void
    onopensheet: (id: string) => void
    pendingFigure?: Figure
    onfigureinserted?: () => void
    onsheets: () => void
    onback: () => void
    version: number
    initialNote?: string
    onfocus?: (v: boolean) => void
    onopen?: (id: string) => void
  } = $props()
  type Menu = 'link' | 'block' | 'cite'
  type Panel = 'notes' | 'suggestions' | 'history' | 'issues'
  const deadline_id = untrack(() => deadline.id)
  const checkpoint = untrack(() => createCheckpoint('document', deadline.id, deadline.title))
  let entities: ReturnType<typeof entitySuggestions> | undefined
  const cursorKey = 'tauris-cursor-' + deadline_id
  let container: HTMLDivElement
  let paper: HTMLDivElement
  let pane: HTMLDivElement
  let editor = $state.raw<Editor>()
  let stateVersion = $state(0)
  let issuePanel = $state<IssuePanel>()
  let issueRows = $state.raw<Issue[]>([])
  let issueActive = $state<string>()
  let linkPicker = $state(false)
  let showOutline = $state(false)
  let panel = $state<Panel | null>(null)
  let focusMode = $state(false)
  let menu = $state<Menu>()
  let evidence = $state.raw<Note>()
  let suggestions = $state.raw<Suggestion[]>([])
  let headings = $state.raw<{ id: string; level: number; text: string }[]>([])
  let citationCount = $state(0)
  let revision = $state(0)
  let words = $state(0)
  let loadError = $state('')
  let saveError = $state('')
  let showFigure = $state(false)
  let linked = $state(false)
  let sheets = $state.raw<SheetMeta[]>()
  let saving = $state(false)
  let dirty = $state(false)
  let busy = $state(false)
  let exporting = $state(false)
  let preparing = $state(false)
  let exportButton: HTMLButtonElement
  let exportList = $state<HTMLDivElement>()
  const formats = [
    { kind: 'pdf', name: 'PDF', icon: FileDown },
    { kind: 'docx', name: 'Word document', icon: FileType },
    { kind: 'txt', name: 'Plain text', icon: FileText },
    { kind: 'html', name: 'Web page', icon: FileCode },
    { kind: 'csv', name: 'CSV', icon: FileSpreadsheet },
    { kind: 'md', name: 'Markdown', icon: FileText },
    { kind: 'trail', name: 'Research trail', icon: BookOpen },
    { kind: 'print', name: 'Print…', icon: Printer }
  ] as const
  let printing = $state.raw<Note[]>([])
  let disposed = false
  let saveTask: Promise<void> | undefined
  let debounce: ReturnType<typeof setTimeout> | undefined
  let maxWait: ReturnType<typeof setTimeout> | undefined
  let baseline: ReturnType<typeof snapshot>['nodes'] = new Map()
  let refetch = $state(0)

  let due = $derived(
    !deadline.due_local
      ? ''
      : new Date(deadline.due_local.slice(0, 10) + 'T12:00').toLocaleDateString(undefined, {
          month: 'short',
          day: 'numeric'
        }) + (deadline.due_local.length > 10 ? ' · ' + deadline.due_local.slice(11, 16) : '')
  )

  function openIssues() {
    if (focusMode) focus()
    if (pane.clientWidth < 1050) showOutline = false
    panel = 'issues'
  }

  function openPicker() {
    if (editor?.isActive('codeBlock'))
      return notify('Move outside the code block to insert a workspace link.', true)
    linkPicker = true
  }
  function linkItem(ref: Reference) {
    linkPicker = false
    editor?.chain().focus().insertContent({ type: 'internalLink', attrs: ref }).run()
  }
  function followItem(target: HTMLElement) {
    const { kind, target: id, locator: where } = target.dataset
    if (!kind || !id) return
    if (kind === 'document' && id === deadline_id) {
      if (where) jump(where)
      else paper.scrollTop = 0
    } else navigate(kind, id, where, projectId)
  }
  async function capture() {
    if (!editor || busy) throw new Error('Wait for the document to load.')
    const { doc, selection } = editor.state
    const segments = selectionSegments(doc, selection)
    await flush()
    if (doc !== editor.state.doc) throw new Error('The document changed. Select the passage again.')
    return { file_revision: revision, segments }
  }
  async function revealIssue(issue: Issue, explicit: boolean) {
    if (explicit && pane.clientWidth <= 825) panel = null
    await tick()
    const target = container.querySelector('[data-issue="' + CSS.escape(issue.id) + '"]')
    if (target) target.scrollIntoView({ block: 'center' })
    else if (explicit) {
      if (issue.stale) notify('Selection changed. Reattach the issue to the intended passage.')
      else paper.scrollTop = 0
    }
  }
  $effect(() => {
    const instance = editor,
      rows = issueRows,
      current = issueActive
    if (instance)
      untrack(() =>
        highlight(
          instance,
          rows.filter((i) => !i.stale),
          current
        )
      )
  })
  $effect(() => {
    const id = issueId
    if (editor && issuePanel && id) untrack(() => issuePanel?.thread(id))
  })
  $effect(() => {
    const block = locator
    if (editor && block) untrack(() => jump(block))
  })

  let width = $state(0)
  let compact = $derived(width <= 620)
  let actions: Action[] = $derived([
    {
      name: 'Outline',
      icon: ListTree,
      pressed: showOutline,
      run: () => {
        showOutline = !showOutline
        if (showOutline && pane.clientWidth < 1050) panel = null
      }
    },
    { name: 'Version history', icon: History, pressed: panel === 'history', run: () => toggle('history') },
    {
      name: 'Suggested edits',
      icon: Sparkles,
      pressed: panel === 'suggestions',
      count: suggestions.length,
      run: () => toggle('suggestions')
    }
  ])
  function toggle(p: Panel) {
    panel = panel === p ? null : p
    if (pane.clientWidth < 1050 && panel) showOutline = false
  }
  function focus() {
    focusMode = !focusMode
    onfocus?.(focusMode)
  }
  function menuOpen(value: Menu) {
    if (value === 'cite' && editor?.isActive('codeBlock')) {
      notify('Place the cursor outside the code block to insert a citation.', true)
      return
    }
    menu = value
  }
  function count(e: Editor) {
    let cites = 0
    let hasSource = false
    const items: typeof headings = []
    e.state.doc.descendants((node) => {
      if (node.type.name === 'heading')
        items.push({ id: node.attrs.id, level: node.attrs.level, text: node.textContent })
      else if (node.type.name === 'citation') cites++
      else if (node.type.name === 'figure' && node.attrs.sheet_id) hasSource = true
    })
    headings = items
    linked = hasSource
    citationCount = cites
  }
  function inspectEvidence(id: string) {
    call<Note>('get_evidence', { evidence_id: id })
      .then((n) => (evidence = n))
      .catch(fail)
  }

  onMount(() => {
    panel = (!embedded && pane.clientWidth > 825) || initialNote ? 'notes' : null
    showOutline = !embedded && pane.clientWidth >= 1180
    call<Draft>('read_document', { deadline_id })
      .then((draft) => {
        if (disposed) return
        const instance = new Editor({
          element: container,
          content: draft.content,
          extensions: extensions({
            source: (id) => (sheets ? (sheets.find((sheet) => sheet.id === id) ?? null) : undefined),
            open: (id) => onopensheet(id),
            update: updateFigure,
            remove: removeFigure
          }),
          enableContentCheck: true,
          editorProps: {
            attributes: {
              role: 'textbox',
              'aria-label': 'Document body',
              'aria-multiline': 'true',
              spellcheck: 'true'
            },
            handleTextInput(view, from, to, text) {
              if (text !== '[' && text !== '[[') return false
              const cursor = view.state.doc.resolve(from)
              if (from !== to || cursor.parent.type.spec.code) return false
              if (text === '[') {
                if (!cursor.nodeBefore?.text?.endsWith('[')) return false
                view.dispatch(view.state.tr.delete(from - 1, from))
              }
              openPicker()
              return true
            },
            handleKeyDown(view, e) {
              if (e.isComposing) return false
              if (entities?.keydown(e)) return true
              const element = e.target as HTMLElement
              if (element.dataset.target && ['Enter', ' '].includes(e.key)) {
                followItem(element)
                return true
              }
              const target = element.dataset.evidence
              if (target && ['Enter', ' '].includes(e.key)) {
                inspectEvidence(target)
                return true
              }
              if (e.metaKey || e.ctrlKey) {
                if (e.key.toLowerCase() === 's') {
                  void flush().catch(fail)
                  return true
                }
                return false
              }
              const { $from: cursor, empty } = view.state.selection
              if (!empty || cursor.parent.type.spec.code || (e.altKey && !e.getModifierState('AltGraph')))
                return false
              const before = cursor.parent.textBetween(0, cursor.parentOffset)
              if (e.key === '/' && !cursor.parentOffset) {
                menuOpen('block')
                return true
              }
              if (e.key === '@' && (!before || /\s$/.test(before))) {
                menuOpen('cite')
                return true
              }
              return false
            },
            handleClick(_v, _p, e) {
              const element = e.target as HTMLElement
              const linked = element.closest<HTMLElement>('[data-target]')
              if (linked) {
                followItem(linked)
                return true
              }
              const issue = element.closest<HTMLElement>('[data-issue]')?.dataset.issue
              if (issue) {
                issuePanel?.thread(issue)
                return true
              }
              const target = element.closest<HTMLElement>('[data-evidence]')
              if (!target?.dataset.evidence) return false
              inspectEvidence(target.dataset.evidence)
              return true
            }
          },
          onContentError({ error }) {
            loadError = error.message
          },
          onUpdate() {
            scheduleSave()
          },
          onTransaction() {
            stateVersion++
          }
        })
        editor = instance
        entities = entitySuggestions(instance)
        onready?.()
        baseline = snapshot(instance.state.doc).nodes
        words = draft.word_count
        revision = draft.revision
        count(instance)
        const cursor = Number(localStorage.getItem(cursorKey))
        if (
          !issueId &&
          !locator &&
          !pendingFigure &&
          cursor > 0 &&
          cursor < instance.state.doc.content.size
        ) {
          instance.commands.setTextSelection(cursor)
          requestAnimationFrame(() => {
            if (!disposed) {
              const y = instance.view.coordsAtPos(cursor).top - paper.getBoundingClientRect().top
              if (y > paper.clientHeight - 70) paper.scrollTop = y - 100
            }
          })
        }
      })
      .catch((error) => (loadError = String(error)))

    const layout = new ResizeObserver(() => {
      const previous = width
      width = pane.clientWidth
      if (width < 1050 && panel && showOutline) showOutline = false
      // Keep the canvas available when the docked research pane would
      // otherwise become a full overlay after resizing or rotating.
      if (previous > 825 && width <= 825 && panel === 'notes' && !document.querySelector('dialog[open]'))
        panel = null
    })
    layout.observe(pane)
    const onHide = () => {
      if (document.hidden) void flush().catch(fail)
    }
    const beforeUnload = (e: BeforeUnloadEvent) => {
      if (dirty || saving) {
        void flush().catch(fail)
        e.preventDefault()
        e.returnValue = true
      }
    }
    window.addEventListener('beforeunload', beforeUnload)
    document.addEventListener('visibilitychange', onHide)
    return () => {
      disposed = true
      layout.disconnect()
      window.removeEventListener('beforeunload', beforeUnload)
      document.removeEventListener('visibilitychange', onHide)
      clearTimers()
      checkpoint.dispose()
      editor?.destroy()
      if (focusMode) onfocus?.(false)
    }
  })

  $effect(() => {
    void version
    void refetch
    let active = true
    call<Suggestion[]>('list_suggestions', { deadline_id })
      .then((list) => {
        if (active) suggestions = list
      })
      .catch(fail)
    return () => {
      active = false
    }
  })

  $effect(() => {
    void version
    if (!linked) return
    let current = true
    const refresh = () =>
      call<SheetMeta[]>('list_sheets')
        .then((data) => {
          if (current) sheets = data
        })
        .catch(fail)
    void refresh()
    window.addEventListener('focus', refresh)
    return () => {
      current = false
      window.removeEventListener('focus', refresh)
    }
  })

  function removeFigure(id: string) {
    if (!editor || busy) return
    const pos = findFigure(editor, id)
    editor
      .chain()
      .focus()
      .deleteRange({ from: pos, to: pos + 1 })
      .run()
  }

  async function updateFigure(id: string, f: Figure) {
    if (!editor || busy || !f.sheet_id || !f.range) return
    const sheet = await call<Spreadsheet>('get_sheet', { id: f.sheet_id })
    const { buildFigure } = await import('./sheets/figure')
    const next = await buildFigure(sheet, f.range, f.kind)
    if (disposed || busy) return
    const pos = findFigure(editor, id)
    // A concurrent restore or undo must never silently overwrite another snapshot.
    if (!sameSnapshot(editor.state.doc.nodeAt(pos)!.attrs as Figure, f))
      throw new Error('This figure changed. Select it again to update.')
    editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { ...next, id }))
    await flush()
    notify('Updated to sheet revision ' + next.revision)
  }

  async function placeFigure(f: Figure, append = false) {
    if (!editor || busy) return
    showFigure = false
    let existing = -1
    if (append)
      editor.state.doc.forEach((node, pos) => {
        if (node.type.name === 'figure' && sameSnapshot(node.attrs as Figure, f)) existing = pos
      })
    if (existing >= 0) editor.chain().focus().setNodeSelection(existing).scrollIntoView().run()
    else insertFigure(editor, f, append)
    await flush()
    notify(existing >= 0 ? 'This snapshot is already in the document.' : 'Figure inserted')
  }

  $effect(() => {
    if (!editor || !pendingFigure) return
    const item = $state.snapshot(pendingFigure)
    untrack(
      () =>
        void placeFigure(item, true)
          .catch(fail)
          .finally(() => onfigureinserted?.())
    )
  })

  function clearTimers() {
    clearTimeout(debounce)
    clearTimeout(maxWait)
    maxWait = undefined
  }
  function scheduleSave() {
    dirty = true
    checkpoint.schedule(() => ({ revision, data: editor!.getJSON() }))
    const save = () => {
      void saveOnce().catch(fail)
    }
    clearTimeout(debounce)
    debounce = setTimeout(save, 500)
    maxWait ??= setTimeout(save, 2000)
  }

  // Serialize writes. If more text arrives while a transaction is in flight,
  // diff the next immutable snapshot against the one just acknowledged.
  async function persist() {
    saving = true
    try {
      if (editor && dirty) {
        clearTimers()
        const doc = editor.state.doc
        const { nodes, blocks, order } = snapshot(doc, baseline)
        await checkpoint.capture()
        const ack = await call<Draft>('save_document', { deadline_id, revision, blocks, order })
        revision = ack.revision
        words = ack.word_count
        baseline = nodes
        dirty = editor.state.doc !== doc
        saveError = ''
        if (!dirty) {
          count(editor)
          await checkpoint.acknowledged()
        }
      }
    } catch (e) {
      saveError = String(e)
      throw e
    } finally {
      saving = false
    }
  }
  async function saveOnce() {
    if (saveTask) await saveTask
    if (dirty && !saveTask) saveTask = persist().finally(() => (saveTask = undefined))
    await saveTask
  }
  export async function flush() {
    if (!editor) return
    localStorage.setItem(cursorKey, String(editor.state.selection.from))
    while (dirty || saveTask) await saveOnce()
  }

  async function replace(change: () => Promise<Draft>, message: string) {
    if (!editor || busy) return
    busy = true
    editor.setEditable(false, false)
    try {
      await flush()
      const next = await change()
      editor.commands.setContent(next.content, { emitUpdate: false, errorOnInvalidContent: true })
      baseline = snapshot(editor.state.doc).nodes
      revision = next.revision
      words = next.word_count
      count(editor)
      notify(message)
      refetch++
    } catch (e) {
      fail(e)
    } finally {
      editor.setEditable(true, false)
      busy = false
    }
  }
  async function review(id: string, accept: boolean) {
    const change = () => call<Draft>('review_suggestion', { deadline_id, id, accept })
    if (accept) return replace(change, 'Suggestion accepted')
    try {
      await change()
      refetch++
      notify('Suggestion rejected')
    } catch (e) {
      fail(e)
    }
  }
  function restore(draft: Draft) {
    return replace(async () => {
      const result = await call<Draft>('save_document', { deadline_id, revision, content: draft.content })
      return { ...result, content: draft.content }
    }, 'Revision restored')
  }
  function followReference(id: string, block?: string) {
    evidence = undefined
    if (id !== deadline_id) {
      if (block) navigate('document', id, block, projectId)
      else onopen?.(id)
    } else if (block) jump(block)
  }
  function jump(id: string, from?: number, to?: number) {
    evidence = undefined
    if (pane.clientWidth <= 825) {
      panel = null
      showOutline = false
    }
    if (editor && from != null && to != null) {
      const current = editor
      current.state.doc.forEach((node, pos) => {
        if (node.attrs.id === id && node.isTextblock && from >= 0 && from < to && to <= node.content.size)
          current
            .chain()
            .focus()
            .setTextSelection({ from: pos + 1 + from, to: pos + 1 + to })
            .scrollIntoView()
            .run()
      })
    }
    container
      .querySelector<HTMLElement>('[data-id="' + CSS.escape(id) + '"]')
      ?.scrollIntoView({ block: 'center', behavior: 'instant' })
  }
  export function insertCitation(note: Note) {
    if (!editor || busy || editor.isActive('codeBlock')) return false
    cite(note)
    return true
  }
  function cite(note: Note) {
    evidence = undefined
    if (!editor || busy) return
    if (pane.clientWidth <= 825) panel = null
    if (editor.isActive('codeBlock')) {
      notify('Citations cannot be inserted in a code block.', true)
      return
    }
    editor
      .chain()
      .focus()
      .insertContent({
        type: 'citation',
        attrs: { evidence_id: note.evidence_id, label: label(note) }
      })
      .run()
  }

  async function recover() {
    if (!editor || busy) return
    busy = true
    editor.setEditable(false, false)
    clearTimers()
    try {
      if (saveTask) await saveTask.catch(() => {})
      if (!dirty) return
      // Save a complete recovery copy before switching to the current version.
      const json = JSON.stringify({ deadline_id, revision, content: editor.getJSON() })
      await download(deadline.title + '-recovery.json', new Blob([json], { type: 'application/json' }))
      const latest = await call<Draft>('read_document', { deadline_id })
      editor.commands.setContent(latest.content, { emitUpdate: false, errorOnInvalidContent: true })
      baseline = snapshot(editor.state.doc).nodes
      revision = latest.revision
      words = latest.word_count
      count(editor)
      dirty = false
      await checkpoint.acknowledged()
      saveError = ''
    } catch (e) {
      fail(e)
    } finally {
      editor.setEditable(true, false)
      busy = false
    }
  }

  async function toggleExports() {
    exporting = !exporting
    if (exporting) {
      await tick()
      exportList?.querySelector('button')?.focus()
    }
  }

  function navigateFormats(event: KeyboardEvent) {
    if (!exportList) return
    const keys = ['ArrowUp', 'ArrowDown', 'Home', 'End']
    if (!keys.includes(event.key)) return
    event.preventDefault()
    const options = Array.from(exportList.querySelectorAll('button'))
    const index = options.indexOf(event.target as HTMLButtonElement)
    const offset = event.key === 'ArrowUp' ? -1 : 1
    options[
      event.key === 'Home'
        ? 0
        : event.key === 'End'
          ? options.length - 1
          : (index + offset + options.length) % options.length
    ].focus()
  }

  function closeExports() {
    exporting = false
    exportButton?.focus()
  }

  async function exportDraft(kind: Format | 'md' | 'print' | 'trail' | 'recovery') {
    if (!editor || preparing) return
    closeExports()
    preparing = true
    try {
      if (kind === 'recovery') {
        await download(
          deadline.title + '-unsaved.md',
          new Blob([editor.getMarkdown()], { type: 'text/markdown' })
        )
        return
      }
      await flush()
      if (disposed) return
      const title = deadline.title
      const source = editor.state.doc
      const trail =
        citationCount || kind === 'trail'
          ? await call<Trail>('get_research_trail', { deadline_id })
          : { citations: [], notes: [], activity: [] }
      if (disposed) return
      if (source !== editor.state.doc) throw new Error('The draft changed while exporting. Please try again.')
      if (kind === 'print') {
        printing = [...new Map(trail.citations.map((c) => [c.evidence_id, c.evidence])).values()]
        await tick()
        await Promise.all(
          Array.from(container.querySelectorAll('figure img'), (img) => (img as HTMLImageElement).decode())
        )
        window.print()
      } else if (kind === 'md' || kind === 'trail') {
        const text =
          kind === 'trail'
            ? exportTrail(title, trail) + figureTrail(source.toJSON())
            : '# ' +
              title +
              '\n\n' +
              (await (await import('./editor/exports-figures')).markdownWithFigures(editor)) +
              bibliography(trail) +
              '\n'
        const name = title + (kind === 'trail' ? ' — Research trail' : '') + '.md'
        await download(name, new Blob([text], { type: 'text/markdown' }))
      } else {
        const { documentBlob } = await import('./editor/exports')
        await download(title + '.' + kind, await documentBlob(kind, title, source.toJSON(), trail))
      }
    } catch (e) {
      fail(e)
    } finally {
      preparing = false
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (
      (e.ctrlKey || e.metaKey) &&
      e.altKey &&
      e.key.toLowerCase() === 'm' &&
      !document.querySelector('dialog[open]')
    ) {
      e.preventDefault()
      void issuePanel?.create()
    }
    if (e.key === 'Escape' && !document.querySelector('dialog[open]')) {
      if (exporting) closeExports()
      else if (focusMode) focus()
      else if (pane.clientWidth <= 825) {
        panel = null
        showOutline = false
      }
    }
  }}
/>

<div class="draft" bind:this={pane}>
  <header class="draft-top">
    {#if !embedded}<button
        class="icon mobile-menu"
        title="Open navigation"
        aria-label="Open navigation"
        onclick={onmenu}
      >
        <PanelLeft size={18} />
      </button>
    {/if}<button
      class="icon"
      aria-label={embedded ? 'Switch document' : 'Back'}
      title={embedded ? 'Switch document' : 'Back'}
      onclick={onback}
    >
      <ArrowLeft size={18} />
    </button>
    <button
      class="draft-title"
      aria-label={embedded
        ? 'Open full document · ' + deadline.title + (deadline.due_local ? ' Due ' + due : '')
        : deadline.due_local
          ? undefined
          : 'Edit document · ' + deadline.title}
      title={embedded ? 'Open full document' : deadline.due_local ? 'Edit deadline' : 'Edit document'}
      onclick={onedit}
    >
      <strong>{deadline.title}</strong>
      {#if deadline.due_local}<span><CalendarDays size={13} /> Due {due}</span>{/if}
    </button>
    <span class={['save-state', { failed: !!saveError }]} aria-live="polite">
      {#if saveError}Save failed{:else if saving || dirty}Saving…{:else if editor}<CheckCheck
          size={15}
        /><span>Saved locally</span>{:else}Loading…{/if}
    </span>
    <div class="flex-fill"></div>
    {#if !focusMode}
      {#if !compact}
        {#each actions as action (action.name)}
          <button
            class="icon suggest"
            title={action.name}
            aria-label={action.name}
            aria-pressed={action.pressed}
            onclick={action.run}
          >
            <action.icon size={17} />{#if action.count}<span>{action.count}</span>{/if}
          </button>
        {/each}
      {/if}
      <button
        class="icon suggest"
        title="Issues"
        aria-label="Issues"
        aria-pressed={panel === 'issues'}
        onclick={() => toggle('issues')}
      >
        <MessageSquareText size={17} />{#if issueRows.filter((i) => i.status !== 'resolved').length}<span>
            {issueRows.filter((i) => i.status !== 'resolved').length}
          </span>{/if}
      </button>
      <button
        class="research-toggle"
        title="Research"
        aria-label="Research"
        aria-pressed={panel === 'notes'}
        onclick={() => toggle('notes')}
      >
        <NotebookText size={16} /><span>Research</span>
      </button>
    {/if}
    {#if !embedded}<button
        type="button"
        class="icon"
        aria-label={deadline.due_local ? 'Sheets for this deadline' : 'Sheets'}
        title={deadline.due_local ? 'Sheets for this deadline' : 'Sheets'}
        onclick={onsheets}
      >
        <Sheet size={17} />
      </button>{/if}
    <div class="export">
      <button
        bind:this={exportButton}
        disabled={!editor || busy || preparing}
        aria-busy={preparing}
        class="icon"
        aria-label="Export"
        title={preparing ? 'Preparing download…' : 'Export'}
        aria-expanded={exporting}
        onclick={toggleExports}
      >
        {#if preparing}<LoaderCircle class="preparing" size={17} />{:else}<Download size={17} /><ChevronDown
            size={11}
          />{/if}
      </button>
      {#if exporting}
        <button class="draft-cover" aria-label="Close export" tabindex="-1" onclick={closeExports}></button>
        <div
          class="export-list downloads"
          bind:this={exportList}
          role="group"
          aria-label="Download options"
          onfocusout={(event) => {
            if (event.relatedTarget && !exportList?.contains(event.relatedTarget as Node)) exporting = false
          }}
        >
          {#each formats as format}
            <button
              onkeydown={navigateFormats}
              class={{ separated: format.kind === 'trail' }}
              onclick={() => exportDraft(format.kind)}
              title={format.kind === 'csv'
                ? 'Export tables, or the document outline when there are no tables'
                : undefined}
            >
              <format.icon size={16} />
              <span>{format.name}</span>
              {#if format.kind !== 'print' && format.kind !== 'pdf' && format.kind !== 'csv'}
                <span class="extension" aria-hidden="true">
                  {format.kind === 'trail' ? 'md' : format.kind}
                </span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </div>
    {#if compact && !focusMode}
      <More
        label="More document actions"
        actions={[...actions, { name: 'Focus mode', icon: Maximize2, run: focus }]}
      />
    {:else}
      <button
        class="icon"
        title="Focus mode"
        aria-label="Focus mode"
        aria-pressed={focusMode}
        onclick={focus}
      >
        {#if focusMode}<Minimize2 size={17} />{:else}<Maximize2 size={17} />{/if}
      </button>
    {/if}
  </header>
  {#if editor && !focusMode}<Toolbar
      {editor}
      {stateVersion}
      onmenu={menuOpen}
      onissue={() => void issuePanel?.create()}
      onlink={openPicker}
      onconnections={() =>
        void flush()
          .then(() => connections('document', deadline_id, projectId))
          .catch(fail)}
      onfigure={() => (showFigure = true)}
    />{/if}
  {#if saveError}
    <div class="draft-alert" role="alert">
      <span>{saveError}</span>
      <button class="secondary" onclick={() => flush().catch(fail)}>Retry</button>
      <button class="secondary" disabled={busy} onclick={() => exportDraft('recovery')}>
        Export unsaved draft
      </button>
      <button class="secondary" disabled={busy} onclick={recover}>Save recovery copy and reload</button>
    </div>
  {/if}
  <div class="draft-layout">
    {#if (showOutline || (panel && panel !== 'issues')) && !focusMode}
      <button
        class="draft-overlay"
        aria-label="Close panel"
        onclick={() => {
          panel = null
          showOutline = false
        }}
      ></button>
    {/if}
    {#if showOutline && !focusMode}
      <aside class="draft-outline">
        <strong>Outline</strong>
        {#each headings as h}
          <button style:padding-left={(h.level - 1) * 12 + 8 + 'px'} onclick={() => jump(h.id)}>
            {h.text || 'Untitled section'}
          </button>
        {:else}
          <p>Headings appear here as you write.</p>
        {/each}
      </aside>
    {/if}
    <div class="paper-scroll" bind:this={paper}>
      <div class="paper">
        {#if !embedded}<button class="edit-due" onclick={onedit}>
            {#if deadline.due_local}<CalendarDays size={13} /> Due {due}{:else}Edit document{/if}<PenLine
              size={13}
            />
          </button>
        {/if}
        <h1>{deadline.title}</h1>
        {#if loadError}<p role="alert">{loadError}</p>{/if}
        <div bind:this={container}></div>
        {#if printing.length}
          <div class="printed-sources">
            <h2>References</h2>
            {#each printing as n}<p>
                {[n.title, n.author, n.published, n.locator, n.url, n.attachment?.name]
                  .filter(Boolean)
                  .join(' · ')}
              </p>{/each}
          </div>
        {/if}
      </div>
    </div>
    {#if editor}
      <IssuePanel
        bind:this={issuePanel}
        kind="document"
        fileId={deadline_id}
        {projectId}
        {version}
        {revision}
        open={panel === 'issues' && !focusMode}
        onopen={openIssues}
        onclose={() => (panel = null)}
        {capture}
        {flush}
        jump={revealIssue}
        onhighlights={(rows, active) => {
          issueRows = rows
          issueActive = active
        }}
      />
    {/if}
    {#if panel && panel !== 'issues' && !focusMode}
      <aside class="draft-panel">
        <button class="icon close-draft-panel" aria-label="Close sidebar" onclick={() => (panel = null)}>
          <X size={16} />
        </button>
        {#if panel === 'notes'}
          <NoteList
            {projectId}
            deadlineId={deadline_id}
            {version}
            {initialNote}
            oncite={cite}
            onopen={followReference}
          />
        {:else}
          <Review
            deadlineId={deadline_id}
            history={panel === 'history'}
            {revision}
            {suggestions}
            {busy}
            onreview={review}
            onrestore={restore}
            onjump={jump}
          />
        {/if}
      </aside>
    {/if}
  </div>
  <footer class="draft-status">
    <span>
      {words.toLocaleString()}{deadline.word_target ? ' / ' + deadline.word_target.toLocaleString() : ''} words
    </span>
    {#if deadline.word_target}<progress max={deadline.word_target} value={words} aria-label="Word target"
      ></progress>{/if}
    <span>{citationCount} {citationCount === 1 ? 'citation' : 'citations'}</span>
    <div class="flex-fill"></div>
    {#if suggestions.length}
      <button
        onclick={() => {
          if (focusMode) focus()
          panel = 'suggestions'
        }}
      >
        <Sparkles size={13} />
        {suggestions.length} pending
      </button>
    {:else}
      <span>Revision {revision}</span>
    {/if}
  </footer>
</div>

{#if linkPicker}
  <LinkPicker
    {projectId}
    onclose={() => {
      linkPicker = false
      editor?.commands.focus()
    }}
    onpick={linkItem}
  />
{/if}
{#if showFigure && editor}
  <FigureDialog
    deadlineId={deadline_id}
    onclose={() => (showFigure = false)}
    oninsert={(f) => void placeFigure(f).catch(fail)}
  />
{/if}

{#if menu && editor}
  <Insert
    {editor}
    mode={menu}
    onlink={openPicker}
    onentity={(id, label) => linkItem({ id, label, kind: 'entity' })}
    onissue={() => void issuePanel?.create()}
    onfigure={() => (showFigure = true)}
    deadlineId={deadline_id}
    onclose={() => (menu = undefined)}
    oncite={cite}
    onresearch={() => {
      if (focusMode) focus()
      panel = 'notes'
    }}
  />
{/if}
{#if evidence}
  <NoteDialog
    note={evidence}
    readonly
    deadlineId={deadline_id}
    onclose={() => (evidence = undefined)}
    onsaved={() => {}}
    oncite={cite}
    onopen={followReference}
  />
{/if}

<style>
  .draft .export-list.downloads {
    width: min(224px, calc(100cqw - 62px));
    padding: 6px;
    max-height: calc(100dvh - 92px);
    overflow: auto;
  }
  .draft .downloads button {
    padding: 8px 10px;
    gap: 10px;
    justify-content: flex-start;
    color: var(--ink);
  }
  .downloads button :global(svg) {
    color: var(--accent);
  }
  .downloads button:focus-visible {
    outline-offset: -2px;
  }
  .downloads .extension {
    margin-left: auto;
    text-transform: uppercase;
    font-size: 10px;
    letter-spacing: 0.05em;
    font-weight: 600;
    color: var(--muted);
  }
  .downloads .separated {
    margin-top: 9px;
    position: relative;
  }
  .downloads .separated::before {
    content: '';
    position: absolute;
    inset: -5px 8px auto;
    height: 1px;
    background: var(--line);
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .export :global(.preparing) {
    animation: spin 0.9s linear infinite;
  }
  @container (max-width:620px) {
    .export :global(svg + svg) {
      display: none;
    }
  }
</style>
