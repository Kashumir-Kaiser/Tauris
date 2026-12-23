<script lang="ts">
  import { entityVersion } from '../entities/changes'
  import { tick, onMount } from 'svelte'
  import { call } from '../api'
  import type { Item, Kind } from '../project'
  import { Search, ChevronLeft, ChevronRight } from '../icons'
  import { kinds as allKinds, plural, detail, keyOf } from './items'
  import Glyph from './Glyph.svelte'

  let {
    project_id,
    exclude = [],
    onpick,
    placeholder = 'Search items',
    kinds = allKinds,
    autofocus = false
  }: {
    project_id?: string
    exclude?: string[]
    onpick: (item: Item) => void
    placeholder?: string
    kinds?: Kind[]
    autofocus?: boolean
  } = $props()

  let search: HTMLInputElement
  let query = $state(''),
    kind = $state<Kind | ''>(''),
    offset = $state(0),
    local = $state(true)
  let results = $state.raw<Item[]>([]),
    loading = $state(true),
    error = $state('')
  let omitted = $derived(new Set(exclude))
  let selectedKind = $derived(kinds.length === 1 ? kinds[0] : kind)
  let visible = $derived(
    results.slice(0, 50).filter((item) => kinds.includes(item.kind) && !omitted.has(keyOf(item)))
  )
  onMount(() => {
    if (autofocus) void tick().then(() => search?.focus())
  })

  $effect(() => {
    void $entityVersion
    const args = {
      project_id: local ? project_id : undefined,
      query: query.trim(),
      kind: selectedKind || undefined,
      limit: 51,
      offset
    }
    let stale = false
    loading = true
    error = ''
    const timer = setTimeout(
      async () => {
        try {
          const items = await call<Item[]>('list_items', args)
          if (!stale) results = items
        } catch (e) {
          if (!stale) error = e instanceof Error ? e.message : String(e)
        } finally {
          if (!stale) loading = false
        }
      },
      args.query ? 120 : 0
    )
    return () => {
      stale = true
      clearTimeout(timer)
    }
  })
</script>

<div class="picker">
  <div class="search-row">
    <label>
      <Search size={15} />
      <input
        bind:this={search}
        aria-label={placeholder}
        {placeholder}
        type="search"
        bind:value={query}
        oninput={() => (offset = 0)}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault()
            if (!loading && !error && visible.length === 1) onpick(visible[0])
          }
        }}
      />
    </label>
    {#if kinds.length > 1}
      <select aria-label="Item type" bind:value={kind} onchange={() => (offset = 0)}>
        <option value="">All types</option>
        {#each kinds as type}<option value={type}>{plural(type)}</option>{/each}
      </select>
    {/if}
  </div>
  {#if project_id}
    <label class="scope">
      <input type="checkbox" bind:checked={local} onchange={() => (offset = 0)} />Only this project
    </label>
  {/if}
  <div class="options" aria-busy={loading}>
    {#if error}
      <p role="alert" class="error">{error}</p>
    {:else if loading}
      <p>Searching…</p>
    {:else}
      {#each visible as item (keyOf(item))}
        <button type="button" onclick={() => onpick(item)}>
          <Glyph kind={item.kind} size={15} />
          <span>
            <strong class="clip">{item.title}</strong><small class="clip">
              {detail(item)}{item.snippet ? ' · ' + item.snippet : ''}
            </small>
          </span>
          <ChevronRight size={14} />
        </button>
      {:else}
        <p>
          {results.length > 50 ? 'No available items on this page. Try the next page.' : 'No matching items.'}
        </p>
      {/each}
    {/if}
  </div>
  {#if offset > 0 || results.length > 50}
    <footer>
      <button
        type="button"
        class="icon"
        disabled={!offset || loading}
        aria-label="Previous items"
        onclick={() => (offset = Math.max(0, offset - 50))}
      >
        <ChevronLeft size={15} />
      </button>
      {offset / 50 + 1}
      <button
        type="button"
        class="icon"
        disabled={results.length <= 50 || loading}
        aria-label="Next items"
        onclick={() => (offset += 50)}
      >
        <ChevronRight size={15} />
      </button>
    </footer>
  {/if}
</div>

<style>
  .picker {
    font-size: 13px;
  }
  .search-row,
  .search-row label,
  .scope,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .search-row label,
  select {
    padding: 5px 9px;
    min-height: var(--control-height);
    color: var(--ink);
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
  }
  .search-row label {
    flex: 1;
    min-width: min(150px, 100%);
    color: var(--muted);
    flex-wrap: nowrap;
  }
  .search-row label:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  input[type='search'] {
    flex: 1;
    padding: 0;
    outline: 0;
    min-width: 0;
    background: transparent;
    border: 0;
    color: var(--ink);
  }
  .scope {
    margin-top: 9px;
    font-size: 12px;
    color: var(--muted);
  }
  .scope input {
    margin: 0;
  }
  .options {
    margin-top: 10px;
    overflow: auto;
    max-height: min(42dvh, 380px);
    overscroll-behavior: contain;
    padding: 3px;
  }
  .options button {
    width: 100%;
    min-width: 0;
    text-align: left;
    gap: 8px;
    padding: 5px 8px;
    border-radius: var(--radius);
    color: var(--muted);
  }
  .options button:hover {
    background: var(--hover);
  }
  .options button span {
    flex: 1;
    min-width: 0;
  }
  .options strong,
  .options small {
    display: block;
  }
  .options strong {
    font-size: 13px;
    color: var(--ink);
    font-weight: 540;
  }
  .options small {
    font-size: 12px;
    margin-top: 1px;
  }
  p {
    padding: 12px;
    text-align: center;
  }
  footer {
    justify-content: flex-end;
    margin-top: 8px;
    color: var(--muted);
    font-size: 12px;
  }
</style>
