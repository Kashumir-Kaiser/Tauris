import { Extension, type Editor } from '@tiptap/core'
import type { Node } from '@tiptap/pm/model'
import { Plugin, PluginKey, type Selection } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'

export type Segment = {
  block_id: string
  start?: number
  end?: number
  quote?: string
  prefix?: string
  suffix?: string
}
export type DocumentHighlight = { id: string; segments: Segment[]; body: string }
type Run = { position: number; offset: number; length: number }
type Projection = { text: string; runs: Run[] }

// Only inline content participates in the saved offsets. ProseMirror positions
// also count structural boundaries, so track each text or atomic inline run.
function project(block: Node, position: number): Projection {
  let text = ''
  const runs: Run[] = []
  block.descendants((node, pos) => {
    if (!node.isInline) return
    const value = node.text ?? (node.type.name === 'hardBreak' ? '\n' : '\uFFFC')
    runs.push({ position: position + pos + 1, offset: text.length, length: value.length })
    text += value
    return false
  })
  return { text, runs }
}

function offsetAt({ runs, text }: Projection, position: number) {
  for (const run of runs) {
    if (position <= run.position + run.length) return run.offset + Math.max(0, position - run.position)
  }
  return text.length
}

export function selectionSegments(doc: Node, selection: Selection): Segment[] {
  const anchors: Segment[] = []
  const ranges = selection.ranges
    .map((r) => ({ from: r.$from.pos, to: r.$to.pos }))
    .sort((a, b) => a.from - b.from)
  doc.forEach((block, pos) => {
    const matching = ranges.filter((r) => r.from < pos + block.nodeSize && r.to > pos)
    if (!matching.length) return
    const block_id = block.attrs.id
    if (!block_id) throw new Error('Save the draft before adding an issue.')
    if (block.isAtom || selection.empty) {
      anchors.push({ block_id })
      return
    }
    const projection = project(block, pos)
    for (const range of matching) {
      const start = offsetAt(projection, range.from)
      const end = offsetAt(projection, range.to)
      if (start < end) anchors.push({ block_id, start, end, quote: projection.text.slice(start, end) })
    }
  })
  if (!selection.empty && !anchors.length) throw new Error('Select text or a figure to attach an issue.')
  return anchors
}

const issuesKey = new PluginKey<DecorationSet>('issue-highlights')

export const issueHighlights = Extension.create({
  name: 'issueHighlights',
  addProseMirrorPlugins() {
    return [
      new Plugin<DecorationSet>({
        key: issuesKey,
        state: {
          init: () => DecorationSet.empty,
          apply(tr, previous) {
            return tr.getMeta(issuesKey) ?? (tr.docChanged ? previous.map(tr.mapping, tr.doc) : previous)
          }
        },
        props: { decorations: (state) => issuesKey.getState(state) }
      })
    ]
  }
})

// Return only a verified match. An old position after a replacement must
// never cause a different passage to light up.
function resolve(text: string, segment: Segment) {
  const { start = 0, end = 0, quote, prefix, suffix } = segment
  if (!quote || text.slice(start, end) === quote) return [start, end]
  const first = text.indexOf(quote)
  if (first < 0) return
  let match = -1
  const next = text.indexOf(quote, first + 1)
  if (next < 0) return [first, first + quote.length]
  if (!prefix && !suffix) return
  for (let i = first; i !== -1; i = text.indexOf(quote, i + 1)) {
    if (prefix && !text.slice(Math.max(0, i - prefix.length), i).endsWith(prefix)) continue
    if (suffix && !text.startsWith(suffix, i + quote.length)) continue
    if (match >= 0) return
    match = i
  }
  if (match >= 0) return [match, match + quote.length]
}

export function decorations(doc: Node, issues: DocumentHighlight[], focus?: string) {
  if (!issues.length) return DecorationSet.empty
  const byBlock = new Map<string, { issue: DocumentHighlight; segment: Segment }[]>()
  for (const issue of issues) {
    for (const segment of issue.segments ?? []) {
      let entries = byBlock.get(segment.block_id)
      if (!entries) byBlock.set(segment.block_id, (entries = []))
      entries.push({ issue, segment })
    }
  }
  const marks: Decoration[] = []
  doc.forEach((block, pos) => {
    const matches = byBlock.get(block.attrs.id)
    if (!matches) return
    let projection: Projection | undefined
    for (const { issue, segment } of matches) {
      const attrs = {
        class: 'issue-mark' + (focus === issue.id ? ' issue-current' : ''),
        'data-issue': issue.id,
        title: issue.body.slice(0, 160)
      }
      if (segment.start == null || segment.end == null) {
        marks.push(Decoration.node(pos, pos + block.nodeSize, attrs))
        continue
      }
      projection ??= project(block, pos)
      const span = resolve(projection.text, segment)
      if (!span) continue
      const [from, to] = span
      for (const run of projection.runs) {
        const a = Math.max(from - run.offset, 0),
          b = Math.min(to - run.offset, run.length)
        if (b > a) marks.push(Decoration.inline(run.position + a, run.position + b, attrs))
      }
    }
  })
  return DecorationSet.create(doc, marks)
}

export function highlight(editor: Editor, issues: DocumentHighlight[], focus?: string) {
  if (editor.isDestroyed) return
  const { doc, tr } = editor.state
  const set = decorations(doc, issues, focus)
  if (set === DecorationSet.empty && issuesKey.getState(editor.state) === DecorationSet.empty) return
  editor.view.dispatch(tr.setMeta(issuesKey, set).setMeta('addToHistory', false))
}
