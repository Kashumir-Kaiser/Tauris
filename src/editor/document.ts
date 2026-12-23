import { Node, type JSONContent } from '@tiptap/core'
import type { Node as PMNode } from '@tiptap/pm/model'
import StarterKit from '@tiptap/starter-kit'
import { TableKit } from '@tiptap/extension-table'
import { TaskItem, TaskList } from '@tiptap/extension-list'
import { UniqueID } from '@tiptap/extension-unique-id'
import { Markdown } from '@tiptap/markdown'
import { Placeholder } from '@tiptap/extension-placeholder'

import { DraftDocument, figureNode, type FigureActions } from './figure'
import { describe } from './figure-media'
import { entityLinks } from './entityLinks'
import { issueHighlights } from '../issues/anchors'
import type { Figure } from '../sheets/figure'

export interface Revision {
  revision: number
  updated_at: string
  word_count: number
  actor: string
}
export interface Draft extends Revision {
  content: JSONContent
}
export interface Suggestion {
  id: string
  revision: number
  block_id: string | null
  mode: 'append' | 'insert_after' | 'replace' | 'replace_selection'
  issue_id?: string | null
  from?: number
  to?: number
  text: string
  original: string
  reason: string
  created_at: string
}

function linkAttributes({ attrs: { kind, id, label, locator } }: PMNode) {
  return {
    'data-kind': kind,
    'data-target': id,
    'data-label': label,
    'data-locator': locator,
    role: 'link',
    tabindex: '0',
    title: 'Open ' + kind
  }
}

const InternalLink = Node.create({
  name: 'internalLink',
  inline: true,
  group: 'inline',
  atom: true,
  addAttributes() {
    return {
      kind: { default: null, parseHTML: (el) => el.dataset.kind },
      id: { default: null, parseHTML: (el) => el.dataset.target },
      label: { default: '', parseHTML: (el) => el.dataset.label },
      locator: { default: null, parseHTML: (el) => el.dataset.locator }
    }
  },
  parseHTML() {
    return [{ tag: 'span[data-kind][data-target][data-label]' }]
  },
  renderHTML({ node }) {
    return ['span', { class: 'workspace-link', ...linkAttributes(node) }, node.attrs.label]
  },
  addNodeView() {
    const observe = entityLinks()
    return ({ node }) => {
      const dom = document.createElement('span')
      dom.textContent = node.attrs.label
      const render = (active: boolean) => {
        dom.classList.toggle('workspace-link', active)
        for (const [key, value] of Object.entries(linkAttributes(node))) {
          if (active && value != null) dom.setAttribute(key, value)
          else dom.removeAttribute(key)
        }
      }
      if (node.attrs.kind === 'entity') return { dom, destroy: observe(node.attrs.id, render) }
      render(true)
      return { dom }
    }
  },
  renderMarkdown: (node) =>
    '[[' +
    String(node.attrs?.label ?? '')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;') +
    ']]',
  renderText: ({ node }) => node.attrs.label
})

const Citation = Node.create({
  name: 'citation',
  inline: true,
  group: 'inline',
  atom: true,
  addAttributes() {
    return {
      evidence_id: { default: null, parseHTML: (el) => el.dataset.evidence },
      label: { default: '', parseHTML: (el) => el.dataset.label }
    }
  },
  parseHTML() {
    return [{ tag: 'span[data-evidence][data-label]' }]
  },
  renderHTML({ node }) {
    const { label, evidence_id } = node.attrs
    return [
      'span',
      {
        class: 'evidence',
        'data-evidence': evidence_id,
        'data-label': label,
        role: 'button',
        tabindex: 0,
        title: 'View cited evidence'
      },
      '[' + label + ']'
    ]
  },
  renderMarkdown: (node) => '[' + node.attrs?.label + ']',
  renderText: ({ node }) => '[' + node.attrs.label + ']'
})

export function extensions(actions: FigureActions) {
  return [
    DraftDocument,
    issueHighlights,
    InternalLink,
    figureNode(actions),
    StarterKit.configure({
      document: false,
      heading: { levels: [1, 2, 3] },
      link: {
        openOnClick: false,
        defaultProtocol: 'https',
        isAllowedUri: (href, ctx) => /^(https?:\/\/|mailto:)/i.test(href) && ctx.defaultValidate(href)
      },
      trailingNode: false
    }),
    TableKit,
    TaskList,
    TaskItem.configure({ nested: true }),
    Citation,
    UniqueID.configure({
      types: [
        'paragraph',
        'heading',
        'blockquote',
        'codeBlock',
        'horizontalRule',
        'bulletList',
        'orderedList',
        'taskList',
        'figure',
        'table'
      ]
    }),
    Placeholder.configure({
      placeholder: ({ editor }) =>
        editor.isEmpty ? 'Start writing, use / for blocks or @ to cite a source…' : '',
      showOnlyCurrent: true
    }),
    Markdown
  ]
}

// ProseMirror nodes are immutable. Unchanged nodes keep their identity across
// transactions, so save only changed blocks and the order of their IDs.
export function snapshot(doc: PMNode, previous = new Map<string, PMNode>()) {
  const nodes = new Map<string, PMNode>()
  const blocks: JSONContent[] = []
  doc.forEach((node) => {
    const id = node.attrs.id
    if (!id || nodes.has(id)) throw new Error('A block needs a unique ID before this draft can be saved.')
    nodes.set(id, node)
    if (previous.get(id) !== node) blocks.push(node.toJSON())
  })
  return { nodes, blocks, order: [...nodes.keys()] }
}

export function preview(content: JSONContent): string {
  if (content.type === 'figure') return describe(content.attrs as Figure)
  if (content.type === 'internalLink') return content.attrs?.label ?? ''
  if (content.type === 'text') return content.text ?? ''
  if (content.type === 'citation') return '[' + content.attrs?.label + ']'
  if (content.type === 'hardBreak') return '\n'
  return (content.content ?? [])
    .map(preview)
    .join(['heading', 'paragraph', 'codeBlock'].includes(content.type ?? '') ? '' : '\n')
}
