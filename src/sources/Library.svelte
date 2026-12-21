<script lang="ts">
  import { call, fail, notify, type Project, decodeAnchor, type SourceAnchor } from '../api'
  import { connections, navigate, type Target } from '../project'
  import {
    Search,
    Link2,
    NotebookPen,
    BookOpen,
    FileText,
    Paperclip,
    ChevronRight,
    Quote,
    ChevronLeft
  } from '../icons'
  import Transcript from '@lucide/svelte/icons/audio-lines'
  import Upload from '@lucide/svelte/icons/upload'
  import Presentation from '@lucide/svelte/icons/presentation'
  import Image from '@lucide/svelte/icons/image'
  import Dialog from '../Dialog.svelte'
  import NoteDialog from '../editor/NoteDialog.svelte'
  import { type Note, detail } from '../editor/research'
  import { uploadSource, uploadTranscript, pageFor, type SourcePage, type Source, type Match } from './files'
  import { triggerSources } from './tasks'
  import Reader from './Reader.svelte'

  let {
    project,
    version,
    target,
    onchanged
  }: { project: Project; version: number; target?: Target; onchanged?: () => void } = $props()
  let sources = $state.raw<Source[]>([]),
    notes = $state.raw<Note[]>([]),
    matches = $state.raw<Match[]>([])
  let term = $state(''),
    loading = $state(true),
    busy = $state(''),
    revision = $state(0)
  let file = $state<HTMLInputElement>(),
    offset = $state(0)
  const limit = 36
  const more = $derived(Math.max(sources.length, notes.length, matches.length) >= limit)
  let chosen = $state<{ id: string; page?: number; anchor?: SourceAnchor }>()
  let reader = $state<Reader>()
  export async function flush() {
    await reader?.flush()
  }
  let pasting = $state(false),
    transcript = $state(''),
    transcriptTitle = $state('')
  async function paste(e: SubmitEvent) {
    e.preventDefault()
    if (busy || !transcript.trim() || !transcriptTitle.trim()) return
    busy = 'Saving transcript…'
    try {
      const source = await uploadTranscript(transcript, transcriptTitle.trim(), projectId)
      triggerSources()
      pasting = false
      transcript = ''
      transcriptTitle = ''
      open(source.id)
      changed()
    } catch (e) {
      problem = String(e)
    } finally {
      busy = ''
    }
  }
  let adding = $state(false),
    url = $state(''),
    title = $state(''),
    problem = $state('')
  type Edit = { note?: Note; source?: SourcePage; locator?: string; quote?: string; anchor?: SourceAnchor }
  let edit = $state<Edit>()
  const projectId = $derived(project.id)
  const date = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' })
  function changed() {
    revision++
    onchanged?.()
  }
  function open(id: string, page?: number, anchor?: SourceAnchor) {
    chosen = { id, page, anchor }
  }
  function status(source: Source) {
    const extra =
      source.status === 'pending'
        ? 'Indexing…'
        : source.status === 'failed'
          ? 'Indexing failed'
          : source.page_count > 0
            ? source.page_count +
              ' ' +
              (source.format === 'pptx' ? 'slide' : source.format === 'pdf' ? 'page' : 'section') +
              (source.page_count === 1 ? '' : 's')
            : ''
    return [source.format.toUpperCase(), extra].filter(Boolean).join(' · ')
  }
  $effect(() => {
    const id = target?.id,
      kind = target?.kind,
      locator = target?.locator,
      scope = projectId
    if (!id) return
    if (kind === 'source') {
      const anchor = decodeAnchor(locator)
      open(id, anchor?.page ?? (locator ? pageFor(locator) : undefined), anchor)
      return
    }
    if (kind === 'note') {
      let current = true
      void call<Note[]>('list_notes', { project_id: scope, id, limit: 1 })
        .then(([note]) => {
          if (current && note) edit = { note }
        })
        .catch(fail)
      return () => {
        current = false
      }
    }
  })
  $effect(() => {
    if (chosen) return
    void revision
    void version
    const query = term.trim()
    const args = { project_id: projectId, query, limit, offset }
    loading = true
    let active = true
    const timer = setTimeout(
      async () => {
        try {
          const [files, entries, hits] = await Promise.all([
            call<Source[]>('list_sources', args),
            call<Note[]>('list_notes', args),
            query ? call<Match[]>('search_sources', args) : []
          ])
          if (active) {
            sources = files
            notes = entries
            matches = hits
          }
        } catch (e) {
          if (active) fail(e)
        } finally {
          if (active) loading = false
        }
      },
      query ? 150 : 0
    )
    return () => {
      active = false
      clearTimeout(timer)
    }
  })
  $effect(() => {
    if (chosen || !sources.some((s) => s.status === 'pending')) return
    const timer = setTimeout(() => revision++, 1400)
    return () => clearTimeout(timer)
  })
  async function upload(files: File[]) {
    if (!files.length || busy) return
    const scope = projectId
    let saved = 0
    busy = 'Preparing…'
    for (const input of files) {
      try {
        busy = input.name
        await uploadSource(input, scope, (percent) => (busy = input.name + ' · ' + percent + '%'))
        saved++
        triggerSources()
      } catch (e) {
        fail(e)
      }
    }
    busy = ''
    if (saved) {
      term = ''
      offset = 0
      changed()
      if (saved === files.length)
        notify(saved === 1 ? 'File added to library' : saved + ' files added to library')
    }
  }
  async function link(e: SubmitEvent) {
    e.preventDefault()
    if (!url.trim() || busy) return
    busy = 'Saving…'
    try {
      const saved = await call<Source>('create_source', {
        project_id: projectId,
        url: url.trim(),
        title: title.trim() || new URL(url).hostname
      })
      adding = false
      title = ''
      url = ''
      open(saved.id)
      changed()
    } catch (e) {
      problem = e instanceof Error ? e.message : String(e)
    } finally {
      busy = ''
    }
  }
  function savedNote() {
    reader?.clear()
    edit = undefined
    changed()
  }
