<script lang="ts">
  import { call, dateKey, fail, type Deadline } from '../api'
  import { connections, navigate, type Item } from '../project'
  import { Circle, Link2, PencilLine, Trash2, X } from '../icons'
  import Pin from '@lucide/svelte/icons/pin'
  import Network from '@lucide/svelte/icons/network'
  import { dateLabel, detail, open, type Place } from './items'
  import Glyph from './Glyph.svelte'

  let {
    item,
    projectId,
    place,
    locate,
    remove,
    onstatus
  }: {
    item: Item
    projectId: string
    place: Place
    locate?: (item: Item) => void
    remove?: (item: Item) => void
    onstatus?: (d: Deadline, status: Deadline['status']) => void
  } = $props()

  const due = $derived(item.kind === 'deadline')
  const overdue = $derived(
    due && item.status === 'open' && !!item.due_local && item.due_local.slice(0, 10) < dateKey(new Date())
  )
  let busy = $state(false)
  async function changeStatus(status: Deadline['status']) {
    busy = true
    try {
      onstatus?.(await call<Deadline>('get_deadline', { id: item.id }), status)
    } catch (e) {
      fail(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="entry">
  {#if due && onstatus}
    <button
      class="icon"
      title="Mark complete"
      aria-label={'Mark complete ' + item.title}
      disabled={busy}
      onclick={() => changeStatus('completed')}
    >
      <Circle size={17} />
    </button>
  {/if}
  <button
    class="item"
    onclick={() => (due ? navigate('document', item.id, undefined, projectId) : open(item, projectId))}
    title={item.title}
  >
    {#if !due || !onstatus}<Glyph kind={item.kind} />{/if}
    <span>
      <strong class="clip">{item.title}</strong>
      <small class={['clip', { overdue }]}>{detail(item)}{item.label ? ' · ' + item.label : ''}</small>
    </span>
  </button>
  {#if !due && !remove}<time>{dateLabel(item.updated_at)}</time>{/if}
  <div class="actions">
    {#if due}<button
        class="icon"
        title="Edit deadline"
        aria-label={'Edit deadline ' + item.title}
        onclick={() => open(item, projectId)}
      >
        <PencilLine size={15} />
      </button>{/if}
    {#if locate}<button
        class="icon extra"
        title="Show on map"
        aria-label={'Show ' + item.title + ' on map'}
        onclick={() => locate?.(item)}
      >
        <Network size={15} />
      </button>{/if}
    <button
      class={['icon', { pinned: item.pinned }]}
      aria-pressed={!!item.pinned}
      title={item.pinned ? 'Unpin' : 'Pin to overview'}
      aria-label={(item.pinned ? 'Unpin ' : 'Pin ') + item.title}
      onclick={() => place(item, { pinned: !item.pinned })}
    >
      {#if item.pinned}<Pin size={15} fill="currentColor" />{:else}<Pin size={15} />{/if}
    </button>
    <button
      class="icon"
      title="Connections and backlinks"
      aria-label={'Connections for ' + item.title}
      onclick={() => connections(item.kind, item.id, projectId)}
    >
      <Link2 size={16} />
    </button>
    {#if due && onstatus}
      <button
        class="icon"
        title="Move to trash"
        aria-label={'Move ' + item.title + ' to trash'}
        disabled={busy}
        onclick={() => changeStatus('trashed')}
      >
        <Trash2 size={15} />
      </button>
    {:else if remove}
      <button
        class="icon remove"
        title="Remove from project"
        aria-label={'Remove ' + item.title + ' from project'}
        onclick={() => remove?.(item)}
      >
        <X size={15} />
      </button>
    {/if}
  </div>
</div>

<style>
  .entry,
  .actions,
  .item {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  .entry {
    gap: 5px;
    border-bottom: 1px solid var(--line);
    padding: 4px 0;
    container-type: inline-size;
  }
  .actions {
    flex: none;
  }
  .entry:last-child {
    border-bottom: 0;
  }
  .item {
    justify-content: start;
    gap: 9px;
    text-align: left;
    flex: 1;
    min-width: 0;
    padding: 2px 1px;
  }
  .item > span {
    min-width: 0;
  }
  strong,
  small {
    display: block;
  }
  strong {
    font-size: 13px;
    font-weight: 550;
    letter-spacing: -0.018em;
  }
  small,
  time {
    font-size: 12px;
    line-height: 1.38;
    color: var(--muted);
  }
  time {
    margin: 0 8px;
    font-variant-numeric: tabular-nums;
  }
  small.overdue,
  .remove:hover {
    color: var(--danger);
  }
  .item:hover strong {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .pinned {
    color: var(--accent);
    background: var(--tint);
  }
  @container (min-width:610px) {
    .item > span {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(150px, 31%);
      gap: 12px;
      align-items: center;
      flex: 1;
    }
    .item {
      min-height: 32px;
    }
  }
  @container (max-width:500px) {
    time {
      display: none;
    }
  }
  @container (max-width:355px) {
    .actions button.icon {
      width: 27px;
    }
    .item {
      gap: 7px;
    }
  }
</style>
