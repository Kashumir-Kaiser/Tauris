<script lang="ts">
  import { onMount, tick } from 'svelte'
  import {
    Archive,
    BookOpen,
    CalendarDays,
    Files,
    Folder,
    PanelLeft,
    PencilLine,
    Plus,
    Search,
    Settings2,
    Sparkles,
    Sun,
    X
  } from './icons'
  import More from '@lucide/svelte/icons/ellipsis'
  import Pin from '@lucide/svelte/icons/pin'
  import Tag from '@lucide/svelte/icons/tag'
  import SheetIcon from '@lucide/svelte/icons/sheet'
  import mark from './mark.svg'
  import type { Project } from './api'
  import { shortcuts, type SidebarPreferences } from './sidebar'

  const primary = [
    { label: 'Today', icon: Sun },
    { label: 'Calendar', icon: CalendarDays },
    { label: 'Projects', icon: Folder },
    { label: 'Documents', icon: Files },
    { label: 'Sheets', icon: SheetIcon },
    { label: 'Research', icon: BookOpen },
    { label: 'Entities', icon: Tag }
  ] as const
  const secondary = [
    { label: 'Archive', icon: Archive },
    { label: 'Settings', icon: Settings2 }
  ] as const
  type Destination = (typeof primary | typeof secondary)[number]['label']
  let {
    page,
    selectedProject,
    projects,
    preferences,
    ready,
    mobile = $bindable(),
    attention,
    go,
    showProject,
    search,
    toggle,
    openFocus,
    clearFocus
  }: {
    page: string
    selectedProject: string
    projects: Project[]
    preferences: SidebarPreferences
    ready: boolean
    mobile: boolean
    attention?: { title: string }
    go: (page: Destination | 'Project', id?: string) => void
    showProject: (project?: Project) => void
    search: () => void
    toggle: () => void
    openFocus: () => void
    clearFocus: () => void
  } = $props()

  const rowHeight = 32
  let space = $state(0)
  const ordered = $derived(shortcuts(projects, preferences.pinned, preferences.recent))
  // The last slot is reserved for the searchable project index, even when no shortcuts fit.
  const visible = $derived(ordered.slice(0, Math.max(0, Math.floor(space / rowHeight) - 1)))
  const toggleLabel = $derived(preferences.collapsed ? 'Expand sidebar' : 'Minimize sidebar')
  const activePage = $derived(page === 'Sheet' ? 'Sheets' : page === 'Editor' ? 'Documents' : page)
  const modifier = navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'
  let closeButton = $state<HTMLButtonElement>()
  let drawer = $state<HTMLElement>()

  const narrow = matchMedia('(max-width:850px)')
  let compact = $state(narrow.matches)
  onMount(() => {
    const resize = () => {
      compact = narrow.matches
      if (!compact) mobile = false
    }
    narrow.addEventListener('change', resize)
    return () => narrow.removeEventListener('change', resize)
  })

  $effect(() => {
    if (!mobile || !closeButton) return
    closeButton.focus()
    return () => {
      void tick().then(() => {
        if (
          !mobile &&
          !document.querySelector('dialog[open]') &&
          (document.activeElement === document.body || drawer?.contains(document.activeElement))
        )
          document.querySelector<HTMLButtonElement>('main [aria-label="Open navigation"]')?.focus()
      })
    }
  })

  function keyboard(event: KeyboardEvent) {
    if (!mobile || !drawer || event.key !== 'Tab' || document.querySelector('dialog[open]')) return
    const buttons = [...drawer.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')].filter(
      (el) => el.getClientRects().length
    )
    const first = buttons[0],
      last = buttons.at(-1)
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault()
      last?.focus()
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault()
      first?.focus()
    }
  }
</script>

<svelte:window onkeydown={keyboard} />

