<script lang="ts">
  import { untrack } from 'svelte'
  import { call, fail, notify, native } from '../api'
  import { connections, focusItem, navigate, type Item } from '../project'
  import {
    ArrowLeft,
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
  import { exportSource, labelFor, uploadSource, type SourcePage, type Match } from './files'
  import Visual from './Visual.svelte'
  import { triggerSources } from './tasks'

  let {
    id,
    projectId,
    initialPage,
    version,
    back,
    changed,
    addNote
  }: {
    id: string
    projectId: string
    initialPage: number
    version: number
    back: () => void
    changed: () => void
    addNote: (source: SourcePage, quote: string, locator: string) => void
  } = $props()

  let page = $state(untrack(() => initialPage)),
    field = $state(untrack(() => initialPage))
  let source = $state.raw<SourcePage>(),
    linked = $state.raw<Item[]>([])
  let error = $state(''),
    loading = $state(true),
    busy = $state(''),
    refresh = $state(0)
  let content = $state<HTMLDivElement>(),
    selection = $state(''),
    file = $state<HTMLInputElement>()
  let query = $state(''),
    matches = $state.raw<Match[]>([])
  const passage = $derived(source?.pages[0]?.page === page ? source.pages[0] : undefined)
  const text = $derived(passage?.text ?? '')
  const locator = $derived(passage?.locator ?? '')
  const hasVisual = $derived(!!source && ['pdf', 'pptx', 'png', 'jpg'].includes(source.format))
  const label = $derived(source ? labelFor(source.format) : 'Page')
  function go(n: number) {
    if (!source) return
    field = page = Math.min(Math.max(1, Math.trunc(n) || 1), source.page_count || 1)
    selection = ''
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
    const selected = window.getSelection()
    if (
      selected &&
      !selected.isCollapsed &&
      content?.contains(selected.anchorNode) &&
      content.contains(selected.focusNode)
    ) {
      selection = selected.toString().trim()
    } else selection = ''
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
  <button
    class="icon"
    title="Focus for ChatGPT"
    aria-label="Focus for ChatGPT"
    onclick={() => focusItem('source', id).catch(fail)}
  >
    <Focus size={16} />
  </button>
  <button class="secondary" onclick={() => connections('source', id, projectId)}>
    <Link2 size={15} />Connections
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
{#if busy}<p class="muted" role="status">{busy}</p>{/if}
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if source}
  <div class="top">
    <span class="eyebrow">
      {source.format === 'url'
        ? 'Web link'
        : source.format.toUpperCase() + ' · ' + (source.size / 1048576).toFixed(2) + ' MiB'}
    </span>
    <h2>{source.title}</h2>
  </div>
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
      Only the link is saved. Attach a local copy to search the content or add a quotation in a research note.
    </p>
    <input type="file" hidden bind:this={file} onchange={attach} />
    <button class="secondary attach" onclick={() => file?.click()} disabled={!!busy}>
      <Paperclip size={15} />Attach file
    </button>
  {:else if source.status === 'unindexed'}
    <p class="muted">The original is stored locally. Download it to open this file type.</p>
  {/if}
  {#if source.page_count > 1}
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
        <Visual {source} {page} {locator} {text} refresh={update} />
        {#if source.format === 'pptx'}<p class="muted">
            Embedded pictures only. To preserve the slide layout, link a PDF export.
          </p>{/if}
      </div>
    {/if}
    <section>
      <div class="line">
        {#if locator}<h3>{locator}</h3>{/if}
        <button
          class="primary"
          disabled={loading}
          onpointerdown={(e) => e.preventDefault()}
          onclick={() => addNote(source!, selection, locator)}
        >
          <NotebookPen size={15} />{selection ? 'Save quote' : 'New note'}
        </button>
      </div>
      {#if text}
        <p class="muted">Select text to save a quote with its location.</p>
        <div class="words" bind:this={content}>{text}</div>
      {:else if source.status === 'ready'}
        <p class="muted">
          {hasVisual
            ? 'No text was extracted. Run OCR on a visible picture or page to read it locally.'
            : 'This section contains no text.'}
        </p>
      {/if}
    </section>
  </div>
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

<style>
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
    font-size: var(--page-title);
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
