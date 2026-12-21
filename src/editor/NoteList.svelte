<script lang="ts">
  import { Plus, Quote, Paperclip, Search, NotebookText, FileText, BookOpen } from '../icons'
  import { call } from '../api'
  import { type Note, detail, timestamp, fail } from './research'
  import NoteDialog from './NoteDialog.svelte'

  let {
    deadlineId,
    projectId,
    version,
    oncite,
    onopen,
    onread,
    initialNote
  }: {
    deadlineId?: string
    projectId?: string
    version: number
    oncite?: (note: Note) => void
    onopen?: (id: string, blockId?: string) => void
    initialNote?: string
    onread?: () => void
  } = $props()
  let search = $state('')
  let all = $state(false)
  let notes = $state.raw<Note[]>([])
  let modal = $state<Note | 'create'>()
  let refresh = $state(0)
  let loading = $state(true)
  let hasMore = $state(false)
  const page = 36
  let requestId = 0
  let initialOpened = false
  async function load(append = false) {
    const current = ++requestId
    loading = true
    try {
      const list = await call<Note[]>('list_notes', {
        document_id: all ? undefined : deadlineId,
        project_id: all || deadlineId ? undefined : projectId || undefined,
        query: search,
        limit: page,
        offset: append ? notes.length : 0
      })
      if (current !== requestId) return
      notes = append ? notes.concat(list) : list
      hasMore = list.length === page
      if (initialNote && !initialOpened) {
        initialOpened = true
        const found =
          list.find((n) => n.id === initialNote) ??
          (await call<Note[]>('list_notes', { id: initialNote, limit: 1 }))[0]
        if (current === requestId) modal = found
      }
    } catch (e) {
      fail(e)
    } finally {
      if (current === requestId) loading = false
    }
  }
  $effect(() => {
    void version
    void refresh
    void all
    void deadlineId
    void projectId
    const timer = setTimeout(() => load(), search.length ? 160 : 0)
    return () => {
      requestId++
      clearTimeout(timer)
    }
  })
</script>