{#if mobile}<button class="veil" tabindex="-1" aria-label="Close menu" onclick={() => (mobile = false)}
  ></button>{/if}
{#if !compact || mobile}
  <aside class="sidebar" bind:this={drawer} aria-label="Sidebar" style:--row={rowHeight + 'px'}>
    <div class="brand">
      <img src={mark} width="23" height="23" alt="" /> <span>Tauris</span>
      <button
        class="icon desktop-toggle"
        aria-label={toggleLabel}
        aria-expanded={!preferences.collapsed}
        title={toggleLabel + ' (' + modifier + ' + \\)'}
        onmousedown={(event) => event.preventDefault()}
        onclick={toggle}
      >
        <PanelLeft size={17} />
      </button>
      <button
        bind:this={closeButton}
        class="icon mobile-x"
        aria-label="Close navigation"
        onclick={() => (mobile = false)}
      >
        <X size={18} />
      </button>
    </div>
    <button
      class="row search-btn"
      aria-label={'Search ' + modifier + ' K'}
      aria-keyshortcuts={modifier === '⌘' ? 'Meta+k' : 'Control+k'}
      title="Search workspace"
      data-tip={'Search · ' + modifier + ' K'}
      onclick={search}
    >
      <Search size={16} /><span>Search</span>{' '}<kbd>{modifier} K</kbd>
    </button>
    {#snippet nav(items: typeof primary | typeof secondary, label: string)}
      <nav aria-label={label}>
        {#each items as item}
          <button
            class={['row', { active: activePage === item.label }]}
            aria-current={activePage === item.label ? 'page' : undefined}
            aria-label={item.label}
            data-tip={item.label}
            onclick={() => go(item.label)}
          >
            <item.icon size={17} /><span>{item.label}</span>
          </button>
        {/each}
      </nav>
    {/snippet}
    {@render nav(primary, 'Workspace')}
    <div class="project-label">
      <span>Quick access</span>
      <button
        class="icon"
        data-tip="New project"
        title="New project"
        aria-label="New project"
        onclick={() => showProject()}
      >
        <Plus size={16} />
      </button>
    </div>
    <div class="projects" bind:clientHeight={space} style:visibility={ready && space ? undefined : 'hidden'}>
      {#each visible as project (project.id)}
        {const current = $derived(page === 'Project' && selectedProject === project.id)}
        <div class={['project-nav', { active: current }]}>
          <button
            class="row"
            data-tip={project.name}
            title={project.name}
            aria-label={project.name}
            aria-current={current ? 'page' : undefined}
            onclick={() => go('Project', project.id)}
          >
            <i class="project-dot project-tone" style:--project={project.color}></i>
            <span class="clip">{project.name}</span>
            {#if preferences.pinned.includes(project.id)}<Pin class="pin" size={12} />{/if}
          </button>
          <button
            class="icon project-edit"
            title={'Edit ' + project.name}
            aria-label={'Edit ' + project.name}
            onclick={() => showProject(project)}
          >
            <PencilLine size={14} />
          </button>
        </div>
      {/each}
      <button
        class="row all-projects"
        data-tip="All projects"
        aria-label={page === 'Project' ? 'Browse all projects' : 'All projects'}
        onclick={() => go('Projects')}
      >
        <More size={17} /><span>All projects</span>
      </button>
    </div>
    {#if attention}
      <div class="chat-focus">
        <button
          class="row"
          aria-label={'ChatGPT focus · ' + attention.title}
          data-tip={'ChatGPT focus · ' + attention.title}
          title={'ChatGPT focus · ' + attention.title}
          onclick={openFocus}
        >
          <Sparkles size={16} /><span class="clip">{attention.title}</span>
        </button>
        <button
          class="icon"
          data-tip="Clear ChatGPT focus"
          aria-label="Clear ChatGPT focus"
          title="Clear ChatGPT focus"
          onclick={clearFocus}
        >
          <X size={14} />
        </button>
      </div>
    {/if}
    {@render nav(secondary, 'Utilities')}
  </aside>
{/if}

<style>
  .sidebar {
    --nav-row: var(--row);
    flex: 0 0 200px;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    padding: 0 8px 8px;
    background: var(--paper);
    border-right: 1px solid var(--line);
    font-size: 13px;
    font-weight: 470;
  }
  .sidebar > * {
    flex: none;
  }
  .brand,
  .project-label,
  .chat-focus,
  .project-nav {
    display: flex;
    align-items: center;
  }
  .brand {
    height: var(--toolbar-height);
    padding-inline: 7px 0;
    gap: 8px;
    font-size: 18px;
    letter-spacing: -0.05em;
    font-weight: 630;
    color: var(--heading);
  }
  .brand .icon {
    margin-left: auto;
  }
  .row {
    height: var(--nav-row);
    width: 100%;
    padding: 0 9px;
    justify-content: start;
    gap: 10px;
    border-radius: var(--radius);
    min-width: 0;
  }
  .row :global(svg) {
    color: var(--muted);
  }
  .row.active,
  .project-nav.active {
    background: var(--tint);
    color: var(--accent);
    font-weight: 600;
  }
  .row.active :global(svg),
  .chat-focus .row :global(svg) {
    color: inherit;
  }
  .row:not(.active):hover,
  .project-nav:not(.active):hover,
  .icon:hover {
    background: var(--hover);
  }
  .project-nav .row:hover,
  .chat-focus .row:hover {
    background: transparent;
    color: var(--accent);
  }
  button:focus-visible {
    outline-offset: -2px;
  }
  .search-btn {
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--muted);
    margin: 4px 0 8px;
    font-weight: 440;
  }
  .search-btn:hover {
    border-color: var(--control-border);
  }
  kbd {
    font:
      11px Inter,
      sans-serif;
    margin-left: auto;
  }
  .project-label,
  nav:last-child {
    border-top: 1px solid var(--line);
    margin-top: 8px;
    padding-top: 6px;
  }
  .project-label {
    justify-content: space-between;
    padding-left: 9px;
    font-weight: 560;
    color: var(--muted);
    font-size: 12px;
  }
  .projects {
    flex: 1 1 0;
    min-height: var(--row);
  }
  .project-nav,
  .chat-focus {
    height: var(--row);
    border-radius: var(--radius);
  }
  .project-nav .row,
  .all-projects {
    height: var(--row);
  }
  .project-nav .row,
  .chat-focus .row {
    flex: 1;
    padding-right: 3px;
  }
  .project-nav .row {
    gap: 8px;
  }
  .project-dot {
    display: block;
    flex: none;
    width: 9px;
    height: 9px;
    border-radius: 3px;
    background: var(--project-color);
    margin: 0 4px;
  }
  .project-nav :global(.pin) {
    margin-left: auto;
  }
  .project-edit {
    width: 24px;
    height: 26px;
    opacity: 0;
  }
  .project-nav:hover .project-edit,
  .project-nav:focus-within .project-edit {
    opacity: 1;
  }
  .all-projects {
    color: var(--muted);
  }
  .chat-focus {
    background: var(--tint);
    color: var(--accent);
    font-weight: 520;
  }
  .mobile-x {
    display: none;
  }
  :global(.focused) .sidebar {
    display: none;
  }

  @media (min-width: 851px) {
    :global(.collapsed) .sidebar {
      flex-basis: 48px;
      padding-inline: 6px;
    }
    :global(.collapsed) .brand,
    :global(.collapsed) .project-label,
    :global(.collapsed) .row {
      justify-content: center;
      padding: 0;
    }
    :global(.collapsed) .project-label {
      padding-top: 6px;
    }
    :global(.collapsed) .brand .icon {
      margin: 0;
    }
    :global(.collapsed) .sidebar span,
    :global(.collapsed) .brand img,
    :global(.collapsed) .search-btn kbd,
    :global(.collapsed) .project-edit,
    :global(.collapsed) .project-nav :global(.pin) {
      display: none;
    }
    :global(.collapsed) .project-dot {
      width: 11px;
      height: 11px;
    }
    :global(.collapsed) .chat-focus {
      flex-direction: column;
      height: calc(2 * var(--nav-row));
    }
    :global(.collapsed) .chat-focus .row {
      flex: none;
    }
    :global(.collapsed) [data-tip] {
      position: relative;
    }
    :global(.collapsed) [data-tip]:is(:hover, :focus-visible)::after {
      content: attr(data-tip);
      position: absolute;
      z-index: 55;
      top: 50%;
      transform: translateY(-50%);
      left: calc(100% + 10px);
      padding: 4px 8px;
      color: var(--toast-ink);
      background: var(--toast-bg);
      font:
        500 12px/1.5 Inter,
        sans-serif;
      white-space: nowrap;
      max-width: min(400px, 70vw);
      overflow: hidden;
      text-overflow: ellipsis;
      pointer-events: none;
      border-radius: 5px;
    }
  }
  @media (max-width: 850px) {
    .sidebar,
    .desktop-toggle {
      display: none;
    }
    .mobile-x {
      display: inline-flex;
    }
    :global(.mobile) .sidebar {
      display: flex;
      position: fixed;
      inset: 0 auto 0 0;
      width: min(245px, 90vw);
      z-index: 81;
      padding-inline: 10px;
    }
    .veil {
      position: fixed;
      inset: 0;
      background: var(--backdrop);
      z-index: 80;
    }
    .project-edit {
      opacity: 1;
    }
  }
  @media (pointer: coarse) and (min-height: 650px) {
    .sidebar {
      --nav-row: 40px;
    }
    .project-edit {
      opacity: 1;
    }
  }
  /* Reserve two rows for ChatGPT focus and its clear button on the icon rail. */
  @media (max-height: 559px) {
    .sidebar {
      --nav-row: 28px;
      padding-bottom: 4px;
    }
    .brand {
      height: 34px;
    }
    .search-btn {
      margin: 2px 0;
    }
    .project-label,
    nav:last-child {
      margin-top: 2px;
      padding-top: 2px;
    }
    .sidebar .icon {
      height: 28px;
    }
  }
  @media (max-height: 459px) {
    .sidebar {
      --nav-row: 26px;
    }
    .projects {
      display: none;
    }
    .chat-focus {
      margin-top: auto;
    }
    nav:last-child {
      margin-top: auto;
    }
  }
  @media (max-height: 399px) {
    .sidebar {
      --nav-row: 24px;
    }
    .brand {
      height: 29px;
    }
    .project-label {
      display: none;
    }
  }
  @media (max-height: 359px) {
    .sidebar {
      --nav-row: 20px;
    }
    .sidebar .icon {
      height: 20px;
    }
    .chat-focus {
      height: 22px;
    }
    .brand {
      height: 24px;
    }
  }
  @media print {
    .sidebar,
    .veil {
      display: none !important;
    }
  }
</style>
