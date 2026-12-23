<script lang="ts">
  import { call, dateKey, decodeAnchor, encodeAnchor, fail, notify, type Project } from '../api'
  import type { Note } from '../editor/research'
  import { navigate, connections, type Item, type Kind } from '../project'
  import { ArrowLeft, ChevronLeft, ChevronRight, Copy, Link2, PencilLine, Plus, Trash2 } from '../icons'
  import Dialog from '../Dialog.svelte'
  import ItemPicker from '../projects/ItemPicker.svelte'
  import Glyph from '../projects/Glyph.svelte'
  import { dateLabel, detail, keyOf, kinds, plural } from '../projects/items'
  import EntityForm from './EntityForm.svelte'
  import {
    categories,
    deadlineGroups,
    entityToken,
    originLabels,
    type Context,
    type Entity,
    type Reference
  } from './model'
  let {
    id,
    version,
    projects,
    onchanged,
    ondelete
  }: {
    id: string
    version: number
    projects: Project[]
    onchanged: () => void
    ondelete: (entity: Entity) => void
  } = $props()

  let data = $state.raw<Context>(),
    deadlines = $state.raw<Context>()
  let revision = $state(0),
    offset = $state(0),
    project = $state(''),
    status = $state(''),
    kind = $state<Kind | ''>('')
  let editing = $state(false),
    adding = $state(false),
    busy = $state(false),
    loading = $state(true),
    error = $state(''),
    tagError = $state('')
  const entity = $derived(data?.entity)
  const due = $derived(
    deadlines?.upcoming && deadlines.past
      ? [
          { label: 'Upcoming deadlines', items: deadlines.upcoming },
          { label: 'Past or completed', items: deadlines.past }
        ]
      : deadlineGroups(deadlines?.items || [])
  )
  const projectNames = $derived(new Map(projects.map((p) => [p.id, p.name])))
  const pageSize = 40
  const active = $derived(Boolean(kind || project || status))
  const includesAgenda = $derived(!status && (!kind || kind === 'deadline'))
  const statuses: Record<string, string[]> = {
    deadline: ['open', 'completed', 'archived'],
    issue: ['open', 'in_review', 'resolved'],
    source: ['ready', 'pending', 'unindexed', 'failed']
  }
  $effect(() => {
    void revision
    void version
    const args = {
      id,
      project_id: project || undefined,
      kind: kind || undefined,
      status: status || undefined,
      today: dateKey(new Date()),
      limit: pageSize,
      offset
    }
    error = ''
    loading = true
    let stale = false
    call<Context>('get_entity_context', args)
      .then((result) => {
        if (stale) return
        if (!result.items.length && args.offset > 0) {
          offset = 0
          return
        }
        data = result
        if (includesAgenda) deadlines = result
      })
      .catch((e) => {
        if (stale) return
        if (String(e).includes('Entity not found')) {
          data = undefined
          deadlines = undefined
          error = 'This entity is unavailable. Check Archive → Trash to restore a recently deleted entity.'
        } else error = String(e)
      })
      .finally(() => {
        if (!stale) loading = false
      })
    return () => {
      stale = true
    }
  })
  $effect(() => {
    // Only a kind or status filter can hide part of the project agenda.
    if (includesAgenda) return
    void revision
    void version
    let stale = false
    call<Context>('get_entity_context', {
      id,
      kind: 'deadline',
      project_id: project || undefined,
      today: dateKey(new Date()),
      limit: 1
    })
      .then((result) => {
        if (!stale) deadlines = result
      })
      .catch((e) => {
        if (!stale && !String(e).includes('Entity not found')) fail(e)
      })
    return () => {
      stale = true
    }
  })
  function filters(type: Kind | '' = '', projectId = '') {
    kind = type
    project = projectId
    status = ''
    offset = 0
  }
  async function copy() {
    if (!entity) return
    try {
      await navigator.clipboard.writeText(entityToken(entity))
      notify('Mention copied')
    } catch {
      notify('Select the mention beside the name to copy it.', true)
    }
  }
  function changed() {
    revision++
    onchanged()
  }
  async function tag(item: Item) {
    if (busy) return
    busy = true
    tagError = ''
    try {
      await call('tag_entity', { kind: item.kind, id: item.id, entity_id: id })
      adding = false
      filters()
      changed()
      notify('Tagged ' + item.title)
    } catch (e) {
      tagError = String(e)
    } finally {
      busy = false
    }
  }
  function jump(item: Reference, locator = item.locator) {
    navigate(item.kind, item.id, locator, item.project_id || undefined)
  }
  async function original(item: Reference) {
    try {
      // Resolve the live range only on click. Reindexing can move the quote.
      const [note] = await call<Note[]>('list_notes', { id: item.id })
      if (!note?.source_id || note.source_id !== item.source_id)
        throw Error('The source for this note has changed. Reopen the note to check its location.')
      const anchor = note.source_anchor
      if (anchor?.status === 'ambiguous' || anchor?.status === 'missing')
        notify('Showing the original page. The exact wording could not be matched.')
      navigate(
        'source',
        note.source_id,
        anchor ? encodeAnchor(anchor) : item.source_locator,
        item.project_id || undefined
      )
    } catch (e) {
      fail(e)
    }
  }
  function location(item: Reference, loc: string, i: number) {
    const anchor = item.kind === 'source' ? decodeAnchor(loc) : undefined
    if (anchor) return 'Page ' + anchor.page + (anchor.paragraph ? ' · ¶' + anchor.paragraph : '')
    if (item.kind === 'document') return 'Passage ' + (i + 1)
    return loc
  }
