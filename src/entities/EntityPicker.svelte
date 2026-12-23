<script lang="ts">
  import { entityVersion } from './changes'
  import { untrack } from 'svelte'
  import Dialog from '../Dialog.svelte'
  import { Plus } from '../icons'
  import EntityForm from './EntityForm.svelte'
  import { categories, entityToken, searchEntities, type Entity } from './model'
  let {
    query = '',
    onpick,
    onclose
  }: { query?: string; onpick: (e: Entity) => void; onclose: () => void } = $props()
  let term = $state(untrack(() => query))
  let results = $state.raw<Entity[]>([]),
    loading = $state(true),
    error = $state(''),
    create = $state(false)
  let selected = $state(0)
  let list = $state<HTMLDivElement>()
  $effect(() => {
    void $entityVersion
    if (create) return
    const input = term.trim()
    let stale = false
    loading = true
    error = ''
    const timer = setTimeout(
      async () => {
        try {
          const rows = await searchEntities(input, 24)
          if (!stale) {
            results = rows
            selected = 0
            list?.scrollTo(0, 0)
          }
        } catch (e) {
          if (!stale) error = String(e)
        } finally {
          if (!stale) loading = false
        }
      },
      input ? 90 : 0
    )
    return () => {
      stale = true
      clearTimeout(timer)
    }
  })
  function keyboard(e: KeyboardEvent) {
    if (e.isComposing || !['Enter', 'ArrowUp', 'ArrowDown'].includes(e.key)) return
    e.preventDefault()
    e.stopPropagation()
    if (loading || error || !results.length) return
    if (e.key === 'Enter') {
      onpick(results[selected])
      return
    }
    selected = (selected + results.length + (e.key === 'ArrowUp' ? -1 : 1)) % results.length
    list?.children[selected]?.scrollIntoView({ block: 'nearest' })
  }
</script>

{#if create}
  <EntityForm query={term} onclose={() => (create = false)} onsaved={onpick} />
{:else}
  <Dialog title="Choose entity" close={onclose}>
    <input
      class="palette-query"
      type="search"
      aria-label="Find entity"
      placeholder="Name, alias or $ticker"
      bind:value={term}
      onkeydown={keyboard}
    />
    <div class="entity-options" bind:this={list} aria-busy={loading}>
      {#if error}<p class="error" role="alert">{error}</p>
      {:else if loading}<p class="muted">Searching…</p>
      {:else}
        {#each results as entity, i}
          <button
            type="button"
            class={['result', { selected: i === selected }]}
            onclick={() => onpick(entity)}
          >
            <span><strong>{entity.name}</strong><small>{categories[entity.kind]}</small></span>
            <b>{entityToken(entity)}</b>
          </button>
        {:else}<p class="muted">No matching entities.</p>{/each}
      {/if}
    </div>
    <button type="button" class="secondary" onclick={() => (create = true)}>
      <Plus size={14} />New entity
    </button>
  </Dialog>
{/if}

<style>
  .entity-options {
    max-height: min(45dvh, 360px);
    overflow: auto;
    padding: 3px;
    margin: 4px -3px 10px;
  }
  .result {
    min-width: 0;
    justify-content: space-between;
  }
  .result span {
    min-width: 0;
    flex: 1;
  }
  strong,
  small,
  b {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  strong {
    font-weight: 550;
    color: var(--ink);
  }
  b {
    font-size: 12px;
    color: var(--accent);
    max-width: 50%;
    font-weight: 520;
  }
  .selected {
    background: var(--tint);
  }
  p {
    padding: 12px 0;
  }
</style>
