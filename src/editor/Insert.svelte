<script lang="ts">
  import { entityVersion } from '../entities/changes'
  import { onMount } from 'svelte'
  import { X, BookOpen, Link2, Plus } from '../icons'
  import type { Editor } from '@tiptap/core'
  import { searchEntities, entityToken, type Entity } from '../entities/model'
  import { call } from '../api'
  import { type Note, detail, fail } from './research'

  let {
    editor,
    mode,
    deadlineId,
    onclose,
    oncite,
    onentity,
    onfigure,
    onlink,
    onissue,
    onresearch
  }: {
    editor: Editor
    mode: 'link' | 'block' | 'cite'
    deadlineId: string
    onclose: () => void
    oncite: (note: Note) => void
    onentity: (id: string, label: string) => void
    onfigure: () => void
    onlink: () => void
    onissue: () => void
    onresearch: () => void
  } = $props()
  let dialog: HTMLDialogElement
  let input: HTMLInputElement
  let query = $state('')
  let results = $state.raw<Note[]>([])
  let entities = $state.raw<Entity[]>([])
  let all = $state(false)
  let selected = $state(0)
  let loaded = $state(false)
  const blocks = [
    { label: 'Heading 1', run: () => editor.chain().focus().setHeading({ level: 1 }).run() },
    { label: 'Heading 2', run: () => editor.chain().focus().setHeading({ level: 2 }).run() },
    { label: 'Heading 3', run: () => editor.chain().focus().setHeading({ level: 3 }).run() },
    { label: 'Bullet list', run: () => editor.chain().focus().toggleBulletList().run() },
    { label: 'Numbered list', run: () => editor.chain().focus().toggleOrderedList().run() },
    { label: 'Checklist', run: () => editor.chain().focus().toggleTaskList().run() },
    { label: 'Quote', run: () => editor.chain().focus().toggleBlockquote().run() },
    {
      label: 'Table',
      run: () => editor.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()
    },
    { label: 'Add issue', run: () => onissue() },
    { label: 'Workspace link', run: () => onlink() },
    { label: 'Figure · Chart, table or image', run: () => onfigure() },
    { label: 'Code block', run: () => editor.chain().focus().toggleCodeBlock().run() },
    { label: 'Horizontal rule', run: () => editor.chain().focus().setHorizontalRule().run() },
    { label: 'Literal slash', run: () => editor.chain().focus().insertContent('/').run() }
  ]
  let choices = $derived(
    mode === 'block'
      ? blocks.filter((b) => b.label.toLowerCase().includes(query.toLowerCase()))
      : [
          ...entities.map((e) => ({ label: entityToken(e), run: () => onentity(e.id, entityToken(e)) })),
          ...results.map((n) => ({ label: n.title, run: () => oncite(n) }))
        ]
  )
  onMount(() => {
    dialog.showModal()
    if (mode === 'link') query = editor.getAttributes('link').href ?? ''
    input.focus()
  })
  $effect(() => {
    if (mode !== 'cite') return
    void $entityVersion
    const args = { deadline_id: all ? undefined : deadlineId, query, limit: 20 }
    let active = true
    loaded = false
    entities = []
    const t = setTimeout(
      () => {
        Promise.all([
          call<Note[]>('list_notes', args),
          args.query.trim() ? searchEntities(args.query, 6) : []
        ])
          .then(([r, items]) => {
            if (active) entities = items
            if (active) {
              results = r
              selected = 0
              loaded = true
            }
          })
          .catch(fail)
      },
      query.length ? 140 : 0
    )
    return () => {
      active = false
      clearTimeout(t)
    }
  })
  function choose(i: number) {
    if (!choices[i] || (mode === 'cite' && !loaded)) return
    const choice = choices[i]
    onclose()
    choice.run()
  }
  function link(event: SubmitEvent) {
    event.preventDefault()
    if (mode !== 'link') return choose(selected)
    onclose()
    if (!query.trim()) editor.chain().focus().extendMarkRange('link').unsetLink().run()
    else if (editor.state.selection.empty && !editor.isActive('link')) {
      editor
        .chain()
        .focus()
        .insertContent({
          type: 'text',
          text: query.trim(),
          marks: [{ type: 'link', attrs: { href: query.trim() } }]
        })
        .run()
    } else editor.chain().focus().extendMarkRange('link').setLink({ href: query.trim() }).run()
  }
  function keys(e: KeyboardEvent) {
    if (mode !== 'link' && choices.length && ['ArrowUp', 'ArrowDown'].includes(e.key)) {
      e.preventDefault()
      selected = (selected + (e.key === 'ArrowUp' ? -1 : 1) + choices.length) % choices.length
      dialog.querySelectorAll('.choice')[selected]?.scrollIntoView({ block: 'nearest' })
    }
  }
