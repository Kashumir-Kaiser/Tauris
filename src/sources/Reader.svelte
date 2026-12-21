<script lang="ts">
  import { untrack, tick, onDestroy } from 'svelte'
  import Notebook from './Notebook.svelte'
  import EmbeddedDraft from './EmbeddedDraft.svelte'
  import EntityTags from '../entities/EntityTags.svelte'
  import type { Note } from '../editor/research'
  import {
    preferences,
    remember,
    followUp,
    clipFor,
    selectedClip,
    highlighted,
    loadNoteBatch,
    type NoteBatch,
    type Clip
  } from './notebook'
  import { call, fail, notify, native, encodeAnchor, type SourceAnchor } from '../api'
  import { connections, focusItem, navigate, type Item } from '../project'
  import {
    ArrowLeft,
    CalendarDays,
    ChevronLeft,
    ChevronRight,
    Download,
    Copy,
    Link2,
    NotebookPen,
    RefreshCw,
    Paperclip,
    Search,
    X
  } from '../icons'
  import Focus from '@lucide/svelte/icons/focus'
  import { exportSource, labelFor, uploadSource, type SourcePage, type Match, type Passage } from './files'
  import Visual from './Visual.svelte'
  import { triggerSources } from './tasks'

  let {
    id,
    projectId,
    initialPage,
    initialAnchor,
    editNote,
    version,
    back,
    changed,
    addNote
  }: {
    id: string
    projectId: string
    initialPage?: number
    initialAnchor?: SourceAnchor
    editNote: (note: Note) => void
    version: number
    back: () => void
    changed: () => void
    addNote: (source: SourcePage, quote: string, locator: string, anchor?: SourceAnchor) => void
  } = $props()

  const saved = untrack(() => preferences(id))
  let split = $state(saved.width)
  let mode = $state(saved.mode)
  let draftId = $state(saved.draft)
  let readOnly = $state(true)
  let layout: HTMLDivElement, sourceScroll: HTMLDivElement
  let panelWidth = $state(0)
  let pending = $state.raw<Note>()
  let embedded = $state<EmbeddedDraft>()
  type Feed = NoteBatch & { version: number; project: string }
  let feeds = $state.raw<Partial<Record<'all' | 'quotes', Feed>>>({})
  let filter = $state<'all' | 'quotes'>('all'),
    notesBusy = $state(false)
  let noteRequest: AbortController | undefined
  const feed = $derived(feeds[filter]?.project === projectId ? feeds[filter] : undefined)
  const notes = $derived(feed?.notes ?? [])
  let anchor = $state.raw<SourceAnchor>()
  let selected = $state.raw<Clip>()
  let page = $state(untrack(() => initialAnchor?.page ?? initialPage ?? saved.page))
  let field = $state(untrack(() => page))
  let source = $state.raw<SourcePage>(),
    linked = $state.raw<Item[]>([])
  let error = $state(''),
    loading = $state(true),
    busy = $state(''),
    refresh = $state(0)
  let content = $state<HTMLDivElement>(),
    file = $state<HTMLInputElement>()
  let query = $state(''),
    matches = $state.raw<Match[]>([])
  const passage = $derived(source?.pages[0]?.page === page ? source.pages[0] : undefined)
  const text = $derived(passage?.text ?? '')
  const locator = $derived(passage?.locator ?? '')
  const hasVisual = $derived(!!source && ['pdf', 'pptx', 'png', 'jpg'].includes(source.format))
  const label = $derived(source ? labelFor(source.format) : 'Page')
  let showPage = $state(false)
  const clip = $derived(
    selected ?? (passage ? clipFor(passage) : { quote: '', locator: '', anchor: { page: 0 } })
  )
  const spans = $derived(passage ? highlighted(passage, notes, anchor) : [])
  const transcript = $derived(source && ['srt', 'vtt', 'transcript'].includes(source.format))
  let cues = $state.raw<Passage[]>([])

  $effect(() => {
    const remembered = { width: split, mode, draft: draftId, page }
    const key = id
    const t = setTimeout(() => remember(key, remembered), 120)
    return () => clearTimeout(t)
  })
  onDestroy(() => remember(id, { width: split, mode, draft: draftId, page }))
  const narrow = $derived(panelWidth < 720)
  $effect(() => {
    const target = initialAnchor
    const n = initialPage
    if (!target && !n) return
    untrack(() => {
      page = field = target?.page ?? n ?? 1
      anchor = target
      showPage = true
      selected = undefined
    })
  })
  $effect(() => {
    const current = anchor
    if (!showPage || !passage || loading) return
    showPage = false
    tick().then(() => {
      if (current && source?.format !== 'pdf' && content?.querySelector('.current'))
        content.querySelector('.current')?.scrollIntoView({ block: 'center', behavior: 'instant' })
      else if (sourceScroll) sourceScroll.scrollTop = 0
    })
  })
  $effect(() => {
    if (!transcript || !source || source.status !== 'ready') return
    const n = page
    let live = true
    call<SourcePage>('read_source', { id, page: n, limit: 10 })
      .then((data) => {
        if (live) cues = data.pages.filter((p) => p.page !== n)
      })
      .catch(fail)
    return () => {
      live = false
    }
  })
  async function loadNotes(append = false) {
    const current = feed
    if (append && (notesBusy || !current?.next)) return
    noteRequest?.abort()
    if (!append && current?.version === version) {
      notesBusy = false
      return
    }
    noteRequest = new AbortController()
    const { signal } = noteRequest
    const tab = filter,
      revision = version
    const scope = { project_id: projectId, source_id: id, highlights_only: tab === 'quotes' }
    notesBusy = true
    try {
      // Appending reads just the next page. After a change, refresh the
      // previously visible depth in place, retaining keyed DOM and scroll.
      const list = new Map<string, Note>()
      if (append && current) for (const note of current.notes) list.set(note.id, note)
      const tags = { ...(append ? current?.tags : {}) }
      let next = append ? (current?.next ?? null) : null
      const previousDepth = current?.notes.length ?? 0
      do {
        const batch = await loadNoteBatch(scope, next, signal)
        signal.throwIfAborted()
        for (const note of batch.notes) list.set(note.id, note)
        Object.assign(tags, batch.tags)
        next = batch.next
      } while (!append && next && list.size < previousDepth)
      feeds = {
        ...feeds,
        [tab]: { project: scope.project_id, version: revision, notes: [...list.values()], tags, next }
      }
    } catch (e) {
      if (!signal.aborted) fail(e)
    } finally {
      if (!signal.aborted) notesBusy = false
    }
  }
  $effect(() => {
    void version
    void projectId
    void id
    void filter
    untrack(() => void loadNotes())
    return () => noteRequest?.abort()
  })
  function setSplit(value: number) {
    split = Math.min(70, Math.max(30, value))
  }
  function resize(e: PointerEvent) {
    if (!(e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) return
    const box = layout.getBoundingClientRect()
    setSplit(Math.round(((e.clientX - box.left) * 100) / box.width))
  }
  export async function flush() {
    await embedded?.flush()
  }
  async function switchMode(next: 'source' | 'notes' | 'draft') {
    try {
      await flush()
      readOnly = next === 'source'
      if (next !== 'source') mode = next
      if (next === 'notes') pending = undefined
    } catch (e) {
      fail(e)
    }
  }
  function jump(target: SourceAnchor) {
    go(target.page)
    anchor = target
    showPage = true
    if (narrow) readOnly = true
  }
  export function clear() {
    selected = undefined
    window.getSelection()?.removeAllRanges()
  }
  function setQuote(quote: string, target: SourceAnchor) {
    if (target.page !== page) return
    selected = { quote, anchor: target, locator }
  }
  function newNote() {
    if (!source) return
    addNote(source, clip.quote, locator, clip.anchor.page ? clip.anchor : undefined)
  }
  function cite(note: Note) {
    pending = note
    void switchMode('draft')
  }
  function copyLocation() {
    const target = selected?.anchor ?? anchor ?? { page }
    void copy('tauris://source/' + id + '?' + encodeAnchor(target))
  }
  function go(n: number) {
    if (!source) return
    field = page = Math.min(Math.max(1, Math.trunc(n) || 1), source.page_count || 1)
    selected = undefined
    anchor = undefined
    showPage = true
  }
  function update() {
    refresh++
    changed()
  }
  $effect(() => {
    void version
    void refresh
    const n = page
    let alive = true
    loading = true
    error = ''
    void call<SourcePage>('read_source', { id, page: n, limit: 1 })
      .then((data) => {
        if (!alive) return
        source = data
        if (n > data.page_count && data.status === 'ready') go(1)
      })
      .catch((e) => {
        if (alive) error = String(e)
      })
      .finally(() => {
        if (alive) loading = false
      })
    return () => {
      alive = false
    }
  })
  $effect(() => {
    void version
    void refresh
    let alive = true
    void call<{ items: Item[] }>('get_connections', { kind: 'source', id })
      .then((data) => {
        if (alive) linked = data.items.filter((item) => item.id !== id)
      })
      .catch(fail)
    return () => {
      alive = false
    }
  })
  $effect(() => {
    const term = query.trim(),
      key = id
    if (!term) {
      matches = []
      return
    }
    let alive = true
    const timer = setTimeout(() => {
      void call<Match[]>('search_sources', { id: key, query: term, limit: 20 })
        .then((rows) => {
          if (alive) matches = rows
        })
        .catch(fail)
    }, 160)
    return () => {
      alive = false
      clearTimeout(timer)
    }
  })
  $effect(() => {
    if (source?.status !== 'pending') return
    const timer = setTimeout(() => refresh++, 1400)
    return () => clearTimeout(timer)
  })
  function readSelection() {
    if (!content || !passage) return
    const result = selectedClip(content, passage)
    if (result?.quote) selected = result
    else if (content.contains(window.getSelection()?.anchorNode ?? null)) selected = undefined
  }
  async function run(label: string, action: () => Promise<void>) {
    if (busy) return
    busy = label
    try {
      await action()
    } catch (e) {
      fail(e)
    } finally {
      busy = ''
    }
  }
  async function attach() {
    const input = file?.files?.[0]
    if (file) file.value = ''
    if (!input) return
    const target = id,
      project = projectId
    await run('Uploading…', async () => {
      const saved = await uploadSource(input, project, (p) => (busy = 'Uploading · ' + p + '%'))
      triggerSources()
      await call('link_items', {
        from_kind: 'source',
        from_id: target,
        to_kind: 'source',
        to_id: saved.id,
        label: 'Attached file'
      })
      notify('File linked')
      update()
    })
  }
  async function retry() {
    await call('index_source', { id, pages: [], reset: true })
    triggerSources()
    update()
  }
  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text)
      notify('Copied to clipboard')
    } catch (e) {
      fail(e)
    }
  }
