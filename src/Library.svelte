<script lang="ts">
  import { untrack } from 'svelte'
  import {
    CheckCircle2,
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
  import { call, fail, when, type Deadline } from './api'
  import { connections, type Item } from './project'
  let {
    title,
    project,
    archive,
    version,
    today,
    open,
    edit,
    setStatus,
    create
  }: {
    title: string
    project: string
    archive: boolean
    version: number
    today: string
    open: (id: string) => void
    edit: (d: Deadline) => void
    setStatus: (d: Deadline, status: Deadline['status']) => void
    create: () => void
  } = $props()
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
  <h1>{title}</h1>
  <div class="filters">
    {#each archive ? ['archived', 'trashed'] : ['open', 'completed', 'standalone'] as type}
      <button
        class={{ active: status === type }}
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
    <div class="spacer"></div>
    <div class="list-tools">
      <input
        type="search"
        aria-label="Filter titles"
        bind:value={query}
        oninput={() => (offset = 0)}
        placeholder="Find a document"
      />
      {#if status !== 'standalone'}<select
          aria-label="Sort documents"
          bind:value={sort}
          onchange={() => (offset = 0)}
        >
          <option value="recent">Recently edited</option><option value="due">Due date</option>
        </select>{/if}
    </div>
  </div>
  {#if status === 'trashed'}<p class="muted">
      Items in the trash are permanently removed after 30 days.
    </p>{/if}
  {#if status === 'standalone'}
    {#each standalone.slice(0, 30) as d (d.id)}
      <div class="doc-item">
        <FileText size={17} />
        <button class="text" onclick={() => open(d.id)}>
          <strong class="clip">{d.title}</strong><small>
            Updated {new Date(d.updated_at).toLocaleDateString()}
          </small>
        </button>
        <button class="secondary" onclick={() => connections('document', d.id, d.project_id || undefined)}>
          Connections
        </button>
      </div>
    {:else}
      {#if !loading}<p class="muted">
          {query ? 'No matching documents' : 'Create a document without a deadline in Projects.'}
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
          <strong class="clip">{d.title}</strong>
          <small>
            <span class="project-tone" style:--project={d.color}></span>{d.project} · {d.word_count.toLocaleString()}
            words · {when(d, today)}
          </small>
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
            class="icon"
            title="Move to trash"
            onclick={() => setStatus(d, 'trashed')}
          >
            <Trash2 size={16} />
          </button>{/if}
      </div>
    {:else}
      {#if !loading}
        <div class="nothing">
          <FileText size={26} />
          <h2>
            {query
              ? 'No matching documents'
              : status === 'open'
                ? 'No active drafts'
                : status === 'trashed'
                  ? 'Trash is empty'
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

<style>
  section {
    max-width: 1200px;
    margin: auto;
    padding: 34px clamp(20px, 4vw, 64px);
  }
  .filters,
  .list-tools,
  .doc-item,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .filters {
    margin: 26px 0 13px;
    flex-wrap: wrap;
    border-bottom: 1px solid var(--line);
    padding-bottom: 15px;
  }
  .filters button {
    color: var(--muted);
    font-size: 13px;
    padding: 7px 12px;
    border-radius: 8px;
    font-weight: 540;
  }
  .filters button:hover {
    background: var(--hover);
    color: var(--ink);
  }
  .filters button.active {
    background: var(--tint);
    color: var(--accent);
  }
  .list-tools {
    flex-wrap: wrap;
  }
  .list-tools :is(input, select) {
    font-size: 13px;
    padding: 7px 10px;
    background: var(--surface);
    width: auto;
    flex: 1;
    min-width: 128px;
  }
  .doc-item {
    border-bottom: 1px solid var(--line);
    padding: 14px 0;
    gap: 5px;
  }
  .text {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    flex: 1;
    min-width: 0;
    text-align: left;
    padding-left: 6px;
  }
  .text:disabled {
    opacity: 1;
  }
  small span {
    background: var(--project-color);
  }
  .text:enabled:hover strong {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  strong {
    font-size: 15px;
    font-weight: 570;
  }
  small {
    font-size: 12px;
    color: var(--muted);
  }
  small span {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    margin-right: 6px;
  }
  .nothing {
    display: flex;
    flex-flow: column;
    align-items: center;
    gap: 18px;
    padding: 90px 0;
    color: var(--muted);
  }
  footer {
    justify-content: flex-end;
    margin-top: 15px;
  }
</style>