</script>

<dialog bind:this={dialog} oncancel={onclose} aria-label="Insert in draft">
  <form onsubmit={link}>
    <header>
      {#if mode === 'link'}<Link2 size={16} /> Edit link
      {:else if mode === 'cite'}<BookOpen size={16} /> Insert citation or entity
      {:else}<Plus size={16} /> Insert block{/if}
      <button type="button" class="icon" aria-label="Close" onclick={onclose}><X size={16} /></button>
    </header>
    <input
      bind:this={input}
      bind:value={query}
      aria-label={mode === 'link' ? 'Link URL' : 'Filter options'}
      placeholder={mode === 'link' ? 'https://…' : 'Search…'}
      oninput={() => (selected = 0)}
      onkeydown={keys}
      type={mode === 'link' ? 'url' : 'search'}
      pattern={mode === 'link' ? '(https?://|mailto:).+' : undefined}
    />
    {#if mode === 'link'}
      <footer>
        <button type="submit" onclick={() => (query = '')} class="secondary">Remove</button>
        <button type="submit" class="primary">Apply</button>
      </footer>
    {:else}
      <button class="implicit" type="submit" tabindex="-1" aria-hidden="true">Choose</button>
      {#if mode === 'cite'}
        <label><input type="checkbox" bind:checked={all} /> Search all notebooks</label>
      {/if}
      <div class="results">
        {#each choices as choice, i}
          <button type="button" class={['choice', { selected: selected === i }]} onclick={() => choose(i)}>
            {choice.label}
            {#if mode === 'cite'}<small>
                {#if i < entities.length}{entities[i].name} · {entities[i].kind.replace(
                    '_',
                    ' '
                  )}{:else}{detail(results[i - entities.length]) ||
                    results[i - entities.length]?.quote ||
                    results[i - entities.length]?.body}{/if}
              </small>{/if}
          </button>
        {:else}
          {#if mode === 'block' || loaded}<p>No matches</p>{/if}
        {/each}
      </div>
      {#if mode === 'cite'}
        <footer>
          <button
            class="secondary"
            type="button"
            onclick={() => {
              onclose()
              editor.chain().focus().insertContent('@').run()
            }}
          >
            Insert @
          </button>
          <button
            class="primary"
            type="button"
            onclick={() => {
              onclose()
              onresearch()
            }}
          >
            Open research
          </button>
        </footer>
      {/if}
    {/if}
  </form>
</dialog>

<style>
  form > input::placeholder {
    color: var(--muted);
    opacity: 1;
  }
  dialog {
    width: min(390px, 92vw);
    padding: 16px;
    margin: auto;
    border: 1px solid var(--control-border);
    border-radius: 14px;
    background: var(--surface);
    color: var(--ink);
    box-shadow: 0 12px 56px rgb(0 0 0 / 20%);
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  header,
  footer,
  label {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  header {
    margin: 0 0 12px;
    font-weight: 600;
  }
  header button {
    margin-left: auto;
  }
  footer {
    justify-content: space-between;
    margin-top: 16px;
    font-size: 13px;
  }
  form > input {
    width: 100%;
    padding: 9px 12px;
    border: 1px solid var(--control-border);
    border-radius: 8px;
    background: var(--bg);
    color: inherit;
  }
  input[type='checkbox'] {
    accent-color: var(--accent);
  }
  .implicit {
    display: none;
  }
  label {
    font-size: 13px;
    padding: 10px 0 0;
    color: var(--muted);
  }
  .results {
    margin-top: 10px;
    max-height: 42vh;
    overflow: auto;
  }
  .choice {
    display: block;
    width: 100%;
    border-radius: 6px;
    text-align: left;
    padding: 9px 12px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .choice small {
    display: block;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    margin-top: 4px;
  }
  .choice:hover {
    background: var(--hover);
  }
  .choice.selected {
    background: var(--tint);
    color: var(--accent);
    box-shadow: inset 3px 0 var(--accent);
  }
  .choice.selected small {
    color: var(--ink);
  }
  .choice:focus-visible {
    outline-offset: -2px;
  }
  p {
    text-align: center;
    font-size: 13px;
    color: var(--muted);
  }
</style>
