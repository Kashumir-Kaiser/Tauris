<script lang="ts">
  import { untrack } from 'svelte'
  import Dialog from './Dialog.svelte'
  import EntityTrash from './entities/EntityTrash.svelte'
  import {
    CheckCircle2,
    Search,
    Link2,
    Circle,
    Archive,
    ArchiveRestore,
    FileText,
    Pencil,
    Trash2,
    RotateCcw,
    Plus,
    ChevronRight,
    ChevronLeft
  } from './icons'
  import { call, fail, when, type Deadline, type Project } from './api'
  import { connections, type Item } from './project'
  let {
    title,
    project,
    projects = [],
    archive,
    version,
    today,
    open,
    edit,
    setStatus,
    onchanged,
    create
  }: {
    title: string
    project: string
    projects?: Project[]
    archive: boolean
    version: number
    today: string
    open: (id: string) => void
    edit: (d: Deadline) => void
    setStatus: (d: Deadline, status: Deadline['status']) => void
    onchanged: () => void
    create: () => void
  } = $props()
  let creating = $state(false),
    saving = $state(false),
    problem = $state('')
  let documentTitle = $state(''),
    projectId = $state('')
  function newDocument() {
    documentTitle = ''
    projectId = ''
    problem = ''
    creating = true
  }
  async function saveDocument() {
    if (!documentTitle.trim() || saving) return
    saving = true
    try {
      const { id } = await call<{ id: string }>('create_document', {
        title: documentTitle.trim(),
        project_id: projectId || undefined
      })
      creating = false
      open(id)
    } catch (e) {
      problem = e instanceof Error ? e.message : String(e)
    } finally {
      saving = false
    }
  }
  let standalone = $state.raw<Item[]>([])
  let rows = $state.raw<Deadline[]>([]),
    status = $state(untrack(() => (archive ? 'archived' : 'open')))
  let query = $state(''),
    offset = $state(0),
    sort = $state('recent'),
    loading = $state(true)
  $effect(() => {
    const args = { project, query, status, offset, sort, limit: 31 }
    void version
    let stale = false
    loading = true
    const timer = setTimeout(
      async () => {
        try {
          if (args.status === 'standalone') {
            const results = await call<Item[]>('list_items', {
              query: args.query,
              offset: args.offset,
              limit: 31,
              kind: 'document',
              standalone: true
            })
            if (!stale) {
              standalone = results
              rows = []
              if (!results.length && offset) offset = Math.max(0, offset - 30)
            }
            return
          }
          const result = await call<Deadline[]>('list_deadlines', args)
          if (!stale) {
            rows = result
            if (!rows.length && offset) offset = Math.max(0, offset - 30)
          }
        } catch (e) {
          fail(e)
        } finally {
          if (!stale) loading = false
        }
      },
      query ? 120 : 0
    )
    return () => {
      stale = true
      clearTimeout(timer)
    }
  })
</script>

