<script lang="ts">
  import { untrack } from 'svelte'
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
  const visible = $derived(projects.filter((p) => p.name.toLowerCase().includes(query.toLowerCase().trim())))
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

  function go(next: View, itemFilter = '') {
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

{#if !projectId}
  <section class="index">
    <div class="heading">
      <h1>Projects</h1>
      <div class="spacer"></div>
      <button class="primary" aria-label="Create a new project" onclick={oncreate}>
        <Plus size={16} />New project
      </button>
    </div>
    <div class="project-filters">
      <label class="project-search">
        <Search size={15} /><input
          type="search"
          placeholder="Find a project"
          aria-label="Find a project"
          bind:value={query}
        />
      </label>
      <span class="muted">{visible.length} {visible.length === 1 ? 'project' : 'projects'}</span>
    </div>
    <div class="cards">
      {#each visible as p (p.id)}
        <article class="project-tone" style:--project={p.color}>
          <button class="card" aria-label={'Open project ' + p.name} onclick={() => onproject(p.id)}>
            <span class="folder"><Folder size={20} /></span>
            <strong>{p.name}</strong>
            <small>
              {p.item_count != null
                ? p.item_count + ' ' + (p.item_count === 1 ? 'item' : 'items')
                : 'Open project'}
              <ArrowUpRight size={13} />
            </small>
          </button>
          <button
            class="icon settings"
            title="Edit project"
            aria-label={'Edit project ' + p.name}
            onclick={() => onedit(p)}
          >
            <PencilLine size={15} />
          </button>
        </article>
      {:else}
        <div class="project-empty">
          <FolderPlus size={24} /><strong>
            {query ? 'No matching projects' : 'Create a project to get started'}
          </strong>
        </div>
      {/each}
    </div>
  </section>
{:else}
  <section class="project-page">
    <header>
      <button class="back" onclick={() => onproject('')}><ArrowLeft size={13} />All projects</button>
      {#if project && project.id === projectId}
        <div class="heading project-tone" style:--project={project.color}>
          <span class="folder"><Folder size={20} /></span>
          <h1 class="clip" title={project.name}>{project.name}</h1>
          <button
            class="icon"
            title="Edit project"
            aria-label="Edit project"
            onclick={() => project && onedit(project)}
          >
            <PencilLine size={16} />
          </button>
          <div class="spacer"></div>
          <button
            class="secondary focus"
            aria-label="Focus project for ChatGPT"
            title="Focus project for ChatGPT"
            onclick={() => focusItem('project', projectId).catch(fail)}
          >
            <Focus size={16} /><span>Focus for ChatGPT</span>
          </button>
        </div>
      {/if}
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
        kinds={['document', 'deadline', 'sheet', 'note', 'source']}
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
    --gap: clamp(18px, 3vw, 44px);
    container-type: inline-size;
  }
  .index {
    max-width: 1320px;
    margin: auto;
    padding: 32px var(--gap);
  }
  .heading,
  .back,
  nav,
  .card small,
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .heading {
    min-width: 0;
  }
  .heading h1 {
    font-weight: 560;
    font-family: var(--serif);
    font-size: clamp(28px, 3.6cqw, 36px);
    letter-spacing: -0.045em;
    color: var(--heading);
  }
  .index .project-filters {
    margin: 22px 0;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(250px, 100%), 1fr));
    gap: 15px;
  }
  article {
    position: relative;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 15px;
    min-height: 155px;
    box-shadow: 0 1px 3px #14291a05;
  }
  article:hover {
    border-color: var(--control-border);
  }
  .card {
    width: 100%;
    height: 100%;
    text-align: left;
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-start;
    padding: 20px;
    gap: 7px;
    border-radius: inherit;
  }
  .folder {
    background: color-mix(in srgb, var(--project-color) 11%, var(--surface));
    color: var(--project-color);
    width: 38px;
    height: 38px;
    display: grid;
    place-items: center;
    border-radius: 10px;
    flex: none;
  }
  .card strong {
    font-size: 17px;
    line-height: 1.35;
    letter-spacing: -0.025em;
    font-weight: 590;
    overflow-wrap: anywhere;
    max-width: 100%;
    margin-top: 13px;
  }
  .card small {
    margin-top: auto;
    gap: 5px;
    color: var(--muted);
    font-size: 12px;
  }
  .settings {
    position: absolute;
    top: 20px;
    right: 15px;
  }
  .project-page {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 360px;
  }
  header {
    padding: 17px var(--gap) 0;
    border-bottom: 1px solid var(--line);
  }
  .back {
    font-size: 12px;
    color: var(--muted);
    gap: 6px;
    padding: 0 0 5px;
  }
  .back:hover {
    color: var(--accent);
  }
  .heading .spacer {
    flex: 1;
  }
  .heading h1 {
    min-width: 0;
  }
  nav {
    margin-top: 11px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: thin;
    gap: clamp(13px, 2.2vw, 32px);
  }
  nav button {
    position: relative;
    gap: 7px;
    color: var(--muted);
    font-size: 13px;
    font-weight: 520;
    flex: none;
    padding: 9px 1px 13px;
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
    min-width: 19px;
    padding: 1px 6px;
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
    padding: 24px var(--gap) 52px;
  }
  .hint {
    font-size: 13px;
    color: var(--muted);
    margin-bottom: 15px;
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
    margin-top: 6px;
    background: var(--surface);
    border: 1px solid var(--control-border);
    color: var(--ink);
    padding: 9px 11px;
    font-size: 14px;
    border-radius: 9px;
  }
  footer {
    justify-content: flex-end;
    margin-top: 20px;
  }
  p {
    overflow-wrap: anywhere;
  }
  @container (max-width:660px) {
    .focus span,
    nav button :global(svg) {
      display: none;
    }
    .heading h1 {
      font-size: clamp(19px, 5.5cqw, 26px);
      white-space: normal;
      overflow-wrap: anywhere;
      display: -webkit-box;
      -webkit-line-clamp: 2;
      line-clamp: 2;
      -webkit-box-orient: vertical;
    }
    .heading .focus {
      padding: 8px;
    }
    .folder {
      width: 32px;
      height: 32px;
    }
    header {
      padding-top: 12px;
    }
    nav {
      gap: 17px;
    }
    nav button {
      font-size: 12px;
    }
    .body.padded {
      padding-top: 17px;
    }
  }
</style>
