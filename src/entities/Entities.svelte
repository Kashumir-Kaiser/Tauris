<script lang="ts">
  import { call, type Project } from '../api'
  import { navigate } from '../project'
  import { Search, ChevronLeft, ChevronRight, PencilLine, Plus, Trash2 } from '../icons'
  import Tag from '@lucide/svelte/icons/tag'
  import { categories, entityToken, type Entity } from './model'
  import EntityForm from './EntityForm.svelte'
  import EntityDelete from './EntityDelete.svelte'
  import More from '../editor/More.svelte'
  import EntityDetail from './EntityDetail.svelte'
  import { dateLabel } from '../projects/items'
  let {
    version,
    projects,
    id,
    onchanged
  }: { version: number; projects: Project[]; id?: string; onchanged: () => void } = $props()
  const size = 40
  let search = $state<HTMLInputElement>()
  let refocus = $state(false)
  let deleting = $state.raw<Entity>()
  let editing = $state.raw<Entity>()
  let rows = $state.raw<Entity[]>([]),
    query = $state(''),
    kind = $state(''),
    error = $state(''),
    offset = $state(0),
    creating = $state(false),
    loading = $state(true)
  $effect(() => {
    if (id) return
    void version
    const args = { query: query.trim(), kind: kind || undefined, offset, limit: size + 1 }
    let stale = false
    loading = true
    error = ''
    const timer = setTimeout(
      async () => {
        try {
          const result = await call<Entity[]>('search_entities', args)
          if (stale) return
          if (!result.length && args.offset) offset = Math.max(0, args.offset - size)
          else rows = result
        } catch (e) {
          if (!stale) error = String(e)
        } finally {
          if (!stale) loading = false
        }
      },
      args.query ? 115 : 0
    )
    return () => {
      stale = true
      clearTimeout(timer)
    }
  })
  function saved(e: Entity) {
    creating = false
    onchanged()
    if (!editing) navigate('entity', e.id)
    editing = undefined
  }
  function deleted() {
    refocus = true
    if (id) navigate('entity', '')
  }
  $effect(() => {
    if (refocus && search) {
      search.focus()
      refocus = false
    }
  })
</script>

