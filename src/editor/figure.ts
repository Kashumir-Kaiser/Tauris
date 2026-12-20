import { Node, type Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { mount, unmount } from 'svelte'
import type { Figure } from '../sheets/figure'
import type { SheetMeta } from '../sheets/model'
import Snapshot from './Snapshot.svelte'
import { describe, markdownTable, displayCell } from './figure-media'

export type FigureActions = {
  source: (id: string) => SheetMeta | null | undefined
  open: (id: string) => void
  update: (id: string, figure: Figure) => Promise<void>
  remove: (id: string) => void
}

// Figures are atomic, top-level blocks. Keeping them out of the normal block
// group prevents list and quote commands from nesting an evidence snapshot.
export const DraftDocument = Node.create({
  name: 'doc',
  topNode: true,
  content: '(block | figure)+',
  renderMarkdown: (node, helpers) => helpers.renderChildren(node.content ?? [], '\n\n')
})

export function figureNode(actions: FigureActions) {
  return Node.create({
    name: 'figure',
    atom: true,
    selectable: true,
    isolating: true,
    addAttributes() {
      return {
        kind: { default: 'table' },
        title: { default: '' },
        sheet_id: { default: null },
        revision: { default: null },
        range: { default: null },
        image: { default: null },
        data: { default: [] },
        formulas: { default: [] },
        formats: { default: null }
      }
    },
    renderHTML({ node }) {
      return ['figure', {}, ['figcaption', {}, describe(node.attrs as Figure)]]
    },
    renderText: ({ node }) => describe(node.attrs as Figure),
    renderMarkdown(node) {
      const f = node.attrs as Figure
      const title = describe(f).replaceAll('<', '&lt;').replaceAll('>', '&gt;')
      const image = node.attrs?.exportUrl
      if (image) return '![Figure](' + image + ')\n\n' + title
      return (
        title +
        (f.data.length
          ? '\n\n' + markdownTable(f.data.map((row, i) => row.map((_, j) => displayCell(f, i, j))))
          : '')
      )
    },
    addNodeView() {
      return ({ node }) => {
        const dom = document.createElement('div')
        dom.contentEditable = 'false'
        dom.dataset.id = node.attrs.id
        dom.className = 'figure-block'
        const component = mount(Snapshot, {
          target: dom,
          props: { figure: node.attrs as Figure, blockId: node.attrs.id, actions }
        })
        return {
          dom,
          stopEvent: (e) => e.target instanceof Element && !!e.target.closest('button,summary,details'),
          ignoreMutation: () => true,
          destroy: () => {
            void unmount(component)
          }
        }
      }
    }
  })
}

export function findFigure(editor: Editor, id: string) {
  let pos = -1
  editor.state.doc.forEach((node, offset) => {
    if (node.type.name === 'figure' && node.attrs.id === id) pos = offset
  })
  if (pos < 0) throw new Error('The figure has been removed.')
  return pos
}

export function insertFigure(editor: Editor, figure: Figure, append: boolean) {
  const { tr, schema, doc, selection } = editor.state
  const cursor = selection.$from
  const anchor = append ? doc.lastChild : cursor.node(1)
  const replace = anchor?.type.name === 'paragraph' && !anchor.content.size
  const end = append || !cursor.depth ? (append ? doc.content.size : selection.to) : cursor.after(1)
  const pos = replace ? end - anchor.nodeSize : end
  const node = schema.nodes.figure.create({ ...figure, id: crypto.randomUUID() })
  tr.replaceWith(pos, end, node)
  if (pos + node.nodeSize === tr.doc.content.size)
    tr.insert(tr.doc.content.size, schema.nodes.paragraph.create())
  tr.setSelection(NodeSelection.create(tr.doc, pos))
  editor.view.dispatch(tr.scrollIntoView())
  editor.view.focus()
}

export function sameSnapshot(a: Figure, b: Figure) {
  return (
    a.kind === b.kind &&
    a.sheet_id === b.sheet_id &&
    a.range === b.range &&
    a.revision === b.revision &&
    a.image?.id === b.image?.id
  )
}