<section>
  <header>
    <h1>{title}</h1>
    {#if !archive}<button class="secondary" onclick={newDocument}><Plus size={14} />New document</button>{/if}
  </header>
  <div class="filters">
    <div class="tabs" role="group" aria-label="Document status">
      {#each archive ? ['archived', 'trashed'] : ['open', 'completed', 'standalone'] as type}
        <button
          aria-pressed={status === type}
          onclick={() => {
            status = type
            offset = 0
          }}
        >
          {(
            {
              archived: 'Archived',
              trashed: 'Trash',
              open: 'Active',
              completed: 'Completed',
              standalone: 'Without a deadline'
            } as Record<string, string>
          )[type]}
        </button>
      {/each}
    </div>
    <div class="list-tools">
      <label class="search">
        <Search size={14} /><input
          type="search"
          aria-label={status === 'trashed' ? 'Filter trash' : 'Filter titles'}
          bind:value={query}
          oninput={() => (offset = 0)}
          placeholder={status === 'trashed' ? 'Find in Trash' : 'Find a document'}
        />
      </label>
      {#if status !== 'standalone'}<select
          aria-label="Sort documents"
          bind:value={sort}
          onchange={() => (offset = 0)}
        >
          <option value="recent">Recently edited</option><option value="due">Due date</option>
        </select>{/if}
    </div>
  </div>
  {#if status === 'trashed'}
    <p class="muted">Items are removed after 30 days and a successful scheduled backup.</p>
    <EntityTrash {query} {version} {onchanged} />
    <h2>Deadlines</h2>
  {/if}
  {#if status === 'standalone'}
    {#each standalone.slice(0, 30) as d (d.id)}
      <div class="doc-item">
        <div class="glyph"><FileText size={15} /></div>
        <button class="text" onclick={() => open(d.id)}>
          <strong class="clip" title={d.title}>{d.title}</strong>
          <small>Updated {new Date(d.updated_at).toLocaleDateString()}</small>
        </button>
        <button
          class="link"
          title="Connections and backlinks"
          aria-label={'Connections for ' + d.title}
          onclick={() => connections('document', d.id, d.project_id || undefined)}
        >
          <Link2 size={15} />Connections
        </button>
      </div>
    {:else}
      {#if !loading}<p class="muted">
          {query ? 'No matching documents' : 'Documents you create without a deadline will appear here.'}
        </p>{/if}
    {/each}
  {:else}
    {#each rows.slice(0, 30) as d (d.id)}
      <div class="doc-item">
        {#if !archive}
          <button
            class="icon"
            title={status === 'open' ? 'Mark complete' : 'Reopen'}
            onclick={() => setStatus(d, status === 'open' ? 'completed' : 'open')}
          >
            {#if status === 'open'}<Circle size={18} />{:else}<CheckCircle2 size={18} />{/if}
          </button>
        {/if}
        <button class="text" disabled={status === 'trashed'} onclick={() => open(d.id)}>
          <strong class="clip" title={d.title}>{d.title}</strong>
          <small class="project">
            <i class="project-tone" style:--project={d.color}></i><span class="clip">{d.project}</span>
          </small>
          <small class="words">{d.word_count.toLocaleString()} words</small>
          <small class="due">{when(d, today)}</small>
        </button>
        {#if !archive}
          <button title="Edit deadline" class="icon" onclick={() => edit(d)}><Pencil size={16} /></button>
          <button title="Archive" class="icon" onclick={() => setStatus(d, 'archived')}>
            <Archive size={16} />
          </button>
        {:else}
          <button title="Restore" class="icon" onclick={() => setStatus(d, 'open')}>
            {#if status === 'trashed'}<RotateCcw size={16} />{:else}<ArchiveRestore size={16} />{/if}
          </button>
        {/if}
        {#if status !== 'trashed'}<button
            class="icon remove"
            title="Move to trash"
            onclick={() => setStatus(d, 'trashed')}
          >
            <Trash2 size={16} />
          </button>{/if}
      </div>
    {:else}
      {#if !loading && status === 'trashed'}
        <p class="muted">{query ? 'No matching deadlines' : 'No deadlines in Trash'}</p>
      {:else if !loading}
        <div class="nothing">
          <FileText size={26} />
          <h2>
            {query
              ? 'No matching documents'
              : status === 'open'
                ? 'No active drafts'
                : 'No ' + status + ' work'}
          </h2>
          {#if !query && status === 'open'}<button class="secondary" onclick={() => create()}>
              <Plus size={15} />New deadline
            </button>{/if}
        </div>
      {/if}
    {/each}
  {/if}
  {#if offset || (status === 'standalone' ? standalone : rows).length > 30}
    <footer>
      <button class="icon" aria-label="Previous" disabled={!offset} onclick={() => (offset -= 30)}>
        <ChevronLeft size={17} />
      </button>{offset / 30 + 1}<button
        class="icon"
        aria-label="Next"
        disabled={(status === 'standalone' ? standalone : rows).length <= 30}
        onclick={() => (offset += 30)}
      >
        <ChevronRight size={17} />
      </button>
    </footer>
  {/if}
</section>

{#if creating}
  <Dialog
    title="New document"
    close={() => {
      if (!saving) creating = false
    }}
  >
    <form
      onsubmit={(e) => {
        e.preventDefault()
        void saveDocument()
      }}
    >
      <label>
        Document title<input
          required
          bind:value={documentTitle}
          maxlength="500"
          placeholder="Enter a title"
        />
      </label>
      <label>
        Project<select bind:value={projectId}>
          <option value="">No project</option>
          {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
      <p class="muted">You can add a deadline from the document later.</p>
      {#if problem}<p role="alert" class="error">{problem}</p>{/if}
      <footer>
        <button type="button" class="secondary" disabled={saving} onclick={() => (creating = false)}>
          Cancel
        </button>
        <button class="primary" disabled={saving || !documentTitle.trim()}>
          {saving ? 'Creating…' : 'Create document'}
        </button>
      </footer>
    </form>
  </Dialog>
{/if}

<style>
  section {
    padding: var(--page-gutter);
    container-type: inline-size;
    max-width: 1440px;
    margin-inline: auto;
  }
  header,
  .filters,
  .tabs,
  .list-tools,
  .doc-item,
  .search,
  .project,
  footer,
  .glyph {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  header,
  .filters {
    justify-content: space-between;
  }
  h1 {
    font-size: var(--page-title);
  }
  .filters {
    margin: 14px 0 3px;
    flex-wrap: wrap;
    border-bottom: 1px solid var(--line);
    padding-bottom: 10px;
  }
  .tabs {
    gap: 2px;
    flex-wrap: wrap;
  }
  .tabs button {
    color: var(--muted);
    font-weight: 520;
    font-size: 13px;
    padding: 5px 9px;
    border-radius: var(--radius);
    min-height: var(--control-height);
  }
  .tabs button:hover,
  .link:hover,
  .doc-item:hover {
    background: var(--hover);
  }
  .tabs button[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent);
  }
  .list-tools {
    min-width: 0;
  }
  .search,
  .list-tools select,
  form input,
  form select {
    background: var(--surface);
    border: 1px solid var(--control-border);
    color: var(--ink);
    font-size: 13px;
    border-radius: var(--radius);
    min-height: var(--control-height);
    padding: 5px 9px;
    min-width: 0;
  }
  .search {
    flex: 1;
    color: var(--muted);
  }
  .search input {
    font-size: 13px;
    padding: 0;
    width: 100%;
    min-width: 0;
    background: none;
    border: none;
    outline: none;
    color: var(--ink);
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .list-tools select {
    width: auto;
  }
  .doc-item {
    border-bottom: 1px solid var(--line);
    padding: 5px 0;
    min-height: 44px;
    gap: 4px;
  }
  .glyph {
    color: var(--muted);
    width: 29px;
    justify-content: center;
    flex: none;
  }
  .text {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(90px, 21%) minmax(90px, 13%) minmax(140px, 20%);
    gap: 8px;
    align-items: center;
    min-width: 0;
    text-align: left;
    flex: 1;
    padding: 4px;
  }
  .text:disabled {
    opacity: 1;
  }
  .glyph + .text {
    grid-template-columns: minmax(0, 1fr) fit-content(160px);
    padding-right: 10px;
  }
  .text:enabled:hover strong {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  strong {
    font-size: 13px;
    font-weight: 550;
    letter-spacing: -0.01em;
  }
  small {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
    min-width: 0;
  }
  .project {
    gap: 6px;
  }
  .project i {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--project-color);
    flex: none;
  }
  .link {
    color: var(--accent);
    font-size: 12px;
    font-weight: 520;
    min-height: var(--control-height);
    padding-inline: 7px;
    border-radius: var(--radius);
  }
  .remove:hover {
    color: var(--danger);
  }
  .nothing {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 46px 0;
    color: var(--muted);
  }
  h2 {
    font-size: 15px;
    color: var(--ink);
  }
  footer {
    justify-content: flex-end;
    margin-top: 14px;
  }
  p {
    margin: 12px 0;
  }
  form label {
    display: block;
    margin-top: 12px;
    font-size: 12px;
    font-weight: 550;
    color: var(--muted);
  }
  form input,
  form select {
    width: 100%;
    display: block;
    margin-top: 4px;
    font-weight: 430;
  }
  @container (max-width:790px) {
    .filters {
      align-items: stretch;
      flex-direction: column;
    }
    .text {
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 1px 9px;
    }
    .project {
      grid-row: 2;
    }
    .due {
      grid-column: 2;
      grid-row: 1;
      max-width: 150px;
      text-align: right;
    }
    .words {
      text-align: right;
    }
  }
  @container (max-width:540px) {
    .tabs button {
      font-size: 12px;
      padding-inline: 7px;
    }
    .doc-item {
      gap: 2px;
    }
    .doc-item .icon {
      width: 26px;
    }
    .text,
    .glyph + .text {
      grid-template-columns: minmax(0, 1fr);
      gap: 1px;
    }
    .words {
      display: none;
    }
    .due {
      grid-column: 1;
      grid-row: 3;
      max-width: none;
      text-align: left;
    }
    .link {
      gap: 4px;
      padding-inline: 3px;
    }
    .list-tools {
      flex-wrap: wrap;
    }
    .search {
      min-width: min(135px, 100%);
    }
  }
</style>