</script>

<svelte:document onselectionchange={readSelection} />
<div class="toolbar">
  <button class="back" onclick={back}><ArrowLeft size={16} />Library</button>
  <span class="spacer"></span>
  <div class="tabs">
    <button class="switch-source" aria-pressed={narrow && readOnly} onclick={() => switchMode('source')}>
      Source
    </button>
    <button aria-pressed={mode === 'notes' && (!narrow || !readOnly)} onclick={() => switchMode('notes')}>
      Notes
    </button>
    <button aria-pressed={mode === 'draft' && (!narrow || !readOnly)} onclick={() => switchMode('draft')}>
      Draft
    </button>
  </div>
  <button
    class="icon"
    title="Focus for ChatGPT"
    aria-label="Focus for ChatGPT"
    onclick={() => focusItem('source', id).catch(fail)}
  >
    <Focus size={16} />
  </button>
  <button
    class="secondary"
    title="Connections"
    aria-label="Connections"
    onclick={() => connections('source', id, projectId)}
  >
    <Link2 size={15} /><span>Connections</span>
  </button>
  {#if source?.attachment_id}
    <button
      class="icon"
      title="Download original"
      aria-label="Download original"
      disabled={!!busy}
      onclick={() => run('Downloading…', () => exportSource(source!))}
    >
      <Download size={16} />
    </button>
  {/if}
</div>
<div
  class={['duet', { reading: readOnly }]}
  bind:this={layout}
  bind:clientWidth={panelWidth}
  style:--split={split + '%'}
>
  <div class="source-pane" bind:this={sourceScroll} role="region" aria-label="Source reader">
    {#if busy}<p class="muted" role="status">{busy}</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if source}
      <div class="top">
        <span class="eyebrow">
          {source.format === 'url'
            ? 'Web link'
            : source.format.toUpperCase() +
              ' · ' +
              (source.size < 1024
                ? source.size + ' B'
                : source.size < 1048576
                  ? (source.size / 1024).toFixed(1) + ' KiB'
                  : (source.size / 1048576).toFixed(2) + ' MiB')}
        </span>
        <h2>{source.title}</h2>
      </div>
      <EntityTags kind="source" {id} {version} {text} />
      {#if source.status === 'pending'}<p role="status" class="notice">
          Indexing locally… {source.page_count || ''}
        </p>{/if}
      {#if source.status === 'failed'}
        <p role="alert" class="notice">
          {source.error || 'Could not read the file.'}
          <button class="secondary" onclick={() => run('Retrying…', retry)} disabled={!!busy}>
            <RefreshCw size={14} />Retry indexing
          </button>
        </p>
      {/if}
      {#if source.url}
        <div class="link">
          {#if native}<span>{source.url}</span>{:else}<a
              href={source.url}
              rel="noopener noreferrer"
              target="_blank"
            >
              {source.url}
            </a>{/if}
          <button class="icon" title="Copy URL" aria-label="Copy URL" onclick={() => copy(source!.url!)}>
            <Copy size={15} />
          </button>
        </div>
        <p class="muted">
          Only the link is saved. Attach a local copy to search the content or add a quotation in a research
          note.
        </p>
        <input type="file" hidden bind:this={file} onchange={attach} />
        <button class="secondary attach" onclick={() => file?.click()} disabled={!!busy}>
          <Paperclip size={15} />Attach file
        </button>
      {:else if source.status === 'unindexed'}
        <p class="muted">The original is stored locally. Download it to open this file type.</p>
      {/if}
      {#if source.page_count > 0}
        <div class="navigate">
          <form
            onsubmit={(e) => {
              e.preventDefault()
              go(field)
            }}
          >
            <button
              type="button"
              class="icon"
              aria-label="Previous page"
              disabled={page <= 1}
              onclick={() => go(page - 1)}
            >
              <ChevronLeft size={17} />
            </button>
            <label>
              {source.format === 'epub' ? 'Section' : label}
              <input
                type="number"
                min="1"
                max={source.page_count}
                bind:value={field}
                onchange={() => go(field)}
              />
            </label>
            <span>of {source.page_count}</span>
            <button
              type="button"
              class="icon"
              aria-label="Next page"
              disabled={page >= source.page_count}
              onclick={() => go(page + 1)}
            >
              <ChevronRight size={17} />
            </button>
          </form>
          <label class="search">
            <Search size={14} /><input
              aria-label="Find in source"
              type="search"
              placeholder="Find in source"
              bind:value={query}
              maxlength="2000"
            />
          </label>
        </div>
        {#if query.trim()}
          <div class="results">
            {#each matches as hit}
              <button
                onclick={() => {
                  go(hit.page)
                  query = ''
                }}
              >
                <strong>{hit.locator}</strong><span>{hit.snippet}</span>
              </button>
            {:else}<p class="muted">No matching passages.</p>{/each}
            <button class="clear" onclick={() => (query = '')}><X size={14} />Close results</button>
          </div>
        {/if}
      {/if}
      <div class={['view', { visual: hasVisual }]}>
        {#if hasVisual}
          <div class="original">
            <Visual {source} {page} {locator} {text} refresh={update} {anchor} onselectquote={setQuote} />
            {#if source.format === 'pptx'}<p class="muted">
                Embedded pictures only. To preserve the slide layout, link a PDF export.
              </p>{/if}
          </div>
        {/if}
        <section>
          <div class="line">
            {#if locator}<h3>{locator}{passage?.speaker ? ' · ' + passage.speaker : ''}</h3>{/if}
            {#if passage}<button
                class="icon"
                title="Copy link to passage"
                aria-label="Copy link to passage"
                onclick={copyLocation}
              >
                <Copy size={15} />
              </button>{/if}
            <button
              class="icon"
              title="Schedule follow-up"
              aria-label="Schedule follow-up"
              onclick={() => followUp(projectId, id, source!.title, clip)}
            >
              <CalendarDays size={16} />
            </button>
            <button
              class="primary"
              disabled={loading}
              onpointerdown={(e) => e.preventDefault()}
              onclick={newNote}
            >
              <NotebookPen size={15} />{selected?.quote ? 'Save quote' : 'New note'}
            </button>
          </div>
          {#if text}
            <p class="muted">Select text to save a quote with its location.</p>
            <div class="words" bind:this={content}>
              {#each spans as span}{#if span.note}<button
                    type="button"
                    title="Open linked note"
                    class={{ current: span.active }}
                    onclick={() => {
                      if (window.getSelection()?.isCollapsed) editNote(span.note!)
                    }}
                  >
                    {span.text}
                  </button>{:else if span.active}<mark class="current">
                    {span.text}
                  </mark>{:else}{span.text}{/if}{/each}
            </div>
            {#if selected?.quote}
              <div class="selection-bar">
                <span class="clip">“{selected.quote}”</span>
                <button class="icon" aria-label="Clear selection" title="Clear selection" onclick={clear}>
                  <X size={14} />
                </button>
              </div>
            {/if}
          {:else if source.status === 'ready'}
            <p class="muted">
              {hasVisual
                ? 'No text was extracted. Run OCR on a visible picture or page to read it locally.'
                : 'This section contains no text.'}
            </p>
          {/if}
        </section>
      </div>
      {#if transcript && cues.length}
        <div class="cues">
          <h3>Next in transcript</h3>
          {#each cues as cue}
            <button onclick={() => go(cue.page)}>
              <small>{cue.locator} {cue.speaker || ''}</small><span>{cue.text}</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if linked.length}
        <div class="related">
          <h3>Connected items</h3>
          {#each linked as item}
            <button onclick={() => navigate(item.kind, item.id, item.locator, projectId)}>
              <Link2 size={14} /><span class="clip">{item.title}</span><small>{item.kind}</small>
            </button>
          {/each}
        </div>
      {/if}
    {:else if loading}<p class="muted">Opening…</p>{/if}
  </div>
  <div
    class="divider"
    role="slider"
    tabindex="0"
    aria-label="Source pane width"
    aria-valuemin="30"
    aria-valuemax="70"
    aria-valuenow={split}
    aria-valuetext={split + '%'}
    onpointerdown={(e) => {
      e.currentTarget.setPointerCapture(e.pointerId)
      resize(e)
    }}
    onpointermove={resize}
    onkeydown={(e) => {
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') {
        e.preventDefault()
        setSplit(e.key === 'Home' ? 30 : e.key === 'End' ? 70 : split + (e.key === 'ArrowLeft' ? -3 : 3))
      }
    }}
    ondblclick={() => setSplit(54)}
  ></div>
  <aside aria-label="Research notebook">
    {#if source}
      <div hidden={mode !== 'notes'} class="note-pane">
        <Notebook
          {source}
          {notes}
          {projectId}
          {clip}
          {jump}
          {clear}
          loading={notesBusy}
          tags={feed?.tags ?? {}}
          bind:filter
          more={!!feed?.next}
          loadMore={() => void loadNotes(true)}
          edit={editNote}
          oncite={cite}
          onsave={changed}
        />
      </div>
      {#if mode === 'draft'}
        <EmbeddedDraft
          {projectId}
          {version}
          initial={draftId}
          selected={(id) => (draftId = id)}
          bind:this={embedded}
          {pending}
          inserted={() => (pending = undefined)}
        />
      {/if}
    {/if}
  </aside>
</div>

<style>
  .toolbar {
    padding: 6px var(--page-gutter);
    border-bottom: 1px solid var(--line);
  }
  .tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    background: var(--paper);
    padding: 3px;
    border-radius: var(--radius);
  }
  .tabs button {
    font-size: 12px;
    font-weight: 550;
    color: var(--muted);
    padding: 6px 9px;
    border-radius: 5px;
  }
  .tabs button[aria-pressed='true'] {
    background: var(--surface);
    box-shadow: 0 1px 4px #0001;
    color: var(--accent);
  }
  .duet {
    display: grid;
    grid-template-columns: clamp(280px, var(--split), calc(100% - 298px)) 8px minmax(0, 1fr);
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .source-pane {
    overflow: auto;
    scrollbar-width: thin;
    overscroll-behavior: contain;
    padding: 0 14px 32px var(--page-gutter);
    container-type: inline-size;
    min-width: 0;
    min-height: 0;
  }
  aside,
  .note-pane {
    min-height: 0;
    min-width: 0;
    height: 100%;
    overflow: hidden;
  }
  .divider {
    background: var(--bg);
    display: grid;
    place-items: center;
    position: relative;
    cursor: col-resize;
    touch-action: none;
    user-select: none;
    border-inline: 1px solid var(--line);
    outline-offset: -2px;
  }
  .divider::before {
    content: '';
    width: 2px;
    height: 36px;
    border-radius: 2px;
    background: var(--control-border);
  }
  .divider:hover::before,
  .divider:focus-visible::before {
    background: var(--accent);
  }
  .switch-source {
    display: none;
  }
  .line h3 {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .line .primary {
    padding: 5px 9px;
  }
  .words button,
  .words mark {
    display: inline;
    white-space: pre-wrap;
    text-align: left;
    font: inherit;
    line-height: inherit;
    color: var(--ink);
    background: color-mix(in srgb, var(--warning) 20%, var(--surface));
    border-bottom: 1px solid var(--warning);
  }
  .words .current,
  .words button:hover {
    background: var(--tint);
    box-shadow: inset 0 -2px var(--accent);
    color: var(--accent);
  }
  .cues {
    margin-top: 16px;
    border-top: 1px solid var(--line);
    padding-top: 10px;
  }
  .cues button {
    padding: 9px 5px;
    display: grid;
    gap: 4px;
    width: 100%;
    text-align: left;
    justify-content: stretch;
    border-bottom: 1px solid var(--line);
    line-height: 1.5;
  }
  .cues button:hover {
    background: var(--hover);
  }
  .cues small {
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }
  .cues span {
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  @container (max-width:719px) {
    .duet {
      display: block;
    }
    .switch-source {
      display: inline-flex;
    }
    .divider,
    .duet.reading aside,
    .duet:not(.reading) .source-pane {
      display: none;
    }
    .source-pane {
      height: 100%;
    }
    .toolbar {
      padding: 5px 9px;
      gap: 4px;
    }
    .toolbar .secondary span {
      display: none;
    }
    .toolbar .secondary {
      padding: 6px;
    }
  }

  @media print {
    .toolbar,
    .divider,
    .source-pane {
      display: none !important;
    }
  }

  .selection-bar {
    padding: 4px 7px;
    margin-top: 8px;
    background: var(--tint);
    color: var(--accent);
    border-radius: var(--radius);
  }
  .selection-bar,
  .toolbar,
  .line,
  .link,
  .navigate,
  form,
  label,
  .related button {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .toolbar,
  .line,
  .navigate {
    flex-wrap: wrap;
  }
  .back {
    font-size: 13px;
    font-weight: 550;
    color: var(--accent);
  }
  .top {
    margin: 12px 0;
    display: flex;
    gap: 9px;
    align-items: baseline;
    flex-wrap: wrap-reverse;
  }
  h2 {
    font-size: 19px;
    font-weight: 610;
    color: var(--heading);
    overflow-wrap: anywhere;
    margin-top: 0;
    order: -1;
  }
  .top .eyebrow {
    margin: 0;
  }
  h3 {
    font-size: 15px;
  }
  .link {
    padding: 8px 10px;
    background: var(--paper);
    border-radius: var(--radius);
    overflow-wrap: anywhere;
    margin: 10px 0;
  }
  .link span,
  .link a {
    flex: 1;
  }
  .attach {
    margin-top: 12px;
  }
  .notice {
    padding: 9px;
    border-radius: var(--radius);
    background: var(--paper);
    color: var(--muted);
    font-size: 13px;
    overflow-wrap: anywhere;
    margin: 10px 0;
  }
  .navigate {
    justify-content: space-between;
    margin: 10px 0;
    font-size: 13px;
    color: var(--muted);
  }
  input,
  .search {
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--ink);
    border-radius: var(--radius);
    padding: 6px 9px;
  }
  input[type='number'] {
    width: 70px;
  }
  .search {
    flex: 1;
    max-width: 320px;
  }
  .search input {
    background: none;
    padding: 0;
    border: 0;
    width: 100%;
    min-width: 0;
  }
  .results {
    display: grid;
    max-height: 240px;
    overflow: auto;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .results button,
  .results p {
    padding: 6px 9px;
    justify-content: flex-start;
    text-align: left;
    font-size: 13px;
  }
  .results span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .results strong {
    flex: none;
  }
  .results button:hover,
  .related button:hover {
    background: var(--hover);
  }
  .view {
    display: grid;
    gap: var(--page-gutter);
    margin-top: 12px;
    align-items: start;
    grid-template-columns: minmax(0, 1fr);
  }
  .view.visual {
    grid-template-columns: minmax(0, 1.15fr) minmax(260px, 1fr);
  }
  .original {
    min-width: 0;
  }
  .original p {
    margin-top: 8px;
    font-size: 12px;
  }
  section {
    min-width: 0;
  }
  .line {
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 8px;
  }
  .words {
    color: var(--ink);
    white-space: pre-wrap;
    font-size: 14px;
    line-height: 1.62;
    margin-top: 12px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .visual .words {
    max-height: 55dvh;
    overflow: auto;
    padding-right: 8px;
  }
  .related {
    border-top: 1px solid var(--line);
    margin-top: 16px;
    padding-top: 12px;
  }
  .related h3 {
    margin-bottom: 8px;
  }
  .related button {
    font-size: 13px;
    justify-content: flex-start;
    padding: 5px 7px;
    max-width: 100%;
    border-radius: 7px;
  }
  .related small {
    color: var(--muted);
  }
  @container (max-width:390px) {
    .toolbar {
      gap: 4px;
    }
    .toolbar .secondary {
      font-size: 12px;
      padding: 5px 7px;
    }
    .top {
      gap: 4px;
    }
    .top h2 {
      font-size: 19px;
    }
  }
  @container (max-width:700px) {
    .view.visual {
      grid-template-columns: minmax(0, 1fr);
    }
    .visual .words {
      max-height: none;
    }
    .search {
      min-width: min(240px, 100%);
      max-width: none;
    }
  }
</style>