</script>

<div class={['library', { reading: !!chosen }]}>
  {#if chosen}
    {#key chosen.id}
      <Reader
        bind:this={reader}
        initialAnchor={chosen.anchor}
        id={chosen.id}
        initialPage={chosen.page}
        {projectId}
        {changed}
        version={version + revision}
        back={() =>
          flush()
            .then(() => (chosen = undefined))
            .catch(fail)}
        editNote={(note) => (edit = { note })}
        addNote={(source, quote, locator, anchor) => (edit = { source, quote, locator, anchor })}
      />
    {/key}
  {:else}
    <div class="toolbar">
      <label class="search">
        <Search size={16} /><input
          aria-label="Search library"
          type="search"
          placeholder="Search files, passages and notes"
          maxlength="2000"
          bind:value={term}
          oninput={() => (offset = 0)}
        />
      </label>
      <div class="actions">
        <button class="secondary" onclick={() => (edit = {})}><NotebookPen size={15} />New note</button>
        <button
          class="secondary"
          onclick={() => {
            problem = ''
            adding = true
          }}
        >
          <Link2 size={15} />Add link
        </button>
        <button
          class="secondary"
          onclick={() => {
            pasting = true
            problem = ''
          }}
        >
          <Transcript size={15} />Paste transcript
        </button>
        <input
          type="file"
          hidden
          multiple
          bind:this={file}
          onchange={() => {
            const files = Array.from(file?.files ?? [])
            if (file) file.value = ''
            void upload(files)
          }}
        />
        <button class="primary" disabled={!!busy} onclick={() => file?.click()}>
          <Upload size={15} />Upload files
        </button>
      </div>
    </div>
    {#if busy}<p class="muted clip" role="status">{busy}</p>{/if}
    {#if matches.length}
      <section>
        <h2>Matching passages</h2>
        <div class="list">
          {#each matches as hit}
            <button class="hit" onclick={() => open(hit.id, hit.page)}>
              <strong class="clip">{hit.title} · {hit.locator}</strong><span>{hit.snippet}</span>
            </button>
          {/each}
        </div>
      </section>
    {/if}
    {#if sources.length}
      <section>
        <h2>Files and links</h2>
        <div class="list">
          {#each sources as source (source.id)}
            {const Icon = $derived(
              source.url
                ? Link2
                : source.format === 'pptx'
                  ? Presentation
                  : source.format === 'pdf' || source.format === 'epub'
                    ? BookOpen
                    : ['jpg', 'png'].includes(source.format)
                      ? Image
                      : FileText
            )}
            <div class="row">
              <button class="item" title={source.title} onclick={() => open(source.id)}>
                <span class="glyph" data-format={source.format}><Icon size={16} /></span>
                <span class="info">
                  <strong class="clip">{source.title}</strong>
                  <span class={['clip', 'meta', { error: source.status === 'failed' }]}>
                    {source.url || status(source)}
                  </span>
                </span>
                <time>{date.format(new Date(source.updated_at))}</time>
              </button>
              <button
                class="icon"
                title="Connections"
                aria-label={'Connections for ' + source.title}
                onclick={() => connections('source', source.id, projectId)}
              >
                <Link2 size={15} />
              </button>
              <button class="icon" aria-label={'Open ' + source.title} onclick={() => open(source.id)}>
                <ChevronRight size={15} />
              </button>
            </div>
          {/each}
        </div>
        <p class="hint">PDF, EPUB, PPTX, SRT, VTT, plain text and pictures · Up to 256 MiB per file</p>
      </section>
    {/if}
    {#if notes.length}
      <section>
        <h2>Research notes</h2>
        <div class="notes">
          {#each notes as note (note.id)}
            <div class="card">
              <div class="heading">
                <NotebookPen size={16} />
                <button class="clip" onclick={() => (edit = { note })}>
                  <strong class="clip">{note.title}</strong>
                </button>
                <button
                  class="icon"
                  title="Connections"
                  aria-label={'Connections for ' + note.title}
                  onclick={() => connections('note', note.id, projectId)}
                >
                  <Link2 size={15} />
                </button>
              </div>
              <button class="body" onclick={() => (edit = { note })}>
                {#if note.quote}<Quote size={13} />{:else if note.attachment}<Paperclip size={14} />{/if}
                <span>
                  {note.quote ||
                    note.body ||
                    note.summary ||
                    note.url ||
                    note.attachment?.name ||
                    'Open note'}
                </span>
                <small class="clip">{detail(note) || date.format(new Date(note.updated_at))}</small>
              </button>
            </div>
          {/each}
        </div>
      </section>
    {/if}
    {#if !sources.length && !notes.length && !matches.length}
      {#if loading}<p class="muted" role="status">Loading library…</p>
      {:else if term.trim() || offset}<p class="muted">No matching items.</p>
      {:else}
        <section class="empty">
          <span class="glyph"><BookOpen size={19} /></span>
          <h2>Build your research library</h2>
          <p>
            Keep books, slides, pictures and links with this project. Search a passage and save it as a quote
            in a research note.
          </p>
          <button class="secondary" disabled={!!busy} onclick={() => file?.click()}>Choose files</button>
          <p class="hint">PDF, EPUB, PPTX, SRT, VTT, TXT, Markdown, PNG and JPEG · Up to 256 MiB each</p>
        </section>
      {/if}
    {/if}
    {#if more || offset}
      <div class="pagination">
        <button
          class="icon"
          disabled={!offset || loading}
          aria-label="Previous results"
          onclick={() => (offset -= limit)}
        >
          <ChevronLeft size={16} />
        </button>
        Page {offset / limit + 1}
        <button
          class="icon"
          disabled={!more || loading}
          aria-label="Next results"
          onclick={() => (offset += limit)}
        >
          <ChevronRight size={16} />
        </button>
      </div>
    {/if}
  {/if}
</div>
{#if pasting}
  <Dialog title="Paste transcript" close={() => (pasting = false)}>
    <form onsubmit={paste}>
      <label>
        Transcript title<input
          required
          maxlength="160"
          placeholder="Earnings call, Q3"
          bind:value={transcriptTitle}
        />
      </label>
      <label>
        Transcript text<textarea
          required
          rows="9"
          bind:value={transcript}
          placeholder="00:01:12 Analyst: What changed this quarter?"></textarea>
      </label>
      <p class="muted">
        Paste plain text, SRT or WebVTT. Keep timecodes and speaker labels to link notes to the original
        discussion.
      </p>
      {#if problem}<p role="alert" class="error">{problem}</p>{/if}
      <button class="primary" disabled={!!busy || !transcript.trim() || !transcriptTitle.trim()}>
        Save transcript
      </button>
    </form>
  </Dialog>
{/if}
{#if adding}
  <Dialog title="Add link" close={() => (adding = false)}>
    <form onsubmit={link}>
      <label>
        Web address<input required type="url" placeholder="https://…" maxlength="8192" bind:value={url} />
      </label>
      <label>Title<input placeholder="Use the website name" maxlength="500" bind:value={title} /></label>
      <p class="muted">Save the address locally, then attach a file or add a note with a quotation.</p>
      {#if problem}<p role="alert" class="error">{problem}</p>{/if}
      <button class="primary" disabled={!url.trim() || !!busy}>Save link</button>
    </form>
  </Dialog>
{/if}
{#if edit}
  <NoteDialog
    {projectId}
    note={edit.note}
    prefill={edit.source
      ? {
          title: edit.source.title,
          quote: edit.quote,
          url: edit.source.url ?? undefined,
          locator: edit.locator,
          source_id: edit.source.id,
          source_anchor: edit.anchor,
          source_page: edit.source.pages[0]?.text ? edit.source.pages[0].page : undefined
        }
      : undefined}
    onclose={() => (edit = undefined)}
    onsaved={savedNote}
    onopen={(id, block) => {
      edit = undefined
      navigate('document', id, block, projectId)
    }}
  />
{/if}

<style>
  .library.reading {
    padding: 0;
    height: 100%;
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .actions {
    flex-wrap: wrap;
  }
  form textarea {
    width: 100%;
    min-width: 0;
    resize: vertical;
    line-height: 1.5;
    padding: 8px;
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
  }
  .library {
    padding: 12px var(--page-gutter) 28px;
    container-type: inline-size;
    font-size: 13px;
    margin: auto;
  }
  .toolbar,
  .actions,
  .search,
  .row,
  .heading,
  .pagination {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .toolbar {
    justify-content: space-between;
    flex-wrap: wrap;
    margin-bottom: 13px;
    gap: 8px;
  }
  .search {
    border: 1px solid var(--control-border);
    background: var(--surface);
    border-radius: var(--radius);
    padding: 5px 9px;
    min-height: var(--control-height);
    color: var(--muted);
    flex: 1 1 235px;
    max-width: 420px;
  }
  .search input {
    border: none;
    background: transparent;
    min-width: 0;
    width: 100%;
    padding: 0;
    font-size: 13px;
    color: var(--ink);
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
  }
  .search input:focus {
    outline: none;
  }
  .actions {
    flex-wrap: wrap;
  }
  h2 {
    font-size: 15px;
    margin-bottom: 8px;
    color: var(--heading);
  }
  section + section {
    margin-top: 18px;
  }
  .list,
  .card,
  .empty {
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .row {
    padding: 3px 7px 3px 10px;
    gap: 2px;
  }
  .row + .row,
  .hit + .hit {
    border-top: 1px solid var(--line);
  }
  .row:hover,
  .hit:hover,
  .card:hover {
    background: var(--hover);
  }
  .row:first-child,
  .hit:first-child {
    border-radius: var(--radius) var(--radius) 0 0;
  }
  .row:last-child,
  .hit:last-child {
    border-radius: 0 0 var(--radius) var(--radius);
  }
  .item {
    justify-content: flex-start;
    gap: 9px;
    text-align: left;
    min-width: 0;
    flex: 1;
    padding: 3px 5px 3px 0;
  }
  .info {
    display: grid;
    gap: 0;
    min-width: 0;
    flex: 1;
  }
  strong {
    font-size: 13px;
    font-weight: 560;
  }
  .meta,
  time,
  small,
  .hint {
    font-size: 12px;
    color: var(--muted);
  }
  .meta.error {
    color: var(--danger);
  }
  time {
    flex: none;
    margin-right: 10px;
  }
  .glyph {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius);
    color: var(--accent);
    background: var(--tint);
    flex: none;
  }
  .glyph[data-format='pptx'] {
    color: var(--warning);
    background: color-mix(in srgb, var(--warning) 10%, var(--surface));
  }
  .glyph[data-format='url'],
  .glyph[data-format='jpg'],
  .glyph[data-format='png'] {
    color: var(--violet);
    background: color-mix(in srgb, var(--violet) 10%, var(--surface));
  }
  .hint {
    margin-top: 10px;
  }
  .hit {
    width: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    text-align: left;
    padding: 8px 11px;
    gap: 5px;
  }
  .hit span {
    font-size: 13px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .notes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(265px, 100%), 1fr));
    gap: 9px;
  }
  .card {
    padding: 7px 11px 9px;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .heading {
    color: var(--accent);
  }
  .heading button:first-of-type {
    flex: 1;
    justify-content: flex-start;
    color: var(--ink);
  }
  .body {
    display: block;
    text-align: left;
    margin-top: 3px;
    flex: 1;
    width: 100%;
    overflow-wrap: anywhere;
  }
  .body :global(svg) {
    float: left;
    color: var(--muted);
    margin: 3px 6px 0 0;
  }
  .body span {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 13px;
    line-height: 1.5;
  }
  .body small {
    display: block;
    margin-top: 7px;
  }
  .empty {
    text-align: center;
    padding: clamp(20px, 4cqw, 42px) 15px;
    border-style: dashed;
    background: color-mix(in srgb, var(--surface) 45%, var(--bg));
  }
  .empty .glyph {
    margin: 0 auto 11px;
    width: 36px;
    height: 36px;
    border-radius: var(--radius);
  }
  .empty h2 {
    font-size: 17px;
    font-weight: 600;
  }
  .empty p {
    max-width: 435px;
    margin: auto;
    color: var(--muted);
  }
  .empty button {
    margin: 13px auto;
  }
  .pagination {
    margin: 18px auto;
    justify-content: center;
    font-size: 12px;
    color: var(--muted);
  }
  form,
  form label {
    display: grid;
    gap: 11px;
  }
  form label {
    font-size: 13px;
    font-weight: 540;
    gap: 6px;
  }
  form input {
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg);
    padding: 6px 9px;
    min-width: 0;
  }
  form button {
    justify-self: end;
  }
  @container (min-width:621px) {
    .info {
      grid-template-columns: minmax(0, 1fr) minmax(145px, 33%);
      gap: 12px;
      align-items: center;
    }
    time {
      font-variant-numeric: tabular-nums;
      width: 100px;
      text-align: right;
    }
  }
  @container (max-width:620px) {
    time {
      display: none;
    }
    .search {
      max-width: none;
      flex-basis: 100%;
    }
    .actions {
      gap: 5px;
    }
    .actions button {
      font-size: 12px;
      padding: 5px 7px;
      gap: 4px;
    }
    .row {
      padding-left: 10px;
    }
    .item {
      gap: 8px;
    }
  }
</style>
