<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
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
    PenLine
  } from './icons'
  import { call, notify, type Deadline } from './api'
  import { type Draft, type Suggestion, extensions, snapshot } from './editor/document'
  import { type Note, type Trail, exportTrail, bibliography, download, label, fail } from './editor/research'
  import NoteDialog from './editor/NoteDialog.svelte'
  import NoteList from './editor/NoteList.svelte'
  import Review from './editor/Review.svelte'
  import Toolbar from './editor/Toolbar.svelte'
  import Insert from './editor/Insert.svelte'
  import './editor/editor.css'

  let {
    deadline,
    onedit,
    onback,
    version,
    initialNote,
    onfocus,
    onopen
  }: {
    deadline: Deadline
    onedit: () => void
    onback: () => void
    version: number
    initialNote?: string
    onfocus?: (v: boolean) => void
    onopen?: (id: string) => void
  } = $props()
  type Menu = 'link' | 'block' | 'cite'
  type Panel = 'notes' | 'suggestions' | 'history'
  const deadline_id = untrack(() => deadline.id)
  const cursorKey = 'tauris-cursor-' + deadline_id
  let container: HTMLDivElement
  let paper: HTMLDivElement
  let pane: HTMLDivElement
  let editor = $state.raw<Editor>()
  let stateVersion = $state(0)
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
  let saving = $state(false)
  let dirty = $state(false)
  let busy = $state(false)
  let exporting = $state(false)
  let printing = $state.raw<Note[]>([])
  let disposed = false
  let saveTask: Promise<void> | undefined
  let debounce: ReturnType<typeof setTimeout> | undefined
  let maxWait: ReturnType<typeof setTimeout> | undefined
  let baseline: ReturnType<typeof snapshot>['nodes'] = new Map()
  let refetch = $state(0)

  let due = $derived(
    new Date(deadline.due_local.slice(0, 10) + 'T12:00').toLocaleDateString(undefined, {
      month: 'short',
      day: 'numeric'
    }) + (deadline.due_local.length > 10 ? ' · ' + deadline.due_local.slice(11, 16) : '')
  )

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
    const items: typeof headings = []
    e.state.doc.descendants((node) => {
      if (node.type.name === 'heading')
        items.push({ id: node.attrs.id, level: node.attrs.level, text: node.textContent })
      else if (node.type.name === 'citation') cites++
    })
    headings = items
    citationCount = cites
  }
  function inspectEvidence(id: string) {
    call<Note>('get_evidence', { evidence_id: id })
      .then((n) => (evidence = n))
      .catch(fail)
  }

  onMount(() => {
    panel = pane.clientWidth > 825 || initialNote ? 'notes' : null
    showOutline = pane.clientWidth >= 1180
    call<Draft>('read_document', { deadline_id })
      .then((draft) => {
        if (disposed) return
        const instance = new Editor({
          element: container,
          content: draft.content,
          extensions: extensions(),
          enableContentCheck: true,
          editorProps: {
            attributes: {
              role: 'textbox',
              'aria-label': 'Document body',
              'aria-multiline': 'true',
              spellcheck: 'true'
            },
            handleKeyDown(view, e) {
              if (e.isComposing) return false
              const target = (e.target as HTMLElement).dataset.evidence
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
              const target = (e.target as HTMLElement).closest<HTMLElement>('[data-evidence]')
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
        baseline = snapshot(instance.state.doc).nodes
        words = draft.word_count
        revision = draft.revision
        count(instance)
        const cursor = Number(localStorage.getItem(cursorKey))
        if (cursor > 0 && cursor < instance.state.doc.content.size) {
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
      if (pane.clientWidth <= 825 && panel && showOutline) showOutline = false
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

  function clearTimers() {
    clearTimeout(debounce)
    clearTimeout(maxWait)
    maxWait = undefined
  }
  function scheduleSave() {
    dirty = true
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
        const ack = await call<Draft>('save_document', { deadline_id, revision, blocks, order })
        revision = ack.revision
        words = ack.word_count
        baseline = nodes
        dirty = editor.state.doc !== doc
        saveError = ''
        if (!dirty) count(editor)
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
    if (id !== deadline_id) onopen?.(id)
    else if (block) jump(block)
  }
  function jump(id: string) {
    evidence = undefined
    if (pane.clientWidth <= 825) {
      panel = null
      showOutline = false
    }
    container
      .querySelector<HTMLElement>('[data-id="' + CSS.escape(id) + '"]')
      ?.scrollIntoView({ block: 'center', behavior: 'instant' })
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
      saveError = ''
    } catch (e) {
      fail(e)
    } finally {
      editor.setEditable(true, false)
      busy = false
    }
  }

  async function exportDraft(kind: 'md' | 'print' | 'trail' | 'recovery') {
    if (!editor) return
    exporting = false
    try {
      if (kind === 'recovery') {
        await download(
          deadline.title + '-unsaved.md',
          new Blob([editor.getMarkdown()], { type: 'text/markdown' })
        )
        return
      }
      await flush()
      const trail = await call<Trail>('get_research_trail', { deadline_id })
      if (kind === 'print') {
        printing = [...new Map(trail.citations.map((c) => [c.evidence_id, c.evidence])).values()]
        await tick()
        window.print()
      } else {
        const text =
          kind === 'trail'
            ? exportTrail(deadline.title, trail)
            : '# ' + deadline.title + '\n\n' + editor.getMarkdown() + bibliography(trail) + '\n'
        const name = deadline.title + (kind === 'trail' ? ' — Research trail' : '') + '.md'
        await download(name, new Blob([text], { type: 'text/markdown' }))
      }
    } catch (e) {
      fail(e)
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape' && !document.querySelector('dialog[open]')) {
      if (exporting) exporting = false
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
    <button class="icon" aria-label="Back" title="Back" onclick={onback}><ArrowLeft size={18} /></button>
    <button class="draft-title" title="Edit deadline" onclick={onedit}>
      <strong>{deadline.title}</strong>
      <span><CalendarDays size={13} /> Due {due}</span>
    </button>
    <span class={['save-state', { failed: !!saveError }]} aria-live="polite">
      {#if saveError}Save failed{:else if saving || dirty}Saving…{:else if editor}<CheckCheck size={15} /> Saved{:else}Loading…{/if}
    </span>
    <div class="flex-fill"></div>
    {#if !focusMode}
      <button
        class="icon"
        title="Outline"
        aria-label="Outline"
        aria-pressed={showOutline}
        onclick={() => {
          showOutline = !showOutline
          if (showOutline && pane.clientWidth < 1050) panel = null
        }}
      >
        <ListTree size={18} />
      </button>
      <button
        class="icon"
        title="Version history"
        aria-label="Version history"
        aria-pressed={panel === 'history'}
        onclick={() => toggle('history')}
      >
        <History size={17} />
      </button>
      <button
        class="icon suggest"
        title="Suggested edits"
        aria-label="Suggested edits"
        aria-pressed={panel === 'suggestions'}
        onclick={() => toggle('suggestions')}
      >
        <Sparkles size={17} />{#if suggestions.length}<span>{suggestions.length}</span>{/if}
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
    <div class="export">
      <button
        class="icon"
        aria-label="Export"
        title="Export"
        aria-expanded={exporting}
        onclick={() => (exporting = !exporting)}
      >
        <Download size={17} /><ChevronDown size={11} />
      </button>
      {#if exporting}
        <button class="draft-cover" aria-label="Close export" onclick={() => (exporting = false)}></button>
        <div class="export-list">
          <button onclick={() => exportDraft('md')}><FileText size={15} /> Markdown</button>
          <button onclick={() => exportDraft('print')}><Printer size={15} /> Print or save PDF</button>
          <button onclick={() => exportDraft('trail')}><BookOpen size={15} /> Research trail</button>
        </div>
      {/if}
    </div>
    <button class="icon" title="Focus mode" aria-label="Focus mode" aria-pressed={focusMode} onclick={focus}>
      {#if focusMode}<Minimize2 size={17} />{:else}<Maximize2 size={17} />{/if}
    </button>
  </header>
  {#if editor && !focusMode}<Toolbar {editor} {stateVersion} onmenu={menuOpen} />{/if}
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
    {#if (showOutline || panel) && !focusMode}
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
        <button class="edit-due" onclick={onedit}>
          <CalendarDays size={13} /> Due {due}<PenLine size={13} />
        </button>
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
    {#if panel && !focusMode}
      <aside class="draft-panel">
        <button class="icon close-draft-panel" aria-label="Close sidebar" onclick={() => (panel = null)}>
          <X size={16} />
        </button>
        {#if panel === 'notes'}
          <NoteList deadlineId={deadline_id} {version} {initialNote} oncite={cite} onopen={followReference} />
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

{#if menu && editor}
  <Insert
    {editor}
    mode={menu}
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
