<script lang="ts">
  import { onMount } from 'svelte'
  import { call, fail, notify } from '../api'
  import Dialog from '../Dialog.svelte'
  import { Trash2 } from '../icons'
  import { categories, entityToken, restoreEntity, type Entity } from './model'

  let {
    entity,
    permanent = false,
    onclose,
    ondeleted,
    onchanged
  }: {
    entity: Entity
    permanent?: boolean
    onclose: () => void
    ondeleted?: () => void
    onchanged: () => void
  } = $props()
  const description = $props.id()
  let counts = $state<{ items: number; projects: number }>()
  let error = $state(''),
    busy = $state(false)
  onMount(() => {
    call<{ items: number; projects: number }>('entity_deletion_info', { id: entity.id })
      .then((result) => (counts = result))
      .catch((e) => (error = e instanceof Error ? e.message : String(e)))
  })

  async function confirm() {
    if (!counts || busy) return
    busy = true
    error = ''
    const { id, revision } = entity
    const changed = onchanged
    try {
      const result = await call<Pick<Entity, 'id' | 'revision'>>(
        permanent ? 'purge_entity' : 'trash_entity',
        {
          id,
          revision
        }
      )
      onclose()
      ondeleted?.()
      changed()
      if (permanent) notify('Entity deleted permanently')
      else
        notify('Entity moved to Trash', false, () => {
          void restoreEntity(result, changed).catch(fail)
        })
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
      busy = false
    }
  }
</script>

<Dialog title={permanent ? 'Delete entity forever?' : 'Delete entity?'} close={() => !busy && onclose()}>
  <div id={description}>
    <div class="subject">
      <strong>{entity.name}</strong>
      <span>{categories[entity.kind]} · {entityToken(entity)}</span>
    </div>
    {#if counts}
      <p>
        {counts.items} linked {counts.items === 1 ? 'item' : 'items'} ·
        {counts.projects}
        {counts.projects === 1 ? 'project' : 'projects'}
      </p>
      {#if permanent}
        <p>
          Deleting this entity and its connections is permanent. Your work and the original mention text will
          stay intact.
        </p>
      {:else}
        <p>
          Your work stays intact. Mentions become plain text. Tags and connections are hidden until you
          restore this entity.
        </p>
        <p class="muted">You have 30 days to restore it from Archive → Trash.</p>
      {/if}
    {:else if !error}
      <p class="muted" role="status">Checking connections…</p>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
  <footer>
    <button class="secondary" onclick={onclose} disabled={busy}>Cancel</button>
    <button
      class="primary remove"
      aria-describedby={description}
      disabled={busy || !counts}
      onclick={confirm}
    >
      <Trash2 size={15} />{permanent ? 'Delete forever' : 'Move to Trash'}
    </button>
  </footer>
</Dialog>

<style>
  .subject {
    display: grid;
    gap: 2px;
    overflow-wrap: anywhere;
  }
  .subject span {
    font-size: 12px;
    color: var(--muted);
  }
  p {
    margin-top: 9px;
    overflow-wrap: anywhere;
    font-size: 13px;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
  .remove:enabled {
    color: var(--surface);
    background: var(--danger);
  }
  .remove:enabled:hover {
    background: color-mix(in srgb, var(--danger), var(--ink) 20%);
  }
</style>
