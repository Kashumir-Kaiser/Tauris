<script lang="ts">
  import { untrack } from 'svelte'
  import { flushEmbedded } from '../checkpoints'
  import { call, fail, notify, type Project, type Deadline } from '../api'
  import { focusItem, navigate, type ProjectData, type Item, type Target } from '../project'
  import {
    ArrowLeft,
    ArrowUpRight,
    Folder,
    FolderPlus,
    MessageSquareText,
    PencilLine,
    Search,
    Files,
    BookOpen,
    Plus
  } from '../icons'
  import LayoutGrid from '@lucide/svelte/icons/layout-grid'
  import Pin from '@lucide/svelte/icons/pin'
  import Focus from '@lucide/svelte/icons/focus'
  import Network from '@lucide/svelte/icons/network'
  import Dialog from '../Dialog.svelte'
  import ItemPicker from './ItemPicker.svelte'
  import Overview from './Overview.svelte'
  import Workspace from './Workspace.svelte'
  import Issues from './Issues.svelte'
  import { keyOf, savePlacement, names, type Place } from './items'
  import './projects.css'

  let {
    projects,
    pinned,
    onpin,
    projectId,
    version,
    onproject,
    oncreate,
    onedit,
    ondeadline,
    onstatus,
    target,
    targetTab,
    ontab
  }: {
    projects: Project[]
    pinned: string[]
    onpin: (id: string) => void
    projectId: string
    version: number
    onproject: (id: string) => void
    oncreate: () => void
    onedit: (project: Project) => void
    ondeadline: () => void
    onstatus: (d: Deadline, status: Deadline['status']) => void
    target?: Target
    targetTab?: string
    ontab?: (tab: string) => void
  } = $props()

  const views = [
    { name: 'Overview', id: 'overview', icon: LayoutGrid },
    { name: 'Workspace', id: 'workspace', icon: Files },
    { name: 'Library', id: 'library', icon: BookOpen },
    { name: 'Map', id: 'map', icon: Network },
    { name: 'Issues', id: 'issues', icon: MessageSquareText }
  ] as const
  type View = (typeof views)[number]['id']
  type Action = 'document' | 'sheet' | 'deadline' | 'existing'
  let view = $state<View>('overview')
  let query = $state(''),
    filter = $state(''),
    mapKey = $state(''),
    name = $state('')
  let createMode = $state<Action>(),
    busy = $state(false),
    actionError = $state('')
  let data = $state.raw<ProjectData>(),
    error = $state(''),
    reload = $state(0)
  let panel = $state<HTMLDivElement>()
  const project = $derived(projects.find((p) => p.id === projectId) ?? data?.project)
  const pinSet = $derived(new Set(pinned))
  const search = $derived(query.toLowerCase().trim())
  const visible = $derived(search ? projects.filter((p) => p.name.toLowerCase().includes(search)) : projects)
  const ready = $derived(data?.project.id === projectId ? data : undefined)
  const issueCount = $derived(
    ready?.items.filter((i) => i.kind === 'issue' && i.status !== 'resolved').length || 0
  )
  const changed = () => {
    reload++
  }
  // A saved pin, drag or label only changes a single membership. Avoid
  // transferring the entire graph back from SQLite on every adjustment.
  let pendingRead = false
  const place: Place = (item, patch) => {
    const id = projectId
    return savePlacement(id, item, patch, () => {
      if (!data || data.project.id !== id) return
      if (pendingRead) return changed()
      const items = data.items.map((row) =>
        row.id === item.id && row.kind === item.kind ? { ...row, ...patch } : row
      )
      data = { ...data, items }
    })
  }
  const mapTarget = $derived(mapKey && ready?.items.some((item) => keyOf(item) === mapKey) ? mapKey : '')

  $effect(() => {
    void projectId
    const initial = untrack(() => views.find((v) => v.id === targetTab)?.id)
    view = initial || (target?.kind === 'source' || target?.kind === 'note' ? 'library' : 'overview')
    mapKey = target ? keyOf(target) : ''
    filter = ''
  })

  $effect(() => {
    const id = projectId
    if (!id) return
    void version
    void reload
    let stale = false
    error = ''
    pendingRead = true
    call<ProjectData>('read_project', { project_id: id, limit: 20000 })
      .then((items) => {
        if (!stale) data = items
      })
      .catch((e) => {
        if (!stale) error = e instanceof Error ? e.message : String(e)
      })
      .finally(() => {
        if (!stale) pendingRead = false
      })
    return () => {
      stale = true
    }
  })

  async function go(next: View, itemFilter = '') {
    if (view === 'library' && next !== 'library') {
      try {
        await flushEmbedded()
      } catch (e) {
        fail(e)
        return
      }
    }
    view = next
    ontab?.(next)
    filter = itemFilter
    if (next === 'map') mapKey = ''
    if (panel) panel.scrollTop = 0
  }
  function locate(item: Item) {
    go('map')
    mapKey = keyOf(item)
  }
  function create(mode: Action) {
    if (mode === 'deadline') {
      ondeadline()
      return
    }
    name = ''
    actionError = ''
    createMode = mode
  }
  async function submit() {
    if ((createMode !== 'document' && createMode !== 'sheet') || busy || !name.trim()) return
    const kind = createMode
    busy = true
    try {
      const result = await call<{ id: string }>(kind === 'document' ? 'create_document' : 'create_sheet', {
        title: name.trim(),
        project_id: projectId,
        ...(kind === 'sheet' ? { cells: {} } : {})
      })
      createMode = undefined
      changed()
      navigate(kind, result.id, undefined, projectId)
    } catch (e) {
      actionError = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
  async function attach(item: Item) {
    if (busy) return
    busy = true
    try {
      await call('add_project_item', { project_id: projectId, kind: item.kind, id: item.id })
      createMode = undefined
      changed()
      if (view === 'map') mapKey = keyOf(item)
      else go('workspace')
      notify('Added to ' + project?.name)
    } catch (e) {
      actionError = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

{#snippet projectPin(p: Project)}
  {const active = $derived(pinSet.has(p.id))}
  <button
    class="icon pin"
    title={active ? 'Unpin from sidebar' : 'Pin to sidebar'}
    aria-label={(active ? 'Unpin project ' : 'Pin project ') + p.name}
    aria-pressed={active}
    onclick={() => onpin(p.id)}
  >
    <Pin size={15} fill={active ? 'currentColor' : 'none'} />
  </button>
{/snippet}

{#if !projectId}
  <section class="index">
    <div class="heading index-tools">
      <h1>Projects</h1>
      <span class="count">{visible.length}</span>
      <div class="spacer"></div>
      <label class="project-search">
        <Search size={15} /><input
          type="search"
          placeholder="Find a project"
          aria-label="Find a project"
          bind:value={query}
        />
      </label>
      <button class="primary" aria-label="Create a new project" onclick={oncreate}>
        <Plus size={15} />New project
      </button>
    </div>
    <div class="rows">
      {#each visible as p (p.id)}
        <article class="project-tone" style:--project={p.color}>
          <button
            class="project"
            aria-label={'Open project ' +
              p.name +
              (p.item_count != null ? ' · ' + p.item_count + (p.item_count === 1 ? ' item' : ' items') : '')}
            title={p.name}
            onclick={() => onproject(p.id)}
          >
            <span class="folder"><Folder size={16} /></span>
            <strong class="clip">{p.name}</strong>
            {#if p.item_count != null}<small>
                {p.item_count}
                {p.item_count === 1 ? 'item' : 'items'}
              </small>{/if}
            <ArrowUpRight size={14} />
          </button>
          {@render projectPin(p)}
          <button
            class="icon"
            title="Edit project"
            aria-label={'Edit project ' + p.name}
            onclick={() => onedit(p)}
          >
            <PencilLine size={15} />
          </button>
        </article>
      {:else}
        <div class="project-empty">
          <FolderPlus size={22} /><strong>
            {search ? 'No matching projects' : 'Create a project to get started'}
          </strong>
          {#if search}<button class="secondary" onclick={() => (query = '')}>Clear search</button>{/if}
        </div>
      {/each}
    </div>
  </section>
{:else}
  <section class="project-page">
    <header>
      <div class="heading">
        <button
          class="icon back"
          aria-label="All projects"
          title="All projects"
          onclick={() => onproject('')}
        >
          <ArrowLeft size={16} />
        </button>
        {#if project && project.id === projectId}
          <span class="folder project-tone" style:--project={project.color}><Folder size={16} /></span>
          <h1 class="clip" title={project.name}>{project.name}</h1>
          <button
            class="icon"
            title="Edit project"
            aria-label="Edit project"
            onclick={() => project && onedit(project)}
          >
            <PencilLine size={15} />
          </button>
          {@render projectPin(project)}
          <div class="spacer"></div>
          <button
            class="secondary focus"
            aria-label="Focus for ChatGPT"
            title="Focus project for ChatGPT"
            onclick={() => focusItem('project', projectId).catch(fail)}
          >
            <Focus size={15} /><span>Focus for ChatGPT</span>
          </button>
        {/if}
      </div>
      <nav aria-label="Project views">
        {#each views as tab}
          <button
            aria-current={tab.id === view ? 'page' : undefined}
            onclick={(e) => {
              go(tab.id)
              e.currentTarget.scrollIntoView({ block: 'nearest', inline: 'nearest' })
            }}
          >
            <tab.icon size={15} />{tab.name}
            {#if tab.id === 'issues' && issueCount}<span aria-hidden="true">{issueCount}</span>{/if}
          </button>
        {/each}
      </nav>
    </header>
    <div
      class={['body', { padded: view !== 'library' && view !== 'map', map: view === 'map' }]}
      bind:this={panel}
    >
      {#if error}
        <div class="project-empty" role="alert">
          <p class="error">{error}</p>
          <button class="secondary" onclick={changed}>Try again</button>
        </div>
      {:else if ready}
        {#key projectId}
          {#if view === 'overview'}
            <Overview data={ready} {place} {go} {create} {onstatus} />
          {:else if view === 'workspace'}
            <Workspace data={ready} {filter} {place} {create} {locate} {changed} />
          {:else if view === 'library'}
            {#await import('../sources/Library.svelte') then { default: Library }}
              <Library project={ready.project} version={version + reload} {target} onchanged={changed} />
            {/await}
          {:else if view === 'map'}
            {#await import('./ProjectMap.svelte') then { default: ProjectMap }}
              {#key mapTarget}
                <ProjectMap data={ready} {place} initial={mapTarget} add={() => create('existing')} />
              {/key}
            {/await}
          {:else}
            <Issues {projectId} version={version + reload} />
          {/if}
        {/key}
      {:else}
        <div class="loader">Opening project…</div>
      {/if}
    </div>
  </section>
{/if}

{#if createMode && ready}
  <Dialog
    title={createMode === 'existing' ? 'Add existing item' : 'New ' + createMode}
    close={() => (createMode = undefined)}
  >
    {#if actionError}<p role="alert" class="error">{actionError}</p>{/if}
    {#if createMode === 'existing'}
      <p class="hint">Add an item to {ready.project.name}. Changes stay in sync wherever you use it.</p>
      <ItemPicker
        exclude={ready.items.map(keyOf)}
        kinds={['document', 'deadline', 'sheet', 'note', 'source', 'entity']}
        onpick={attach}
        placeholder="Search all projects"
        autofocus
      />
    {:else}
      <form
        onsubmit={(e) => {
          e.preventDefault()
          submit()
        }}
      >
        <label>
          {names[createMode]} title<input
            bind:value={name}
            required
            maxlength="160"
            placeholder="Enter a title"
          />
        </label>
        <footer>
          <button type="button" class="secondary" disabled={busy} onclick={() => (createMode = undefined)}>
            Cancel
          </button>
          <button class="primary" disabled={busy || !name.trim()}>Create {createMode}</button>
        </footer>
      </form>
    {/if}
  </Dialog>
{/if}

<style>
  .index,
  .project-page {
    container-type: inline-size;
    --gap: var(--page-gutter);
  }
  .index {
    padding: 8px var(--gap) 32px;
  }
  .heading,
  article,
  nav,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .heading {
    min-height: var(--toolbar-height);
    min-width: 0;
  }
  .heading h1 {
    font-size: var(--page-title);
    font-weight: 620;
    color: var(--heading);
    letter-spacing: -0.035em;
  }
  .index-tools {
    flex-wrap: wrap;
    margin-bottom: 8px;
  }
  .count {
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .index-tools .project-search {
    max-width: 290px;
    flex-basis: 230px;
  }
  .rows {
    border-top: 1px solid var(--line);
  }
  article {
    border-bottom: 1px solid var(--line);
    gap: 4px;
    padding: 2px 3px;
  }
  article:hover,
  article:focus-within {
    background: var(--hover);
  }
  .project {
    flex: 1;
    min-height: 40px;
    min-width: 0;
    justify-content: flex-start;
    text-align: left;
    gap: 10px;
    padding: 4px 8px 4px 0;
    color: var(--muted);
  }
  .project strong {
    font-size: 14px;
    font-weight: 555;
    color: var(--ink);
    flex: 1;
    letter-spacing: -0.015em;
  }
  .project:hover strong {
    color: var(--accent);
  }
  .project small {
    font-size: 12px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .folder {
    background: color-mix(in srgb, var(--project-color) 10%, var(--surface));
    color: var(--project-color);
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border-radius: var(--radius);
    flex: none;
  }
  .pin[aria-pressed='true'] {
    color: var(--accent);
    background: var(--tint);
  }
  .project-page {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 300px;
  }
  header {
    padding: 5px var(--gap) 0;
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  .back {
    margin-left: -5px;
  }
  nav {
    overflow-x: auto;
    scrollbar-width: thin;
    gap: clamp(12px, 2cqw, 24px);
    min-width: 0;
  }
  nav button {
    position: relative;
    gap: 6px;
    color: var(--muted);
    font-size: 13px;
    font-weight: 520;
    flex: none;
    padding: 7px 1px 9px;
    outline-offset: -2px;
  }
  nav button:is(:hover, [aria-current]) {
    color: var(--accent);
  }
  nav button[aria-current] {
    font-weight: 630;
  }
  nav button[aria-current]::after {
    content: '';
    position: absolute;
    bottom: 0;
    height: 2px;
    background: currentColor;
    left: 0;
    right: 0;
  }
  nav button span {
    font-size: 11px;
    min-width: 17px;
    padding: 0 5px;
    border-radius: 50px;
    background: var(--tint);
    color: var(--accent);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .body.map {
    overflow: hidden;
  }
  .body.padded {
    padding: 12px var(--gap) 28px;
  }
  .hint {
    font-size: 13px;
    color: var(--muted);
    margin-bottom: 12px;
  }
  form label {
    display: block;
    font-size: 13px;
    color: var(--muted);
    font-weight: 540;
  }
  form input {
    display: block;
    width: 100%;
    margin-top: 5px;
    background: var(--surface);
    border: 1px solid var(--control-border);
    color: var(--ink);
    padding: 6px 9px;
    font-size: 14px;
    border-radius: var(--radius);
  }
  footer {
    justify-content: flex-end;
    margin-top: 15px;
  }
  p {
    overflow-wrap: anywhere;
  }
  @container (max-width:550px) {
    .index-tools .project-search {
      order: 1;
      flex-basis: 100%;
      max-width: none;
    }
    .index-tools {
      padding: 5px 0;
    }
    .focus span,
    nav button :global(svg),
    .project > :global(svg) {
      display: none;
    }
    .heading {
      gap: 4px;
    }
    .heading h1 {
      font-size: 20px;
    }
    .heading .focus {
      padding: 7px;
    }
    .heading .folder {
      margin-right: 3px;
    }
    .project {
      gap: 7px;
    }
    nav {
      gap: 12px;
      justify-content: space-between;
    }
    nav button {
      gap: 3px;
      font-size: 12px;
    }
  }
  @container (max-width:390px) {
    .heading .folder {
      display: none;
    }
    .project {
      display: grid;
      grid-template-columns: 28px minmax(0, 1fr);
      column-gap: 8px;
      row-gap: 0;
    }
    .project .folder {
      grid-row: span 2;
    }
    nav {
      gap: 9px;
    }
    nav button {
      padding-inline: 0;
    }
  }
</style>
