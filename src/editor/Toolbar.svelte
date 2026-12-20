<script lang="ts">
  import MessageSquarePlus from '@lucide/svelte/icons/message-square-plus'
  import Brackets from '@lucide/svelte/icons/brackets'
  import Network from '@lucide/svelte/icons/network'
  import type { Editor } from '@tiptap/core'
  import {
    Plus,
    Undo2,
    Redo2,
    ChevronDown,
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Link2,
    List,
    ListOrdered,
    ListChecks,
    Quote,
    Table2,
    BookOpen,
    Rows3,
    Columns3,
    Trash2
  } from '../icons'
  let {
    editor,
    stateVersion,
    onfigure,
    onissue,
    onlink,
    onconnections,
    onmenu
  }: {
    editor: Editor
    stateVersion: number
    onfigure: () => void
    onissue: () => void
    onlink: () => void
    onconnections: () => void
    onmenu: (menu: 'link' | 'cite') => void
  } = $props()

  const tools = [
    { name: 'bold', icon: Bold, label: 'Bold', run: () => editor.chain().focus().toggleBold().run() },
    { name: 'italic', icon: Italic, label: 'Italic', run: () => editor.chain().focus().toggleItalic().run() },
    {
      name: 'underline',
      icon: Underline,
      label: 'Underline',
      run: () => editor.chain().focus().toggleUnderline().run()
    },
    {
      name: 'strike',
      icon: Strikethrough,
      label: 'Strikethrough',
      run: () => editor.chain().focus().toggleStrike().run()
    },
    { name: 'link', icon: Link2, label: 'Add or edit link', run: () => onmenu('link') },
    {
      name: 'bulletList',
      icon: List,
      label: 'Bullet list',
      run: () => editor.chain().focus().toggleBulletList().run()
    },
    {
      name: 'orderedList',
      icon: ListOrdered,
      label: 'Numbered list',
      run: () => editor.chain().focus().toggleOrderedList().run()
    },
    {
      name: 'taskList',
      icon: ListChecks,
      label: 'Checklist',
      run: () => editor.chain().focus().toggleTaskList().run()
    },
    {
      name: 'blockquote',
      icon: Quote,
      label: 'Block quote',
      run: () => editor.chain().focus().toggleBlockquote().run()
    },
    {
      name: 'table',
      icon: Table2,
      label: 'Insert table',
      run: () => editor.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()
    }
  ]
  let active = $derived.by(() => {
    void stateVersion
    return new Set(tools.filter((t) => editor.isActive(t.name)).map((t) => t.name))
  })
  let level = $derived.by(() => {
    void stateVersion
    return editor.getAttributes('heading').level ?? 0
  })
  function heading(value: string) {
    if (value === '0') editor.chain().focus().setParagraph().run()
    else
      editor
        .chain()
        .focus()
        .setHeading({ level: Number(value) as 1 | 2 | 3 })
        .run()
  }
</script>

<div class="toolbar">
  <button aria-haspopup="dialog" title="Insert from Sheets or upload an image" onclick={onfigure}>
    <Plus size={16} />Insert
  </button>
  <button title="Add issue (Ctrl + Alt + M)" aria-label="Add issue" onclick={onissue}>
    <MessageSquarePlus size={16} />
  </button>
  <button title="Insert workspace link (&#91;&#91;)" aria-label="Insert workspace link" onclick={onlink}>
    <Brackets size={16} />
  </button>
  <button title="Connections and backlinks" aria-label="Connections" onclick={onconnections}>
    <Network size={16} />
  </button>
  <span></span>
  <button title="Undo" aria-label="Undo" onclick={() => editor.chain().focus().undo().run()}>
    <Undo2 size={16} />
  </button>
  <button title="Redo" aria-label="Redo" onclick={() => editor.chain().focus().redo().run()}>
    <Redo2 size={16} />
  </button>
  <span></span>
  <label>
    <select
      aria-label="Paragraph style"
      value={String(level)}
      onchange={(e) => heading(e.currentTarget.value)}
    >
      <option value="0">Normal text</option>
      <option value="1">Heading 1</option>
      <option value="2">Heading 2</option>
      <option value="3">Heading 3</option>
    </select>
    <ChevronDown size={13} />
  </label>
  {#each tools as t}
    {#if t.name === 'bold' || t.name === 'bulletList'}<span></span>{/if}
    <button title={t.label} aria-label={t.label} aria-pressed={active.has(t.name)} onclick={t.run}>
      <t.icon size={16} />
    </button>
  {/each}
  {#if active.has('table')}
    <button aria-label="Add row" title="Add row" onclick={() => editor.chain().focus().addRowAfter().run()}>
      <Rows3 size={16} />
    </button>
    <button
      aria-label="Add column"
      title="Add column"
      onclick={() => editor.chain().focus().addColumnAfter().run()}
    >
      <Columns3 size={16} />
    </button>
    <button
      aria-label="Delete table"
      title="Delete table"
      onclick={() => editor.chain().focus().deleteTable().run()}
    >
      <Trash2 size={16} />
    </button>
  {/if}
  <span></span>
  <button title="Insert citation" aria-label="Insert citation" onclick={() => onmenu('cite')}>
    <BookOpen size={16} /> Cite
  </button>
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    justify-content: safe center;
    gap: 2px;
    padding: 7px 10px;
    overflow: auto;
    scrollbar-width: thin;
    font-size: 13px;
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  button,
  label {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    border: 0;
    border-radius: 6px;
    height: 32px;
    padding: 0 8px;
    color: var(--ink);
    flex: none;
  }
  label {
    position: relative;
    padding: 0;
  }
  select {
    appearance: none;
    border: 0;
    padding: 0 24px 0 9px;
    color: inherit;
    font: inherit;
    height: 100%;
    background: transparent;
    cursor: pointer;
  }
  option {
    color: var(--ink);
    background: var(--surface);
  }
  label :global(svg) {
    position: absolute;
    right: 7px;
    pointer-events: none;
  }
  button:hover,
  label:hover {
    background: var(--hover);
  }
  button[aria-pressed='true'] {
    box-shadow: inset 0 -2px var(--accent);
    background: var(--tint);
    color: var(--accent);
  }
  span {
    height: 16px;
    width: 1px;
    flex: none;
    margin: 0 5px;
    background: var(--line);
  }
</style>
