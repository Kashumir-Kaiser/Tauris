<script lang="ts">
  import { entityVersion } from './changes'
  import { call } from '../api'
  import { navigate, type Kind } from '../project'
  import { Plus, X } from '../icons'
  import TagIcon from '@lucide/svelte/icons/tag'
  import { getTags, entityToken, type Tag, type Entity } from './model'
  import EntityPicker from './EntityPicker.svelte'
  let {
    kind,
    id,
    text = '',
    version = 0
  }: { kind: Kind; id: string; text?: string; version?: number } = $props()
  let tags = $state.raw<Tag[]>([]),
    suggestions = $state.raw<Entity[]>([])
  let query = $state<string>(),
    busy = $state(false),
    error = $state(''),
    revision = $state(0)
  const available = $derived(suggestions.filter((e) => !tags.some((t) => t.id === e.id)).slice(0, 4))
  $effect(() => {
    void version
    void $entityVersion
    void revision
    if (!id) return
    let stale = false
    getTags(kind, id)
      .then((rows) => {
        if (!stale) tags = rows
      })
      .catch((e) => {
        if (!stale) error = String(e)
      })
    return () => {
      stale = true
    }
  })
  $effect(() => {
    void $entityVersion
    const sample = text.trim()
    suggestions = []
    if (!sample) return
    let stale = false
    const timer = setTimeout(async () => {
      try {
        const rows = await call<Entity[]>('suggest_entities', { text: sample.slice(0, 24000) })
        if (!stale) suggestions = rows
      } catch {
        /* Optional suggestions never interrupt editing. */
      }
    }, 350)
    return () => {
      stale = true
      clearTimeout(timer)
    }
  })
  async function change(entity: Entity, remove = false) {
    if (busy) return
    query = undefined
    busy = true
    error = ''
    try {
      await call(remove ? 'untag_entity' : 'tag_entity', { kind, id, entity_id: entity.id })
      revision++
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="entity-tags">
  {#each tags as tag (tag.id)}
    <span class="tag">
      <button
        type="button"
        title={tag.name + (tag.automatic ? ' · Mentioned in text' : '')}
        onclick={() => navigate('entity', tag.id)}
      >
        {entityToken(tag)}
      </button>
      {#if tag.manual}<button
          class="remove"
          type="button"
          disabled={busy}
          aria-label={'Remove tag ' + tag.name}
          onclick={() => change(tag, true)}
        >
          <X size={12} />
        </button>{/if}
    </span>
  {/each}
  <button type="button" class="add" title="Tag an entity" disabled={busy} onclick={() => (query = '')}>
    <TagIcon size={13} />Tag entity
  </button>
  {#if available.length}
    <div class="suggestions">
      Suggested
      {#each available as entity (entity.id)}
        <button type="button" title={'Confirm ' + entity.name} disabled={busy} onclick={() => change(entity)}>
          <Plus size={12} />{entityToken(entity)}
        </button>
      {/each}
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>
{#if query !== undefined}
  <EntityPicker {query} onpick={(entity) => change(entity)} onclose={() => (query = undefined)} />
{/if}

<style>
  .entity-tags,
  .suggestions,
  .tag {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    max-width: 100%;
    flex-wrap: wrap;
    font:
      12px/1.4 Inter,
      system-ui,
      sans-serif;
    color: var(--muted);
  }
  .tag {
    background: var(--tint);
    color: var(--accent);
    flex-wrap: nowrap;
    border-radius: 5px;
    gap: 0;
  }
  button {
    color: inherit;
    min-height: 24px;
    border-radius: 5px;
    padding: 3px 6px;
    max-width: 100%;
    gap: 4px;
    font-weight: 530;
    overflow-wrap: anywhere;
    min-width: 0;
  }
  button:hover {
    background: var(--hover);
    color: var(--accent);
  }
  .tag button:hover {
    text-decoration: underline;
  }
  button.remove {
    min-width: 24px;
    padding: 4px 5px 4px 0;
    flex: none;
  }
  .suggestions {
    flex-basis: 100%;
  }
  .suggestions button {
    color: var(--accent);
    background: var(--paper);
  }
</style>
