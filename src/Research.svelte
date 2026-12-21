<script lang="ts">
  import { untrack } from 'svelte'
  import { fail, type Project } from './api'
  import { ArrowLeft } from './icons'
  import NoteList from './editor/NoteList.svelte'
  import type SourceLibrary from './sources/Library.svelte'
  let {
    onopen,
    version,
    initialNote,
    projects = []
  }: {
    projects?: Project[]
    initialNote?: string
    onopen: (id: string, blockId?: string) => void
    version: number
  } = $props()
  let browsing = $state(false)
  let library = $state<SourceLibrary>()
  let selected = $state(
    untrack(() => {
      try {
        return localStorage.getItem('reading-project') || 'personal'
      } catch {
        return 'personal'
      }
    })
  )
  const project = $derived(
    projects.find((p) => p.id === selected) ??
      projects.find((p) => p.id === 'personal') ??
      projects[0] ?? { id: 'personal', name: 'Personal', color: 'var(--accent)' }
  )
  export async function flush() {
    await library?.flush()
  }
  async function switchProject(id?: string) {
    try {
      await flush()
      if (!id) {
        browsing = false
        return
      }
      selected = id
      try {
        localStorage.setItem('reading-project', id)
      } catch {}
    } catch (e) {
      fail(e)
    }
  }
  $effect(() => {
    if (initialNote) browsing = false
  })
</script>

{#if !browsing}
  <NoteList {version} {onopen} {initialNote} onread={() => (browsing = true)} />
{:else}
  <div class="library-pane">
    <header>
      <h1>Research library</h1>
      <button class="secondary" onclick={() => switchProject()}><ArrowLeft size={15} />All notes</button>
      <select
        aria-label="Library project"
        value={project.id}
        onchange={(e) => switchProject(e.currentTarget.value)}
      >
        {#each projects.length ? projects : [project] as item}
          <option value={item.id}>{item.name}</option>
        {/each}
      </select>
    </header>
    <div class="content">
      {#key project.id}
        {#await import('./sources/Library.svelte') then { default: Library }}
          <Library {project} {version} bind:this={library} />
        {/await}
      {/key}
    </div>
  </div>
{/if}

<style>
  .library-pane {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px var(--page-gutter);
    border-bottom: 1px solid var(--line);
  }
  h1 {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    white-space: nowrap;
    clip-path: inset(50%);
  }
  select {
    max-width: 320px;
    min-width: 0;
    flex: 1;
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    color: var(--ink);
    background: var(--surface);
    font-size: 13px;
    min-height: var(--control-height);
    padding: 5px 8px;
  }
</style>