<div class={['notebook', { embedded: !!deadlineId }]}>
  <header>
    <h1>Research</h1>
    {#if onread}<button class="secondary" title="Read sources beside notes or drafts" onclick={onread}>
        <BookOpen size={16} />Library
      </button>{/if}
    <button class="primary" onclick={() => (modal = 'create')}><Plus size={16} /> New note</button>
  </header>
  <nav>
    <label class="search">
      <Search size={16} /><input
        type="search"
        aria-label="Search notes"
        placeholder="Search notes…"
        bind:value={search}
      />
    </label>
    {#if deadlineId}
      <select aria-label="Note scope" bind:value={all}>
        <option value={false}>This draft</option>
        <option value={true}>All notes</option>
      </select>
    {/if}
  </nav>
  {#if !notes.length}
    {#if !loading}
      <section class="empty">
        <NotebookText size={25} />
        <strong>{search ? 'No matching notes' : 'Your research starts here'}</strong>
        <p>
          {search
            ? 'Try a different title or phrase.'
            : 'Collect excerpts, files and ideas, then cite them as you write.'}
        </p>
        {#if !search}<button class="secondary" onclick={() => (modal = 'create')}>
            <Plus size={15} /> Add a note
          </button>{/if}
      </section>
    {/if}
  {:else}
    <section class="notes">
      {#each notes as n (n.id)}
        <article>
          <button class="note" onclick={() => (modal = n)}>
            <strong>{n.title}</strong>
            {#if detail(n)}<small class="truncate">{detail(n)}</small>{/if}
            {#if n.quote}
              <span class="quote">“{n.quote}”</span>
            {:else if n.body || n.summary}
              <span class="snippet">{n.body || 'AI summary · ' + n.summary}</span>
            {/if}
            {#if n.tags.length}<small class="tags truncate">
                {n.tags.map((tag) => '#' + tag).join('  ')}
              </small>{/if}
          </button>
          <footer>
            <small>
              {#if n.attachment}<Paperclip size={12} />{/if}{n.actor === 'assistant'
                ? 'ChatGPT · '
                : ''}{timestamp(n.updated_at).split(', ')[0]}
            </small>
            {#if oncite}
              <button onclick={() => oncite?.(n)} title="Insert citation"><Quote size={13} /> Cite</button>
            {:else if n.document_id || n.deadline_id}
              <button onclick={() => onopen?.((n.document_id ?? n.deadline_id)!)}>
                <FileText size={13} /> Open draft
              </button>
            {/if}
          </footer>
        </article>
      {/each}
    </section>
    {#if hasMore}<button class="secondary more" disabled={loading} onclick={() => load(true)}>
        Load more
      </button>{/if}
  {/if}
</div>

{#if modal}
  <NoteDialog
    {deadlineId}
    {projectId}
    note={modal === 'create' ? undefined : modal}
    onclose={() => (modal = undefined)}
    onsaved={() => {
      modal = undefined
      search = ''
      refresh++
    }}
    onopen={onopen
      ? (id, block) => {
          modal = undefined
          onopen?.(id, block)
        }
      : undefined}
    oncite={oncite
      ? (n) => {
          modal = undefined
          oncite?.(n)
        }
      : undefined}
  />
{/if}

<style>
  .search input::placeholder {
    color: var(--muted);
    opacity: 1;
  }
  .notebook {
    max-width: 1440px;
    padding: var(--page-gutter);
    margin: auto;
  }
  .embedded {
    padding: 0;
  }
  header,
  nav,
  .search,
  footer,
  footer button,
  footer small {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  header,
  footer {
    justify-content: space-between;
  }
  header {
    flex-wrap: wrap;
  }
  header h1 {
    flex: 1;
    font-size: var(--page-title);
    margin: 0;
  }
  .embedded h1 {
    font-weight: 600;
    line-height: 1.2;
    font-family: inherit;
    font-size: 14px;
    letter-spacing: -0.025em;
  }
  .embedded header button,
  .embedded .secondary {
    font-size: 12px;
    padding: 5px 8px;
  }
  nav {
    margin: 14px 0;
  }
  .embedded nav {
    flex-direction: column;
    align-items: stretch;
    margin: 12px 0;
  }
  .search,
  select {
    padding: 5px 9px;
    min-height: var(--control-height);
    background: var(--surface);
    color: var(--muted);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    font-size: 13px;
  }
  .search {
    max-width: 380px;
    flex: 1;
    min-width: 0;
  }
  .search:focus-within {
    border-color: var(--accent);
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .search input {
    background: none;
    border: none;
    outline: none;
    padding: 0;
    flex: 1;
    min-width: 0;
    height: 20px;
    font: inherit;
    color: var(--ink);
  }
  select {
    cursor: pointer;
    color: var(--ink);
  }
  option {
    color: var(--ink);
    background: var(--surface);
  }
  .notes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 270px), 1fr));
    gap: 12px;
  }
  .embedded .notes {
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
  }
  article {
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--surface);
    border: 1px solid var(--line);
    padding: 12px 14px;
    border-radius: var(--radius);
    content-visibility: auto;
    contain-intrinsic-size: auto 155px;
  }
  article:hover {
    border-color: var(--control-border);
  }
  .embedded article {
    padding: 10px;
  }
  .note {
    display: flex;
    flex: 1;
    flex-direction: column;
    justify-content: start;
    gap: 5px;
    text-align: left;
    padding: 0;
    overflow-wrap: anywhere;
    align-items: start;
  }
  .note strong {
    font-size: 14px;
    font-weight: 570;
    line-height: 1.35;
    letter-spacing: -0.02em;
  }
  .embedded .note strong {
    font-size: 14px;
  }
  .note span,
  .note strong {
    display: -webkit-box;
    line-clamp: 4;
    -webkit-line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .quote {
    font-size: 13px;
    line-height: 1.5;
    padding-left: 8px;
    border-left: 2px solid var(--control-border);
    margin: 4px 0;
  }
  .snippet {
    font-size: 13px;
    line-height: 1.6;
    color: var(--muted);
  }
  .truncate {
    white-space: nowrap;
    text-overflow: ellipsis;
    overflow: hidden;
    max-width: 100%;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .tags {
    color: var(--accent);
  }
  footer {
    flex-wrap: wrap;
    margin-top: 10px;
    padding-top: 6px;
    border-top: 1px solid var(--line);
  }
  footer button {
    color: var(--accent);
    gap: 5px;
    font-size: 12px;
    font-weight: 600;
    padding: 4px 0;
  }
  footer button:hover {
    text-decoration: underline;
  }
  footer small {
    font-size: 12px;
    gap: 5px;
  }
  .empty {
    padding: 32px 10px;
    text-align: center;
    max-width: 340px;
    margin: 0 auto;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
  }
  .empty strong {
    color: var(--ink);
    display: block;
    margin-top: 10px;
  }
  .empty p {
    margin: 6px 0 16px;
  }
  .more {
    display: flex;
    margin: 20px auto;
  }
</style>
