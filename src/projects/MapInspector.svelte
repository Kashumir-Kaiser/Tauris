<script lang="ts">
  import { untrack } from 'svelte'
  import { connections, focusItem, type Item, type ProjectData } from '../project'
  import { fail, notify } from '../api'
  import { ArrowUpRight, ArrowLeft, ArrowRight, Link2, X } from '../icons'
  import Pin from '@lucide/svelte/icons/pin'
  import Focus from '@lucide/svelte/icons/focus'
  import { keyOf, fromKey, toKey, open, detail, type Place } from './items'
  import Glyph from './Glyph.svelte'

  let {
    item,
    data,
    lookup,
    groups,
    depth = $bindable(),
    place,
    select,
    close
  }: {
    item: Item
    data: ProjectData
    lookup: Map<string, Item>
    groups: string[]
    depth: number
    place: Place
    select: (key: string) => void
    close: () => void
  } = $props()
  let label = $state(untrack(() => item.label || '')),
    group = $state(untrack(() => item.group || ''))
  // A remote layout change can arrive while this inspector stays open.
  // Preserve any unsaved input and update only the untouched fields.
  let previousLabel = untrack(() => label),
    previousGroup = untrack(() => group)
  $effect(() => {
    const nextLabel = item.label || ''
    const nextGroup = item.group || ''
    untrack(() => {
      if (label === previousLabel) label = nextLabel
      if (group === previousGroup) group = nextGroup
      previousLabel = nextLabel
      previousGroup = nextGroup
    })
  })
  let saving = $state(false),
    limit = $state(30)
  const projectId = $derived(data.project.id)
  const key = $derived(keyOf(item))
  const links = $derived.by(() => {
    return data.links.flatMap((edge) => {
      const incoming = toKey(edge) === key
      if (!incoming && fromKey(edge) !== key) return []
      const target = lookup.get(incoming ? fromKey(edge) : toKey(edge))
      return target ? [{ target, edge, incoming }] : []
    })
  })
  const changed = $derived(label.trim() !== (item.label || '') || group.trim() !== (item.group || ''))
  async function save() {
    saving = true
    if (await place(item, { label: label.trim(), group: group.trim() })) notify('Map details saved')
    saving = false
  }
</script>

<div class="head">
  <Glyph kind={item.kind} />
  <div>
    <small>{detail(item)}</small>
    <h2 tabindex="-1">{item.title}</h2>
  </div>
  <button class="icon" title="Close" aria-label="Close details" onclick={close}><X size={16} /></button>
</div>
<div class="actions">
  <button class="primary" onclick={() => open(item, projectId)}>Open <ArrowUpRight size={14} /></button>
  <button
    class={['icon', { active: item.pinned }]}
    title={item.pinned ? 'Unpin' : 'Pin to overview'}
    aria-pressed={!!item.pinned}
    aria-label={item.pinned ? 'Unpin' : 'Pin to overview'}
    onclick={() => place(item, { pinned: !item.pinned })}
  >
    <Pin size={16} fill={item.pinned ? 'currentColor' : 'none'} />
  </button>
  <button
    class="icon"
    title="Focus for ChatGPT"
    aria-label="Focus item for ChatGPT"
    onclick={() => focusItem(item.kind, item.id).catch(fail)}
  >
    <Focus size={16} />
  </button>
  <button
    class="icon"
    title="Connections and backlinks"
    aria-label="Manage connections"
    onclick={() => connections(item.kind, item.id, projectId)}
  >
    <Link2 size={17} />
  </button>
</div>
<form
  onsubmit={(e) => {
    e.preventDefault()
    void save()
  }}