</script>

<header>
  <button class="back" onclick={() => navigate('entity', '')}><ArrowLeft size={15} />All entities</button>
  <div class="spacer"></div>
  {#if entity}
    <button
      class="icon remove"
      title="Delete entity"
      aria-label="Delete entity"
      onclick={() => entity && ondelete(entity)}
    >
      <Trash2 size={16} />
    </button>
    <button class="icon" title="Edit entity" aria-label="Edit entity" onclick={() => (editing = true)}>
      <PencilLine size={16} />
    </button>
    <button class="secondary" title="Connections and backlinks" onclick={() => connections('entity', id)}>
      <Link2 size={15} />Connections
    </button>
    <button
      class="primary"
      onclick={() => {
        adding = true
        tagError = ''
      }}
    >
      <Plus size={15} />Tag item
    </button>
  {/if}
</header>
{#if error}<p role="alert" class="error">{error}</p>{/if}
{#if entity && data}
  <div class="identity">
    <h1>{entity.name}</h1>
    <button class="token" title="Copy mention" onclick={copy}>
      <span>{entityToken(entity)}</span><Copy size={13} />
    </button>
  </div>
  <p class="metadata">
    {[
      categories[entity.kind],
      entity.exchange,
      entity.aliases.length ? 'Also known as ' + entity.aliases.join(', ') : ''
    ]
      .filter(Boolean)
      .join(' · ')}
  </p>
  <div class="columns">
    <section aria-label="Research activity">
      <div class="title">
        <h2>Research activity</h2>
        <small>{data.total} {data.total === 1 ? 'item' : 'items'}</small>
      </div>
      <div class="controls">
        <select
          bind:value={kind}
          aria-label="Item type"
          onchange={() => {
            offset = 0
            status = ''
          }}
        >
          <option value="">All types</option>
          {#each kinds as k}<option value={k}>{plural(k)}</option>{/each}
        </select>
        <select bind:value={project} aria-label="Filter by project" onchange={() => (offset = 0)}>
          <option value="">All projects</option>
          {#each projects as p}<option value={p.id}>{p.name}</option>{/each}
        </select>
        {#if statuses[kind]}
          <select bind:value={status} aria-label="Status" onchange={() => (offset = 0)}>
            <option value="">All statuses</option>
            {#each statuses[kind] as s}<option value={s}>
                {s[0].toUpperCase() + s.slice(1).replaceAll('_', ' ')}
              </option>{/each}
          </select>
        {/if}
        {#if active}<button class="text" onclick={() => filters()}>Clear</button>{/if}
      </div>
      <div aria-busy={loading}>
        {#each data.items as item (keyOf(item))}
          <article>
            <button class="reference" onclick={() => jump(item)} title={item.title}>
              <Glyph kind={item.kind} size={16} />
              <span>
                <strong>{item.title}</strong>
                <small>
                  {[
                    detail(item),
                    item.project_id && projectNames.get(item.project_id),
                    ...item.origins.map((o) => originLabels[o] || o)
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </small>
              </span>
              <time>{dateLabel(item.updated_at)}</time>
            </button>
            <button
              class="icon"
              title="Connections and backlinks"
              aria-label={'Connections for ' + item.title}
              onclick={() => connections(item.kind, item.id, item.project_id || undefined)}
            >
              <Link2 size={15} />
            </button>
            {#if item.snippet && item.snippet.trim() !== item.title.trim()}
              <button class="snippet" onclick={() => jump(item)}>{item.snippet}</button>
            {/if}
            {#if item.source_id || item.document_id || (item.deadline_id && item.kind !== 'deadline') || item.locators?.length}
              <div class="links">
                {#if item.source_id}<button class="text" onclick={() => original(item)}>
                    Original source
                  </button>{/if}
                {#if item.document_id}<button
                    class="text"
                    onclick={() => navigate('document', item.document_id!)}
                  >
                    Document
                  </button>{/if}
                {#if item.deadline_id && item.kind !== 'deadline'}<button
                    class="text"
                    onclick={() => navigate('deadline', item.deadline_id!)}
                  >
                    Deadline
                  </button>{/if}
                {#each item.locators || [] as loc, i}
                  <button class="text" onclick={() => jump(item, loc)}>{location(item, loc, i)}</button>
                {/each}
              </div>
            {/if}
          </article>
        {:else}
          <div class="empty">
            {#if active}
              <p>No activity matches these filters.</p>
              <button class="text" onclick={() => filters()}>Clear filters</button>
            {:else}
              <p>
                Mention <b>{entityToken(entity)}</b> in a note or draft, or tag an existing item to see it here.
              </p>
            {/if}
          </div>
        {/each}
      </div>
      {#if offset || data.next_offset != null}
        <footer>
          <button
            class="icon"
            aria-label="Previous activity"
            disabled={!offset || loading}
            onclick={() => (offset = Math.max(0, offset - pageSize))}
          >
            <ChevronLeft size={15} />
          </button>{offset + 1}–{offset + data.items.length} of {data.total}<button
            class="icon"
            aria-label="Next activity"
            disabled={data.next_offset == null || loading}
            onclick={() => (offset = data?.next_offset ?? offset)}
          >
            <ChevronRight size={15} />
          </button>
        </footer>
      {/if}
    </section>
    <aside>
      {#each due as group}
        {#if group.items.length || group === due[0]}
          <section>
            <h2>{group.label}</h2>
            {#each group.items.slice(0, 4) as item}
              <button class="event" onclick={() => jump(item)}>
                <strong>{item.title}</strong>
                <small class={{ overdue: group === due[1] && item.status === 'open' }}>{detail(item)}</small>
              </button>
            {:else}
              <p class="muted">No upcoming deadlines.</p>
            {/each}
          </section>
        {/if}
      {/each}
      {#if deadlines && deadlines.deadline_total > 0}
        <button class="text" onclick={() => filters('deadline', project)}>
          View deadlines ({deadlines.deadline_total})
        </button>
      {/if}
      <section>
        <h2>Projects</h2>
        {#each data.projects as p}
          <button
            class="project project-tone"
            style:--project={p.color}
            onclick={() => navigate('project', p.id)}
          >
            <i></i>{p.name}
          </button>
        {:else}
          <p class="muted">Add this entity through Connections to show it on a project map.</p>
        {/each}
      </section>
    </aside>
  </div>
  {#if editing}
    <EntityForm
      {entity}
      onclose={() => (editing = false)}
      onsaved={() => {
        editing = false
        changed()
      }}
    />
  {/if}
  {#if adding}
    <Dialog title="Tag item" close={() => (adding = false)}>
      <p class="muted">Choose an item to tag with {entityToken(entity)}.</p>
      {#if tagError}<p role="alert" class="error">{tagError}</p>{/if}
      <ItemPicker
        onpick={tag}
        kinds={kinds.filter((k) => k !== 'entity')}
        placeholder="Find an item"
        autofocus
      />
    </Dialog>
  {/if}
{:else if loading}
  <p class="muted">Loading entity…</p>
{/if}

<style>
  header,
  .controls,
  .identity,
  .title,
  footer,
  .links {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  header {
    margin-bottom: 14px;
  }
  .remove:hover {
    color: var(--danger);
  }
  button.back,
  .text {
    font-size: 12px;
    font-weight: 520;
    color: var(--accent);
    text-align: left;
  }
  .back:hover,
  .text:hover,
  .reference:hover strong,
  .event:hover strong,
  .snippet:hover,
  .project:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
    color: var(--accent);
  }
  .token {
    font-size: 12px;
    font-weight: 540;
    color: var(--accent);
    padding: 4px 7px;
    border-radius: 5px;
    background: var(--tint);
    max-width: 100%;
    text-align: left;
  }
  .token span {
    user-select: text;
  }
  .identity,
  .metadata,
  .empty,
  article,
  .event,
  .project,
  .muted,
  .error {
    overflow-wrap: anywhere;
  }
  .metadata {
    margin-top: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(228px, 27cqw, 304px);
    gap: clamp(16px, 2.5cqw, 30px);
    margin-top: 20px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }
  h2 {
    font-size: 15px;
  }
  .title {
    justify-content: space-between;
  }
  .controls {
    gap: 6px;
    margin: 12px 0 4px;
  }
  select {
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    min-height: var(--control-height);
    font-size: 12px;
    padding: 4px 7px;
    max-width: min(200px, 100%);
  }
  .controls .text {
    margin-left: 3px;
  }
  .text,
  .snippet {
    min-height: 24px;
  }
  article {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px;
    align-items: start;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  .reference {
    min-width: 0;
    align-items: start;
    justify-content: start;
    text-align: left;
    gap: 10px;
  }
  .reference span {
    flex: 1;
    min-width: 0;
  }
  strong,
  small {
    display: block;
  }
  strong {
    font-size: 13px;
    font-weight: 550;
    color: var(--ink);
    letter-spacing: -0.012em;
  }
  small,
  time,
  footer {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.45;
  }
  time {
    flex: none;
    text-align: right;
    margin-top: 2px;
    font-variant-numeric: tabular-nums;
  }
  .links,
  .snippet {
    grid-column: 1/-1;
    margin-left: 37px;
  }
  .snippet {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    text-align: left;
    font-size: 13px;
    color: var(--muted);
    overflow: hidden;
  }
  .links {
    gap: 3px 12px;
  }
  .links button {
    max-width: 100%;
  }
  .empty {
    text-align: center;
    padding: 30px 8px;
    color: var(--muted);
  }
  footer {
    justify-content: flex-end;
    padding: 8px 0;
  }
  aside {
    border-left: 1px solid var(--line);
    padding-left: clamp(15px, 2cqw, 26px);
    min-width: 0;
  }
  aside h2 {
    margin-bottom: 6px;
  }
  aside section + section,
  aside button + section {
    margin-top: 18px;
  }
  .event,
  .project {
    width: 100%;
    padding: 5px 0;
    text-align: left;
    justify-content: start;
  }
  .event {
    display: block;
    border-bottom: 1px solid var(--line);
  }
  .event:last-of-type {
    border-bottom: 0;
  }
  .project i {
    border-radius: 50%;
    background: var(--project-color);
    width: 7px;
    height: 7px;
    flex: none;
  }
  .overdue {
    color: var(--danger);
  }
  .muted,
  .error {
    margin: 6px 0 10px;
  }
  @container (max-width:750px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
    aside {
      border-left: 0;
      padding-left: 0;
      border-top: 1px solid var(--line);
      padding-top: 14px;
    }
  }
  @container (max-width:525px) {
    .reference {
      flex-wrap: wrap;
      gap: 2px 10px;
    }
    .reference span {
      flex-basis: calc(100% - 42px);
    }
    time {
      flex-basis: 100%;
      text-align: left;
      margin: 0 0 0 37px;
      font-size: 11px;
    }
    .controls select {
      max-width: calc(50% - 4px);
    }
    header {
      gap: 4px;
    }
    .back {
      flex-basis: 100%;
      justify-content: start;
      margin-bottom: 4px;
    }
    .secondary,
    .primary {
      font-size: 12px;
      padding-inline: 8px;
    }
  }
</style>
