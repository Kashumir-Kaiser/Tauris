<script lang="ts">
  import ToolStrip from './ToolStrip.svelte'
  import type { Tool } from './actions'
  import MessageSquarePlus from '@lucide/svelte/icons/message-square-plus'
  import Brackets from '@lucide/svelte/icons/brackets'
  import Network from '@lucide/svelte/icons/network'
  import type { Editor } from '@tiptap/core'
  import {
    Plus,
    Undo2,
    Redo2,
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

  const formats = { 0: 'Normal text', 1: 'Heading 1', 2: 'Heading 2', 3: 'Heading 3' }
  const toggles = [
    'bold',
    'italic',
    'underline',
    'strike',
    'bulletList',
    'orderedList',
    'taskList',
    'blockquote',
    'link',
    'table'
  ]
  // Transactions fire on every keystroke. Only reallocate commands and
  // calculate their layout if the active formatting actually changes.
  let activeStyles = $derived.by(() => {
    void stateVersion
    return toggles.filter((name) => editor.isActive(name)).join(' ')
  })
  let tools = $derived.by(() => {
    const active = new Set(activeStyles.split(' '))
    const tools: Tool[] = [
      {
        name: 'Undo',
        group: 'history',
        icon: Undo2,
        shortcut: 'Ctrl+Z',
        priority: 1,
        run: () => editor.chain().focus().undo().run()
      },
      {
        name: 'Redo',
        group: 'history',
        icon: Redo2,
        shortcut: 'Ctrl+Y',
        priority: 6,
        run: () => editor.chain().focus().redo().run()
      },
      {
        name: 'Bold',
        group: 'marks',
        icon: Bold,
        priority: 2,
        pressed: active.has('bold'),
        shortcut: 'Ctrl+B',
        run: () => editor.chain().focus().toggleBold().run()
      },
      {
        name: 'Italic',
        group: 'marks',
        icon: Italic,
        priority: 4,
        pressed: active.has('italic'),
        shortcut: 'Ctrl+I',
        run: () => editor.chain().focus().toggleItalic().run()
      },
      {
        name: 'Underline',
        group: 'marks',
        icon: Underline,
        priority: 8,
        pressed: active.has('underline'),
        shortcut: 'Ctrl+U',
        run: () => editor.chain().focus().toggleUnderline().run()
      },
      {
        name: 'Strikethrough',
        group: 'marks',
        icon: Strikethrough,
        priority: 17,
        pressed: active.has('strike'),
        run: () => editor.chain().focus().toggleStrike().run()
      },
      {
        name: 'Bullet list',
        group: 'lists',
        icon: List,
        priority: 7,
        pressed: active.has('bulletList'),
        run: () => editor.chain().focus().toggleBulletList().run()
      },
      {
        name: 'Numbered list',
        group: 'lists',
        icon: ListOrdered,
        priority: 10,
        pressed: active.has('orderedList'),
        run: () => editor.chain().focus().toggleOrderedList().run()
      },
      {
        name: 'Checklist',
        group: 'lists',
        icon: ListChecks,
        priority: 12,
        pressed: active.has('taskList'),
        run: () => editor.chain().focus().toggleTaskList().run()
      },
      {
        name: 'Block quote',
        group: 'lists',
        icon: Quote,
        priority: 16,
        pressed: active.has('blockquote'),
        run: () => editor.chain().focus().toggleBlockquote().run()
      },
      {
        name: 'Add or edit link',
        group: 'insert',
        icon: Link2,
        priority: 11,
        pressed: active.has('link'),
        run: () => onmenu('link')
      },
      {
        name: 'Insert table',
        group: 'insert',
        icon: Table2,
        priority: 14,
        run: () => editor.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()
      }
    ]
    if (active.has('table'))
      tools.push(
        {
          name: 'Add row',
          group: 'insert',
          icon: Rows3,
          priority: 6,
          run: () => editor.chain().focus().addRowAfter().run()
        },
        {
          name: 'Add column',
          group: 'insert',
          icon: Columns3,
          priority: 6,
          run: () => editor.chain().focus().addColumnAfter().run()
        },
        {
          name: 'Delete table',
          group: 'insert',
          icon: Trash2,
          priority: 15,
          run: () => editor.chain().focus().deleteTable().run()
        }
      )
    tools.push(
      {
        name: 'Insert',
        title: 'Insert from Sheets or upload an image',
        group: 'insert',
        icon: Plus,
        priority: 3,
        captionWidth: 73,
        run: onfigure
      },
      {
        name: 'Cite a source',
        title: 'Insert citation',
        caption: 'Cite',
        group: 'insert',
        icon: BookOpen,
        priority: 9,
        captionWidth: 62,
        run: () => onmenu('cite')
      },
      {
        name: 'Add issue',
        group: 'workspace',
        icon: MessageSquarePlus,
        shortcut: 'Ctrl+Alt+M',
        priority: 5,
        caption: 'Issue',
        captionWidth: 69,
        run: onissue
      },
      {
        name: 'Insert workspace link',
        group: 'workspace',
        icon: Brackets,
        priority: 13,
        shortcut: '[[',
        run: onlink
      },
      {
        name: 'Connections',
        title: 'Connections and backlinks',
        group: 'workspace',
        icon: Network,
        priority: 15,
        run: onconnections
      }
    )
    return tools
  })
</script>

<ToolStrip
  label="Document tools"
  {tools}
  formatLabel="Paragraph style"
  {formats}
  value={String(level)}
  onformat={heading}
/>
