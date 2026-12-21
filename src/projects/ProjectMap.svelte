<script lang="ts">
  import { untrack } from 'svelte'
  import type { ProjectData, Item, Kind } from '../project'
  import { Search, List, X, Plus } from '../icons'
  import Network from '@lucide/svelte/icons/network'
  import ListFilter from '@lucide/svelte/icons/list-filter'
  import { plural, kinds, keyOf, fromKey, toKey, detail, type Place } from './items'
  import { neighborhood } from './layout'
  import Dialog from '../Dialog.svelte'
  import Glyph from './Glyph.svelte'
  import MapSurface from './MapSurface.svelte'
  import MapInspector from './MapInspector.svelte'

  let {
    data,
    place,
    initial,
    add
  }: {
    data: ProjectData
    place: Place
    initial: string
    add: () => void
  } = $props()

  let active = $state(untrack(() => initial)),
    browse = $state(false),
    menu = $state(false)
  let depth = $state(0),
    jump = $state(0),
    listLimit = $state(50)
  let query = $state(''),
    kind = $state<Kind | ''>(''),
    group = $state(''),
    relation = $state(''),
    pinned = $state(false)
  let entities = $state(true)
  const hasEntities = $derived(data.items.some((item) => item.kind === 'entity'))
  let mode = $state('connections')
  const lookup = $derived(new Map(data.items.map((item) => [keyOf(item), item])))
  const groups = $derived([...new Set(data.items.map((i) => i.group || '').filter(Boolean))].sort())
  const selection = $derived(lookup.get(active))
  const filtered = $derived(!!(kind || group || relation || pinned || !entities))
  const edges = $derived(
    data.links
      .filter(
        (l) =>
          (entities || (l.from_kind !== 'entity' && l.to_kind !== 'entity')) &&
          (!relation || l.manual === (relation === 'manual'))
      )
      .map((e) => ({
        a: fromKey(e),
        b: toKey(e),
        label: e.label,
        manual: e.manual
      }))
  )
  const neighborhoodKeys = $derived(
    depth && selection
      ? neighborhood(
          active,
          edges.map((e) => [e.a, e.b]),
          depth
        )
      : null
  )
  const items = $derived.by(() => {
    const q = query.trim().toLowerCase()
    return data.items.filter((item) => {
      if (!entities && item.kind === 'entity') return false
      if (neighborhoodKeys && !neighborhoodKeys.has(keyOf(item))) return false
      if ((pinned && !item.pinned) || (kind && kind !== item.kind) || (group && group !== item.group))
        return false
      return !q || [item.title, item.label, item.group].join(' ').toLowerCase().includes(q)
    })
  })
  const links = $derived.by(() => {
    if (items.length === data.items.length) return edges
    const included = new Set(items.map(keyOf))
    return edges.filter((e) => included.has(e.a) && included.has(e.b))
  })
  const reset = $derived(
    JSON.stringify([query, mode, relation, kind, group, pinned, entities, depth, depth ? active : ''])
  )
  function dismiss(event: KeyboardEvent) {
    if (
      event.key !== 'Escape' ||
      menu ||
      document.querySelector('dialog[open]') ||
      (event.target instanceof HTMLElement && event.target.matches('input,textarea,select'))
    )
      return
    if (browse) browse = false
    else if (active) choose('')
  }
  function clear() {
    query = ''
    kind = ''
    group = ''
    entities = true
    pinned = false
    relation = ''
    depth = 0
  }
  function choose(id: string, center = false) {
    browse = false
    if (!id) depth = 0
    if (id && center) {
      if (!items.some((item) => keyOf(item) === id)) clear()
      jump++
    }
    active = id
  }
</script>

