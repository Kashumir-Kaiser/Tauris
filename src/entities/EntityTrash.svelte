<script lang="ts">
  import { call, fail } from '../api'
  import { ChevronLeft, ChevronRight, RotateCcw, Trash2 } from '../icons'
  import { dateLabel } from '../projects/items'
  import { categories, entityToken, restoreEntity, type TrashedEntity } from './model'
  import EntityDelete from './EntityDelete.svelte'

  let { query, version, onchanged }: { query: string; version: number; onchanged: () => void } = $props()
  const size = 20
  let offset = $state(0),
    loading = $state(true),
    restoring = $state(false),
    error = $state('')
  let rows = $state.raw<TrashedEntity[]>([])
  let deleting = $state.raw<TrashedEntity>()
  let heading: HTMLHeadingElement
  $effect(() => {
    void query
    offset = 0
  })
  $effect(() => {
    void version
    const args = { query: query.trim(), offset, limit: size + 1 }
    loading = true
    error = ''
    let stale = false
    const timer = setTimeout(
      async () => {
        try {
          const result = await call<TrashedEntity[]>('list_trashed_entities', args)
          if (stale) return
          if (!result.length && args.offset) offset = Math.max(0, args.offset - size)
          else rows = result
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
  function changed() {
    heading?.focus({ preventScroll: true })
    onchanged()
  }
  async function restore(entity: TrashedEntity) {
    if (restoring) return
    restoring = true
    try {
      await restoreEntity(entity, changed)
    } catch (e) {
      fail(e)
    } finally {
      restoring = false
    }
  }
</script>

<section aria-label="Trashed entities" aria-busy={loading}>
  <h2 bind:this={heading} tabindex="-1">Entities</h2>
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else}
    {#each rows.slice(0, size) as entity (entity.id)}
      <div class="entity">
        <div class="name">
          <strong class="clip" title={entity.name}>{entity.name}</strong>
          <small class="clip" title={entityToken(entity)}>
            {categories[entity.kind]} · {entityToken(entity)}
          </small>
        </div>
        <small>Deleted {dateLabel(new Date(entity.trashed_at * 1000).toISOString())}</small>
        <div class="entity-actions">
          <button
            class="secondary"
            aria-label={'Restore ' + entity.name}
            disabled={restoring}
            onclick={() => restore(entity)}
          >
            <RotateCcw size={14} />Restore
          </button>
          <button
            class="remove"
            aria-label={'Delete forever · ' + entity.name}
            disabled={restoring}
            onclick={() => (deleting = entity)}
          >
            <Trash2 size={14} />Delete forever
          </button>
        </div>
      </div>
    {:else}
      <p class="muted">{loading ? 'Loading…' : query ? 'No matching entities' : 'No entities in Trash'}</p>
    {/each}
    {#if offset || rows.length > size}
      <footer>
        <button
          class="icon"
          aria-label="Previous trashed entities"
          disabled={!offset || loading}
          onclick={() => (offset -= size)}
        >
          <ChevronLeft size={16} />
        </button>Page {offset / size + 1}<button
          class="icon"
          aria-label="Next trashed entities"
          disabled={rows.length <= size || loading}
          onclick={() => (offset += size)}
        >
          <ChevronRight size={16} />
        </button>
      </footer>
    {/if}
  {/if}
</section>
{#if deleting}
  <EntityDelete entity={deleting} permanent onclose={() => (deleting = undefined)} onchanged={changed} />
{/if}

<style>
  section {
    margin: 18px 0;
  }
  h2 {
    font-size: 15px;
    margin-bottom: 6px;
  }
  .entity {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: 4px 16px;
    align-items: center;
    border-bottom: 1px solid var(--line);
    padding: 7px 0;
    font-size: 13px;
  }
  .name {
    display: grid;
    gap: 1px;
    min-width: 0;
  }
  strong {
    font-weight: 550;
  }
  small,
  footer {
    font-size: 12px;
    color: var(--muted);
  }
  .entity-actions,
  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
  }
  footer {
    margin-top: 6px;
  }
  button {
    font-size: 12px;
    padding: 4px 8px;
    min-height: var(--control-height);
    border-radius: var(--radius);
  }
  .remove:enabled {
    color: var(--danger);
  }
  .remove:enabled:hover {
    background: var(--hover);
  }
  @container (max-width: 620px) {
    .entity {
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 6px;
    }
    .entity-actions {
      grid-column: 1/-1;
      justify-content: flex-start;
      flex-wrap: wrap;
    }
  }
</style>