>
  <label>Map label<input placeholder={item.title} maxlength="125" bind:value={label} /></label>
  <label>
    Group<input placeholder="Choose or name a group" list="map-groups" maxlength="125" bind:value={group} />
  </label>
  <datalist id="map-groups">
    {#each groups as name}<option value={name}></option>{/each}
  </datalist>
  {#if changed}<button class="secondary" disabled={saving}>Save map details</button>{/if}
</form>
<div class="reach">
  <b>Neighborhood</b>
  <div class="switch" role="group" aria-label="Neighborhood">
    {#each ['All', '1 step', '2 steps'] as text, i}
      <button aria-pressed={depth === i} onclick={() => (depth = i)}>{text}</button>
    {/each}
  </div>
</div>
<div class="link-title">
  <b>Connections · {links.length}</b>
  <button onclick={() => connections(item.kind, item.id, projectId)}>Add link</button>
</div>
<span hidden id="map-incoming">Incoming link</span>
<span hidden id="map-outgoing">Outgoing link</span>
{#each links.slice(0, limit) as { target, edge, incoming }}
  <div class="link">
    <button
      class="neighbor"
      title={'Show ' + target.title + ' on map'}
      aria-describedby={incoming ? 'map-incoming' : 'map-outgoing'}
      onclick={() => select(keyOf(target))}
    >
      <Glyph kind={target.kind} size={13} />
      <span>
        <strong class="clip">{target.label || target.title}</strong>
        <small class="clip">
          {#if incoming}<ArrowLeft size={11} />{:else}<ArrowRight size={11} />{/if}
          {edge.label}{edge.locator ? ' · ' + edge.locator : ''}
        </small>
      </span>
    </button>
    <button
      class="icon"
      aria-label={'Open ' + target.title}
      title="Open item"
      onclick={() => open(target, projectId, incoming ? undefined : edge.locator)}
    >
      <ArrowUpRight size={14} />
    </button>
  </div>
{:else}
  <p>No connections to other items in this project.</p>
{/each}
{#if links.length > limit}<button class="secondary" onclick={() => (limit += 30)}>Show more</button>{/if}

<style>
  .head,
  .actions,
  .link,
  .link-title,
  .neighbor,
  .switch {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head {
    align-items: start;
  }
  .head div,
  .neighbor span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  h2 {
    font-size: 15px;
    line-height: 1.32;
    font-weight: 600;
    letter-spacing: -0.02em;
    margin-top: 2px;
  }
  small,
  p {
    color: var(--muted);
    font-size: 12px;
  }
  .actions {
    margin: 10px 0;
  }
  .actions .primary {
    flex: 1;
    font-size: 12px;
    min-height: var(--control-height);
    padding: 6px 10px;
  }
  .active {
    color: var(--accent);
    background: var(--tint);
  }
  form,
  .reach {
    border-top: 1px solid var(--line);
    padding: 9px 0;
  }
  label {
    display: block;
    color: var(--muted);
    font-size: 12px;
    font-weight: 530;
  }
  input {
    display: block;
    width: 100%;
    margin-top: 4px;
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    padding: 5px 8px;
    min-height: var(--control-height);
    font-size: 12px;
    font-weight: 440;
    min-width: 0;
  }
  label + label,
  .secondary {
    margin-top: 6px;
  }
  .secondary {
    font-size: 12px;
    min-height: 30px;
    padding: 6px 10px;
  }
  .switch {
    background: var(--paper);
    padding: 3px;
    border-radius: 8px;
    gap: 3px;
    margin-top: 5px;
  }
  .switch button {
    flex: 1;
    color: var(--muted);
    font-weight: 500;
    font-size: 12px;
    padding: 5px;
    border-radius: 6px;
  }
  .switch button[aria-pressed='true'] {
    color: var(--on-accent);
    background: var(--accent);
  }
  b {
    font-size: 12px;
    font-weight: 590;
  }
  .link-title {
    justify-content: space-between;
    margin: 6px 0;
  }
  .link-title button {
    color: var(--accent);
    font-size: 12px;
    font-weight: 560;
  }
  .neighbor {
    min-width: 0;
    flex: 1;
    padding: 5px;
    text-align: left;
    border-radius: var(--radius);
  }
  .neighbor:hover,
  .link-title button:hover {
    background: var(--hover);
  }
  strong,
  small {
    display: block;
  }
  strong {
    font-size: 12px;
    font-weight: 560;
  }
  small :global(svg) {
    vertical-align: middle;
  }
</style>
