<script lang="ts">
  import { onMount } from 'svelte'
  import { call, notify, type Project } from '../api'
  import { focusItem, type Kind, type Item, type Edge } from '../project'
  import { ArrowLeft, ArrowRight, ArrowUpRight, CalendarDays, FolderPlus, Link2, Plus, X } from '../icons'
  import Focus from '@lucide/svelte/icons/focus'
  import { detail, fromKey, keyOf, toKey, open } from './items'
  import ItemPicker from './ItemPicker.svelte'
  import EntityTags from '../entities/EntityTags.svelte'
  import Glyph from './Glyph.svelte'

  let {
    kind,
    id,
    projectId,
    version,
    close
  }: { kind: Kind; id: string; projectId?: string; version: number; close: () => void } = $props()
  type Data = { item: Item; items: Item[]; links: Edge[]; projects: Project[] }
  type Mode = 'links' | 'add' | 'attach' | 'project'
  let dialog: HTMLDialogElement
  let data = $state.raw<Data>(),
    all = $state.raw<Project[]>([]),
    selected = $state.raw<Item>()
  let revision = $state(0),
    mode = $state<Mode>('links'),
    error = $state(''),
    label = $state(''),
    locator = $state(''),
    reverse = $state(false),
    busy = $state(false)
  let filter = $state(''),
    pageSize = $state(40)
  const source = $derived(kind + ':' + id)
  const lookup = $derived(new Map((data?.items || []).map((item) => [keyOf(item), item])))
  const projects = $derived(all.filter((p) => !data?.projects.some((q) => p.id === q.id)))
  const links = $derived.by(() => {
    const q = filter.trim().toLowerCase()
    return (data?.links || [])
      .map((edge) => {
        const incoming = toKey(edge) === source
        const target = lookup.get(incoming ? fromKey(edge) : toKey(edge))
        return { edge, incoming, target }
      })
      .filter(
        ({ edge, target }) =>
          !q || [target?.title, edge.label, edge.locator].join(' ').toLowerCase().includes(q)
      )
  })
  const groups = $derived([
    { name: 'Connections', items: links.filter((l) => !l.incoming) },
    { name: 'Backlinks', items: links.filter((l) => l.incoming) }
  ])

  onMount(() => {
    const el = dialog
    el.showModal()
    return () => el.close()
  })
  $effect(() => {
    const params = { kind, id }
    void version
    void revision
    let stale = false
    call<Data>('get_connections', params)
      .then((result) => {
        if (!stale) data = result
      })
      .catch((e) => {
        if (!stale) error = String(e)
      })
    return () => {
      stale = true
    }
  })
  $effect(() => {
    if (mode !== 'project') return
    let stale = false
    call<{ projects: Project[] }>('get_context')
      .then((result) => {
        if (!stale) all = result.projects
      })
      .catch((e) => {
        if (!stale) error = String(e)
      })
    return () => {
      stale = true
    }
  })

  function show(next: Mode) {
    error = ''
    selected = undefined
    locator = ''
    reverse = false
    filter = ''
    mode = next
    label = next === 'attach' ? 'Attached to' : 'Related to'
  }
  function leave() {
    if (mode === 'links') close()
    else if (selected) selected = undefined
    else show('links')
  }
  async function write(action: string, params: Record<string, unknown>, message: string) {
    if (busy) return
    busy = true
    try {
      await call(action, params)
      show('links')
      revision++
      notify(message)
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
  function link() {
    if (!selected || !label.trim()) return
    const target = selected
    const [a, b] = reverse ? [target, { kind, id }] : [{ kind, id }, target]
    void write(
      'link_items',
      {
        from_kind: a.kind,
        from_id: a.id,
        to_kind: b.kind,
        to_id: b.id,
        label: label.trim(),
        locator: locator.trim()
      },
      'Connection saved'
    )
  }
  let removing = $state.raw<Edge>()
  function unlink(edge: Edge) {
    const { from_kind, from_id, to_kind, to_id, locator } = edge
    removing = undefined
    void write(
      'unlink_items',
      { from_kind, from_id, to_kind, to_id, locator: locator || '' },
      'Connection removed'
    )
  }
</script>

<dialog
  bind:this={dialog}
  aria-label="Item connections"
  oncancel={(e) => {
    e.preventDefault()
    if (!busy) leave()
  }}
>
  <header>
    {#if mode !== 'links'}<button class="icon" aria-label="Back to connections" onclick={leave}>
        <ArrowLeft size={17} />
      </button>{/if}
    <h2>
      {mode === 'links'
        ? 'Connections'
        : mode === 'project'
          ? 'Add to project'
          : mode === 'attach'
            ? 'Attach to deadline'
            : 'Add connection'}
    </h2>
    <button class="icon" aria-label="Close connections" onclick={close} disabled={busy}>
      <X size={17} />
    </button>
  </header>
  <div class="body">
    {#if error}<p role="alert" class="error">{error}</p>{/if}
    {#if data}
      <div class="identity">
        <Glyph {kind} size={22} />
        <div><small>{detail(data.item)}</small><strong>{data.item.title}</strong></div>
        <button
          class="icon"
          title="Focus for ChatGPT"
          aria-label="Focus for ChatGPT"
          onclick={() =>
            focusItem(kind, id)
              .then(close)
              .catch((e) => (error = String(e)))}
        >
          <Focus size={17} />
        </button>
      </div>
      {#if mode === 'links'}
        <div class="membership">
          {#each data.projects as project}
            <span class="project-tone" style:--project={project.color}><i></i>{project.name}</span>
          {/each}
          {#if kind !== 'issue'}<button onclick={() => show('project')}>
              <FolderPlus size={14} />Add to project
            </button>{/if}
        </div>
        {#if kind !== 'entity'}<EntityTags {kind} {id} {version} text={data.item.title} />{/if}
        <div class="actions">
          <button class="primary" onclick={() => show('add')}><Plus size={15} />Add connection</button>
          {#if kind !== 'deadline' && kind !== 'issue'}<button
              class="secondary"
              onclick={() => show('attach')}
            >
              <CalendarDays size={15} />Attach to deadline
            </button>{/if}
        </div>
        {#if data.links.length > 8}
          <input
            type="search"
            aria-label="Search connections"
            placeholder="Search connections"
            bind:value={filter}
            oninput={() => (pageSize = 40)}
          />
        {/if}
        {#each groups as group}
          <h3>{group.name}<span>{group.items.length}</span></h3>
          {#each group.items.slice(0, pageSize) as { target, incoming, edge }}
            <div class="relation">
              <button
                class="jump"
                disabled={!target}
                onclick={() => {
                  if (target) {
                    close()
                    open(target, target.project_id || projectId, incoming ? undefined : edge.locator)
                  }
                }}
              >
                {#if target}<Glyph kind={target.kind} size={15} />{/if}
                <div>
                  <b>{target?.title || 'Item unavailable'}</b>
                  <small>
                    {incoming ? '←' : '→'}
                    {edge.label}{edge.locator ? ' · ' + edge.locator : ''}{edge.manual ? '' : ' · Automatic'}
                  </small>
                </div>
                <ArrowUpRight size={14} />
              </button>
              {#if edge.manual}
                <button
                  class="icon remove"
                  title="Remove connection"
                  aria-label={'Remove connection with ' + target?.title}
                  disabled={busy}
                  onclick={() => (removing = edge)}
                >
                  <X size={15} />
                </button>
              {/if}
            </div>
            {#if removing === edge}
              <div class="confirm">
                Remove this link?
                <button onclick={() => (removing = undefined)}>Cancel</button>
                <button class="remove" onclick={() => unlink(edge)}>Remove</button>
              </div>
            {/if}
          {:else}
            <p>
              {filter
                ? 'No matching links.'
                : group.name === 'Backlinks'
                  ? 'Items that reference this one will appear here.'
                  : 'No outgoing links yet.'}
            </p>
          {/each}
          {#if group.items.length > pageSize}<button class="secondary" onclick={() => (pageSize += 40)}>
              Show more
            </button>{/if}
        {/each}
      {:else if mode === 'project'}
        {#each projects as project}
          <button
            disabled={busy}
            class="project-tone add-project"
            style:--project={project.color}
            onclick={() =>
              write('add_project_item', { kind, id, project_id: project.id }, 'Added to ' + project.name)}
          >
            <i></i>{project.name}<Plus size={15} />
          </button>
        {:else}<p>There are no more projects to add this item to.</p>{/each}
      {:else if !selected}
        <ItemPicker
          project_id={mode === 'add' ? projectId : undefined}
          exclude={[source]}
          kinds={mode === 'attach' ? ['deadline'] : undefined}
          placeholder={mode === 'attach' ? 'Find a deadline' : 'Find an item to connect'}
          autofocus
          onpick={(item) => (selected = item)}
        />
      {:else}
        <form
          onsubmit={(e) => {
            e.preventDefault()
            link()
          }}
        >
          {#if mode === 'add'}
            <label>
              Direction<select bind:value={reverse}>
                <option value={false}>From this item</option><option value={true}>To this item</option>
              </select>
            </label>
            <label>Relationship<input required bind:value={label} placeholder="Related to" /></label>
          {:else}<div class="attached"><Link2 size={14} /> Attached to</div>{/if}
          <div class="identity target">
            {#if reverse}<ArrowLeft size={15} />{:else}<ArrowRight size={15} />{/if}
            <Glyph kind={selected.kind} />
            <div><small>{detail(selected)}</small><strong>{selected.title}</strong></div>
            <button
              type="button"
              class="icon"
              aria-label="Choose another item"
              onclick={() => (selected = undefined)}
            >
              <X size={15} />
            </button>
          </div>
          {#if mode === 'add'}
            <label>
              Location in target · optional<input
                bind:value={locator}
                placeholder="Page, slide or cell range"
              />
            </label>
          {/if}
          <footer>
            <button type="button" class="secondary" onclick={() => show('links')}>Cancel</button>
            <button class="primary" disabled={busy || !label.trim()}>
              {mode === 'attach' ? 'Attach' : 'Save connection'}
            </button>
          </footer>
        </form>
      {/if}
    {:else if !error}<p>Loading connections…</p>{/if}
  </div>
</dialog>

<style>
  dialog {
    color: var(--ink);
    background: var(--surface);
    border: 0;
    border-left: 1px solid var(--line);
    padding: 0;
    width: min(420px, 100vw);
    max-width: 100vw;
    height: 100dvh;
    max-height: 100dvh;
    margin: 0 0 0 auto;
    box-shadow: -14px 0 64px #0c261924;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  header,
  .identity,
  .membership,
  .relation,
  .jump,
  .actions,
  .confirm,
  .attached,
  footer,
  .add-project {
    display: flex;
    gap: 9px;
    align-items: center;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--surface);
    min-height: var(--toolbar-height);
    padding: 8px 15px;
    border-bottom: 1px solid var(--line);
  }
  h2,
  .identity div,
  .jump div {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .body {
    padding: 15px;
    overflow-wrap: anywhere;
  }
  .identity {
    margin-bottom: 12px;
    gap: 9px;
  }
  .identity strong {
    display: block;
    font-size: 16px;
    font-weight: 590;
    line-height: 1.3;
    letter-spacing: -0.035em;
    margin-top: 2px;
  }
  .identity.target {
    background: var(--paper);
    border-radius: var(--radius);
    padding: 9px;
    margin: 10px 0;
  }
  .target strong {
    font-size: 14px;
    letter-spacing: -0.02em;
  }
  .membership,
  .actions,
  footer {
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  .membership span,
  .membership button,
  .confirm button {
    font-size: 12px;
    padding: 5px 9px;
    color: var(--accent);
    font-weight: 530;
    border-radius: 6px;
  }
  .membership span,
  .membership button:hover,
  .add-project:hover {
    background: var(--hover);
  }
  .membership span {
    color: var(--ink);
    max-width: 100%;
  }
  .project-tone i {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--project-color);
    margin-right: 7px;
  }
  .add-project {
    padding: 7px 9px;
    width: 100%;
    justify-content: flex-start;
    border-radius: var(--radius);
    gap: 4px;
    text-align: left;
  }
  .add-project :global(svg) {
    margin-left: auto;
  }
  .actions {
    gap: 8px;
  }
  .actions button {
    padding: 5px 10px;
    font-size: 12.5px;
  }
  h3 {
    font-size: 14px;
    letter-spacing: -0.015em;
    margin: 15px 0 5px;
  }
  h3 span {
    margin-left: 7px;
    color: var(--muted);
    font-weight: 470;
  }
  small,
  p,
  .attached {
    font-size: 12px;
    color: var(--muted);
  }
  p {
    padding: 7px 0 10px;
  }
  p.error {
    color: var(--danger);
  }
  .jump {
    flex: 1;
    min-width: 0;
    justify-content: start;
    padding: 5px 7px;
    text-align: left;
    border-radius: var(--radius);
    gap: 8px;
  }
  .jump b,
  .jump small {
    display: block;
  }
  .jump b {
    font-size: 13px;
    font-weight: 560;
  }
  .jump:hover {
    background: var(--hover);
  }
  .confirm {
    font-size: 12px;
    background: var(--paper);
    padding: 5px 9px;
    border-radius: var(--radius);
    justify-content: flex-end;
  }
  .confirm button:first-child {
    margin-left: auto;
  }
  button.remove,
  .confirm .remove {
    color: var(--danger);
  }
  input,
  select {
    background: var(--surface);
    color: var(--ink);
    width: 100%;
    padding: 5px 9px;
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    font-size: 13px;
    margin-top: 6px;
  }
  label {
    display: block;
    margin: 12px 0;
    color: var(--muted);
    font-size: 12px;
    font-weight: 550;
  }
  footer {
    justify-content: flex-end;
    margin-top: 14px;
  }
</style>