<div class="entities">
  {#if id}
    {#key id}<EntityDetail
        {id}
        {version}
        {projects}
        {onchanged}
        ondelete={(entity) => (deleting = entity)}
      />{/key}
  {:else}
    <header>
      <h1>Entities</h1>
      <button class="primary" onclick={() => (creating = true)}><Plus size={15} />New entity</button>
    </header>
    <div class="tools">
      <label>
        <Search size={15} /><input
          bind:this={search}
          type="search"
          placeholder="Name, alias or $ticker"
          aria-label="Search entities"
          bind:value={query}
          oninput={() => (offset = 0)}
          onkeydown={(e) => {
            if (e.key === 'Enter' && !loading && !error && rows.length === 1) navigate('entity', rows[0].id)
          }}
        />
      </label>
      <select aria-label="Filter entities" bind:value={kind} onchange={() => (offset = 0)}>
        <option value="">All types</option>
        {#each Object.entries(categories) as [value, title]}<option {value}>{title}</option>{/each}
      </select>
    </div>
    {#if error}<p role="alert" class="error">{error}</p>
    {:else if !rows.length && loading}<p class="muted">Loading entities…</p>
    {:else if !rows.length}
      <div class="empty">
        <Tag size={23} />
        {#if query || kind}
          <h2>No matching entities</h2>
          <button
            class="secondary"
            onclick={() => {
              query = ''
              kind = ''
              offset = 0
            }}
          >
            Clear filters
          </button>
        {:else}
          <h2>Connect research across projects</h2>
          <p>
            Add a ticker, sector, macro indicator, counterparty or topic. Mention it with <b>$AAPL</b> or
            <b>@Inflation</b> to collect related work here.
          </p>
        {/if}
      </div>
    {:else}
      <div class="row head">
        <span>Name</span><span>Type</span><span>Mention</span><span class="date">Updated</span>
      </div>
      <div aria-busy={loading}>
        {#each rows.slice(0, size) as entity (entity.id)}
          <div class="row result">
            <span>
              <button
                onclick={() => navigate('entity', entity.id)}
                aria-label={'Open entity ' + entity.name}
                aria-describedby={'mention-' + entity.id}
                title={entity.name + ' · ' + entityToken(entity)}
              >
                {entity.name}
              </button>
              {#if entity.aliases.length}<small>
                  {entity.aliases.join(' · ')}
                </small>{/if}
            </span>
            <span>{categories[entity.kind]}</span>
            <b id={'mention-' + entity.id}>{entityToken(entity)}</b>
            <span class="date">{dateLabel(entity.updated_at)}</span>
            <div class="entity-actions">
              <More
                label={'Actions for ' + entity.name}
                actions={[
                  { name: 'Edit entity', icon: PencilLine, run: () => (editing = entity) },
                  { name: 'Delete entity', icon: Trash2, run: () => (deleting = entity) }
                ]}
              />
            </div>
          </div>
        {/each}
      </div>
    {/if}
    {#if offset || rows.length > size}
      <footer>
        <button
          class="icon"
          aria-label="Previous entities"
          disabled={!offset || loading}
          onclick={() => (offset -= size)}
        >
          <ChevronLeft size={15} />
        </button>Page {offset / size + 1}<button
          class="icon"
          aria-label="Next entities"
          disabled={rows.length <= size || loading}
          onclick={() => (offset += size)}
        >
          <ChevronRight size={15} />
        </button>
      </footer>
    {/if}
    {#if creating || editing}
      <EntityForm
        entity={editing}
        {query}
        {projects}
        onclose={() => {
          creating = false
          editing = undefined
        }}
        onsaved={saved}
      />
    {/if}
  {/if}
</div>
{#if deleting}
  <EntityDelete entity={deleting} onclose={() => (deleting = undefined)} ondeleted={deleted} {onchanged} />
{/if}

<style>
  .entities {
    container-type: inline-size;
    max-width: 1240px;
    margin: auto;
    padding: 18px var(--page-gutter) 40px;
    font-size: 13px;
  }
  header,
  .tools,
  label,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  header {
    justify-content: space-between;
  }
  .tools {
    margin: 16px 0 10px;
  }
  label,
  select {
    color: var(--muted);
    padding: 5px 8px;
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    min-height: var(--control-height);
  }
  label {
    flex: 1;
    max-width: 420px;
  }
  label:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  input {
    border: 0;
    min-width: 0;
    flex: 1;
    padding: 0;
    color: var(--ink);
    outline: 0;
    background: transparent;
  }
  select {
    max-width: 40%;
    color: var(--ink);
  }
  .row {
    display: grid;
    width: 100%;
    grid-template-columns: minmax(0, 2fr) minmax(112px, 1fr) minmax(0, 1.25fr) 100px 32px;
    align-items: center;
    gap: 16px;
    color: var(--muted);
    padding: 6px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    min-height: 45px;
  }
  .row span,
  small,
  .result button,
  b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row .date {
    text-align: right;
  }
  b {
    color: var(--accent);
    font-weight: 550;
  }
  .result button,
  small {
    display: block;
  }
  .entity-actions {
    position: relative;
    --popup-width: 166px;
  }
  .result {
    position: relative;
  }
  .result button {
    width: 100%;
    min-height: 24px;
    text-align: left;
    font-weight: 550;
    color: var(--ink);
  }
  .result button::after {
    content: '';
    position: absolute;
    inset: 0;
  }
  .result:hover,
  .result:focus-within {
    background: var(--hover);
  }
  small,
  .head,
  footer,
  .row .date {
    font-size: 12px;
  }
  .head {
    padding-block: 5px;
    min-height: 0;
  }
  footer {
    justify-content: flex-end;
    color: var(--muted);
    padding: 6px 0;
  }
  .empty {
    display: grid;
    justify-items: center;
    color: var(--muted);
    text-align: center;
    gap: 10px;
    max-width: 380px;
    margin: 6vh auto;
  }
  h2 {
    font-size: 16px;
    color: var(--ink);
  }
  @container (max-width:675px) {
    .row {
      grid-template-columns: minmax(0, 2fr) minmax(97px, 1fr) minmax(0, 1.5fr) 32px;
      gap: 8px;
    }
    .row .date {
      display: none;
    }
  }
  @container (max-width:480px) {
    .row {
      grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr) 32px;
      gap: 2px 8px;
      padding-inline: 2px;
    }
    .row span:nth-child(2) {
      grid-column: 1;
      grid-row: 2;
      font-size: 12px;
    }
    .entity-actions {
      grid-column: 3;
      grid-row: 1/3;
    }
    .row b {
      grid-column: 2;
      grid-row: 1/3;
      text-align: right;
    }
    .row small,
    .head {
      display: none;
    }
    .tools {
      margin: 12px 0 6px;
    }
  }
</style>
