<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { call, fail, type Deadline } from '../api'
  import { navigate, type Item } from '../project'
  import type Editor from '../Editor.svelte'
  import type { Note } from '../editor/research'
  import { registerFlush } from '../checkpoints'
  import { FileText, Plus, ChevronRight } from '../icons'

  let {
    projectId,
    version,
    initial,
    selected,
    pending,
    inserted
  }: {
    projectId: string
    version: number
    initial?: string
    selected: (id?: string) => void
    pending?: Note
    inserted: () => void
  } = $props()
  let current = $state.raw<Deadline>(),
    editor = $state<Editor>()
  let documents = $state.raw<Item[]>([]),
    query = $state(''),
    title = $state(''),
    busy = $state(false),
    error = $state('')
  let ready = $state(false)
  export async function flush() {
    await editor?.flush()
  }
  export async function choose() {
    await flush()
    current = undefined
    ready = false
    selected()
  }
  async function open(id: string) {
    busy = true
    error = ''
    try {
      const draft = await call<Deadline & { deadline_id?: string }>('get_document', { document_id: id })
      const deadline = draft.deadline_id
        ? await call<Deadline>('get_deadline', { id: draft.deadline_id })
        : undefined
      current = { ...draft, ...deadline, id, document_id: id, due_local: deadline?.due_local ?? '' }
      selected(id)
    } catch (e) {
      error = String(e)
      selected()
    } finally {
      busy = false
    }
  }
  async function create(event: SubmitEvent) {
    event.preventDefault()
    if (!title.trim() || busy) return
    busy = true
    try {
      const created = await call<{ id: string }>('create_document', {
        project_id: projectId,
        title: title.trim()
      })
      title = ''
      await open(created.id)
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
    }
  }
  onMount(() => {
    if (initial) void open(initial)
    return registerFlush(flush)
  })
  $effect(() => {
    if (current) return
    const args = { kind: 'document', project_id: projectId, query: query.trim(), limit: 60 }
    void version
    let live = true
    const t = setTimeout(
      () => {
        call<Item[]>('list_items', args)
          .then((rows) => {
            if (live) documents = rows
          })
          .catch(fail)
      },
      query ? 150 : 0
    )
    return () => {
      live = false
      clearTimeout(t)
    }
  })
  $effect(() => {
    if (!pending || !editor || !ready) return
    const note = pending
    untrack(() => {
      if (editor?.insertCitation(note)) inserted()
    })
  })
</script>

{#if current}
  {#await import('../Editor.svelte') then { default: Draft }}
    <Draft
      embedded
      bind:this={editor}
      deadline={current}
      {projectId}
      {version}
      onready={() => (ready = true)}
      onmenu={() => {}}
      onedit={() => navigate('document', current!.id, undefined, projectId)}
      onsheets={() => navigate('document', current!.id, undefined, projectId)}
      onopensheet={(id) => navigate('sheet', id, undefined, projectId)}
      onback={() => choose().catch(fail)}
      onopen={(id) => navigate('document', id, undefined, projectId)}
    />
  {:catch e}<p class="error">{String(e)}</p>{/await}
{:else}
  <div class="choose">
    <h3>{pending ? 'Choose a draft to cite this note' : 'Write alongside your source'}</h3>
    <form onsubmit={create}>
      <input placeholder="New draft title" aria-label="New draft title" maxlength="160" bind:value={title} />
      <button class="primary" disabled={!title.trim() || busy}><Plus size={15} />Create draft</button>
    </form>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <h4>Project documents</h4>
    <input type="search" placeholder="Find a document" aria-label="Find a document" bind:value={query} />
    {#each documents as doc}
      <button class="row" disabled={busy} onclick={() => open(doc.id)}>
        <FileText size={16} /><span class="clip">{doc.title}</span><ChevronRight size={14} />
      </button>
    {:else}
      <p class="muted">
        {busy ? 'Opening…' : query ? 'No matching documents.' : 'Create a draft above to start writing.'}
      </p>
    {/each}
  </div>
{/if}

<style>
  .choose {
    padding: 16px;
    overflow: auto;
    height: 100%;
    min-height: 0;
  }
  h3,
  h4 {
    margin: 0 0 12px;
    color: var(--heading);
  }
  h4 {
    margin-top: 22px;
  }
  form,
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  form {
    flex-wrap: wrap;
  }
  input {
    color: var(--ink);
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    padding: 7px 9px;
    width: 100%;
    min-width: 0;
    flex: 1 1 135px;
  }
  .row {
    width: 100%;
    text-align: left;
    padding: 10px 5px;
    border-bottom: 1px solid var(--line);
  }
  .row:hover {
    background: var(--hover);
    color: var(--accent);
  }
  .row span {
    flex: 1;
  }
  p {
    margin: 12px 0;
    overflow-wrap: anywhere;
  }
</style>
