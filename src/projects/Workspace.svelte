<script lang="ts">
  import { untrack } from 'svelte'
  import type { Item, ProjectData } from '../project'
  import { call, fail, notify } from '../api'
  import { Plus, FileText, Table2, CalendarDays, Search, ChevronLeft, ChevronRight, Folder } from '../icons'
  import Dialog from '../Dialog.svelte'
  import ItemRow from './ItemRow.svelte'
  import { keyOf, kinds, plural, type Place } from './items'
  let {
    data,
    place,
    filter = '',
    create,
    locate,
    changed
  }: {
    data: ProjectData
    place: Place
    filter?: string
    create: (mode: 'document' | 'sheet' | 'deadline' | 'existing') => void
    locate: (item: Item) => void
    changed: () => void
  } = $props()
  let kind = $state(untrack(() => filter))
  let query = $state(''),
    sort = $state('recent'),
    page = $state(0),
    remove = $state.raw<Item>()
  let busy = $state(false),
    error = $state('')
  const projectId = $derived(data.project.id)
  const items = $derived.by(() => {
    const q = query.trim().toLowerCase()
    const rows = data.items.filter((item) => {
      if (kind === 'pinned' ? !item.pinned : kind && kind !== item.kind) return false
      return !q || [item.title, item.group, item.label, item.snippet].join(' ').toLowerCase().includes(q)
    })
    return rows.sort((a, b) =>
      sort === 'title'
        ? a.title.localeCompare(b.title)
        : sort === 'due'
          ? (a.due_local || 'z').localeCompare(b.due_local || 'z')
          : (b.updated_at || '').localeCompare(a.updated_at || '')
    )
  })
  const maxPage = $derived(Math.max(0, Math.ceil(items.length / 40) - 1))
  const current = $derived(Math.min(page, maxPage))
  let content: HTMLDivElement
  function step(delta: number) {
    page = current + delta
    content.scrollIntoView({ block: 'start' })
  }
  async function detach(item: Item) {
    busy = true
    error = ''
    const args = { project_id: projectId, kind: item.kind, id: item.id }
    try {
      await call('remove_project_item', args)
      remove = undefined
      changed()
      notify('Removed from ' + data.project.name, false, () =>
        call('add_project_item', args).then(changed).catch(fail)
      )
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="workspace" bind:this={content}>
  <div class="creation">
    <button class="primary" onclick={() => create('document')}><FileText size={15} />New document</button>
    <button class="secondary" onclick={() => create('sheet')}><Table2 size={15} />New sheet</button>
    <button class="secondary" onclick={() => create('deadline')}>
      <CalendarDays size={15} />Add deadline
    </button>
    <button class="secondary" onclick={() => create('existing')}><Plus size={15} />Add existing</button>
  </div>
  <div class="project-filters">
    <label class="project-search">
      <Search size={15} /><input
        type="search"
        aria-label="Search project items"
        placeholder="Search this project"
        bind:value={query}
        oninput={() => (page = 0)}
      />
    </label>
    <select aria-label="Filter items" bind:value={kind} onchange={() => (page = 0)}>
      <option value="">All items</option>
      <option value="pinned">Pinned</option>
      {#each kinds as type}<option value={type}>{plural(type)}</option>{/each}
    </select>
    <select aria-label="Sort items" bind:value={sort} onchange={() => (page = 0)}>
      <option value="recent">Recently updated</option><option value="title">Title</option><option value="due">
        Due date
      </option>
    </select>
  </div>
  <div class="list-head">
    <h2>{items.length} {items.length === 1 ? 'item' : 'items'}</h2>
    {#if maxPage}
      <button class="icon" disabled={current === 0} aria-label="Previous page" onclick={() => step(-1)}>
        <ChevronLeft size={15} />
      </button>
      <span>{current + 1} / {maxPage + 1}</span>
      <button class="icon" disabled={current >= maxPage} aria-label="Next page" onclick={() => step(1)}>
        <ChevronRight size={15} />
      </button>
    {/if}
  </div>
  {#each items.slice(current * 40, (current + 1) * 40) as item (keyOf(item))}
    <ItemRow
      {item}
      {projectId}
      {place}
      {locate}
      remove={item.kind === 'issue' || item.inherited
        ? undefined
        : (i) => {
            remove = i
            error = ''
          }}
    />
  {:else}
    <div class="project-empty">
      <Folder size={24} /><strong>
        {query || kind ? 'No matching items' : 'Nothing in this project yet'}
      </strong>
      {#if kind || query}<button
          class="secondary"
          onclick={() => {
            query = ''
            kind = ''
          }}
        >
          Clear filters
        </button>
      {:else}<p>Create a document or add work you already have.</p>{/if}
    </div>
  {/each}
</div>
{#if remove}
  <Dialog title="Remove from project?" close={() => (remove = undefined)}>
    <p class="muted">
      “{remove.title}” will leave {data.project.name}. The original item and its links will remain in your
      workspace.
    </p>
    {#if error}<p role="alert" class="error">{error}</p>{/if}
    <footer>
      <button class="secondary" disabled={busy} onclick={() => (remove = undefined)}>Cancel</button>
      <button class="primary" disabled={busy} onclick={() => remove && detach(remove)}>
        Remove from project
      </button>
    </footer>
  </Dialog>
{/if}

<style>
  .workspace {
    container-type: inline-size;
  }
  .creation,
  .list-head,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .creation {
    margin-bottom: 12px;
  }
  .list-head {
    padding: 1px 0 4px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
    font-size: 12px;
  }
  h2 {
    font-size: 13px;
    letter-spacing: -0.01em;
    font-weight: 520;
    flex: 1;
    padding: 4px 0;
  }
  footer {
    justify-content: flex-end;
    margin-top: 18px;
  }
  p {
    overflow-wrap: anywhere;
  }
  @container (max-width:555px) {
    .project-filters {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .project-search {
      grid-column: span 2;
    }
    .creation {
      display: grid;
      grid-template-columns: 1fr 1fr;
    }
    .creation button {
      padding: 5px 8px;
      gap: 5px;
      font-size: 12px;
    }
  }
</style>