<svelte:window onkeydown={dismiss} />
<section aria-label="Map view">
  <div class="tools">
    <label class="project-search">
      <Search size={15} /><input
        type="search"
        placeholder="Find on map"
        aria-label="Search map"
        bind:value={query}
        oninput={() => {
          active = ''
          depth = 0
          listLimit = 50
        }}
        onkeydown={(e) => {
          if (e.key === 'Enter' && items.length === 1) choose(keyOf(items[0]), true)
        }}
      />
    </label>
    <select aria-label="Map layout" bind:value={mode}>
      <option value="connections">Connections</option>
      <option value="group">By group</option>
      <option value="kind">By type</option>
    </select>
    <button
      class={['tool', { applied: filtered }]}
      onclick={() => (menu = true)}
      title="Filter by type, group or connection"
      aria-label="Map filters"
    >
      <ListFilter size={15} /><span>Filters</span>{#if filtered}<b>•</b>{/if}
    </button>
    <button
      class={['tool', { applied: browse }]}
      aria-label="Browse map items"
      title="Browse map items"
      aria-pressed={browse}
      onclick={() => {
        browse = !browse
        listLimit = 50
      }}
    >
      <List size={16} /><span>Items</span>
    </button>
    <div class="spacer"></div>
    <small class="totals">
      {items.length}
      {items.length === 1 ? 'item' : 'items'} · {links.length}
      {links.length === 1 ? 'connection' : 'connections'}
    </small>
    <button class="secondary" title="Add existing item" aria-label="Add existing item" onclick={add}>
      <Plus size={14} /><span>Add item</span>
    </button>
  </div>
  <div class="stage">
    <div class="viewport">
      {#if items.length}
        <MapSurface
          {items}
          {links}
          {active}
          {mode}
          {reset}
          {jump}
          {place}
          projectId={data.project.id}
          select={(id) => choose(id)}
        />
      {:else}
        <div class="project-empty">
          <Network size={29} />
          <strong>{data.items.length ? 'No matches on the map' : 'Start mapping this project'}</strong>
          {#if data.items.length}<button class="secondary" onclick={clear}>Clear filters</button>
          {:else}
            <p>Add an existing item or create a document in Workspace.</p>
            <button class="primary" onclick={add}>Add existing</button>
          {/if}
        </div>
      {/if}
    </div>
    {#if browse || selection}
      <aside>
        {#if browse}
          <div class="browse-title">
            <h3>Items · {items.length}</h3>
            <button class="icon" aria-label="Close list" onclick={() => (browse = false)}>
              <X size={16} />
            </button>
          </div>
          {#each items.slice(0, listLimit) as item (keyOf(item))}
            <button class="result-item" onclick={() => choose(keyOf(item), true)}>
              <Glyph kind={item.kind} size={14} />
              <span>
                <strong class="clip">{item.label || item.title}</strong><small class="clip">
                  {detail(item)}
                </small>
              </span>
            </button>
          {/each}
          {#if items.length > listLimit}<button class="secondary" onclick={() => (listLimit += 50)}>
              Show more
            </button>{/if}
        {:else if selection}
          {#key active}
            <MapInspector
              item={selection}
              {data}
              {lookup}
              {groups}
              bind:depth
              {place}
              select={(id) => choose(id, true)}
              close={() => choose('')}
            />
          {/key}
        {/if}
      </aside>
    {/if}
  </div>
</section>

{#if menu}
  <Dialog title="Map filters" close={() => (menu = false)}>
    <div class="settings">
      <label>
        Item type<select
          bind:value={kind}
          onchange={(e) => {
            if (e.currentTarget.value === 'entity') entities = true
          }}
        >
          <option value="">All types</option>{#each kinds as type}<option value={type}>
              {plural(type)}
            </option>{/each}
        </select>
      </label>
      <label>
        Group<select bind:value={group}>
          <option value="">All groups</option>{#each groups as name}<option value={name}>
              {name}
            </option>{/each}
        </select>
      </label>
      <label>
        Connections<select bind:value={relation}>
          <option value="">All connections</option><option value="manual">Manual only</option><option
            value="auto"
          >
            Automatic only
          </option>
        </select>
      </label>
      {#if hasEntities}<label class="pinned">
          <input
            type="checkbox"
            bind:checked={entities}
            onchange={(e) => {
              if (!e.currentTarget.checked && kind === 'entity') kind = ''
            }}
          />Show entities
        </label>{/if}
      <label class="pinned"><input type="checkbox" bind:checked={pinned} />Pinned only</label>
    </div>
    <footer>
      <button class="secondary" onclick={clear}>Clear filters</button>
      <button
        class="primary"
        onclick={() => {
          if (selection && !items.some((i) => keyOf(i) === active)) choose('')
          menu = false
        }}
      >
        Done
      </button>
    </footer>
  </Dialog>
{/if}

<style>
  section {
    height: 100%;
    display: flex;
    flex-direction: column;
    container-type: inline-size;
  }
  .tools,
  .stage,
  .browse-title,
  .result-item,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tools {
    padding: 6px var(--gap);
    min-height: var(--toolbar-height);
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
    background: var(--surface);
  }
  .project-search {
    max-width: 290px;
  }
  .tools select,
  .tool {
    font-size: 12px;
    font-weight: 510;
    color: var(--muted);
    padding: 5px 8px;
    border-radius: var(--radius);
    min-height: var(--control-height);
  }
  select {
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .tool:hover,
  .applied {
    background: var(--tint);
    color: var(--accent);
  }
  small {
    font-size: 11.5px;
    color: var(--muted);
  }
  .totals {
    margin-right: 7px;
  }
  .tools .secondary {
    font-size: 12px;
    padding: 5px 9px;
  }
  .stage {
    align-items: stretch;
    overflow: hidden;
    gap: 0;
    min-height: 0;
    position: relative;
    flex: 1;
  }
  .viewport {
    min-width: 0;
    flex: 1;
    overflow: auto;
  }
  aside {
    padding: 12px;
    flex: 0 0 clamp(245px, 25cqw, 300px);
    border-left: 1px solid var(--line);
    background: var(--surface);
    overflow: auto;
    min-width: 0;
  }
  .browse-title {
    justify-content: space-between;
    margin-bottom: 8px;
  }
  .result-item {
    width: 100%;
    justify-content: start;
    text-align: left;
    min-width: 0;
    padding: 5px 6px;
    border-radius: 7px;
  }
  .result-item:hover {
    background: var(--hover);
  }
  .result-item span {
    min-width: 0;
  }
  .result-item strong,
  .result-item small {
    display: block;
  }
  .result-item strong {
    font-size: 13px;
    font-weight: 550;
  }
  .settings label {
    display: block;
    color: var(--muted);
    font-size: 12px;
    font-weight: 540;
    margin: 13px 0;
  }
  .settings select {
    width: 100%;
    color: var(--ink);
    padding: 8px;
    font-size: 13px;
    display: block;
    margin-top: 5px;
  }
  .settings .pinned {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  footer {
    justify-content: flex-end;
    margin-top: 20px;
  }
  @container (max-width:910px) {
    .totals {
      display: none;
    }
  }
  @container (max-width:760px) {
    aside {
      position: absolute;
      right: 8px;
      top: 8px;
      bottom: 8px;
      width: min(292px, calc(100% - 16px));
      border: 1px solid var(--line);
      border-radius: var(--radius);
      box-shadow: 0 4px 36px #0e281d1c;
      z-index: 3;
    }
    .tools button span {
      display: none;
    }
    .tools {
      gap: 5px;
      padding: 6px var(--gap);
    }
    .tools label {
      min-width: min(112px, 100%);
      max-width: none;
    }
    .tools .spacer {
      display: none;
    }
    .tool {
      padding: 6px;
    }
  }
  @container (max-width:540px) {
    .stage {
      flex-direction: column;
    }
    aside {
      position: static;
      flex: 0 1 54%;
      width: 100%;
      border: 0;
      border-top: 1px solid var(--line);
      border-radius: 0;
      box-shadow: none;
      padding: 9px var(--gap);
      min-height: 0;
    }
    .tools label {
      flex-basis: 100%;
    }
    .tools .secondary {
      margin-left: auto;
    }
    .tools .secondary span {
      display: inline;
    }
  }
  @container (min-width:390px) and (max-width:540px) {
    .tools button span {
      display: inline;
    }
  }
</style>
