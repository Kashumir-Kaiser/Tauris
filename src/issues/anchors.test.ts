import { describe, expect, it } from 'vitest'
import { Schema } from '@tiptap/pm/model'
import { TextSelection, NodeSelection } from '@tiptap/pm/state'
import { decorations, selectionSegments } from './anchors'

const attrs = { id: { default: null } }
const schema = new Schema({
  nodes: {
    doc: { content: 'block+' },
    paragraph: { group: 'block', content: 'inline*', attrs },
    blockquote: { group: 'block', content: 'block+', attrs },
    figure: { group: 'block', atom: true, attrs },
    citation: { inline: true, atom: true, group: 'inline' },
    internalLink: { inline: true, atom: true, group: 'inline' },
    hardBreak: { inline: true, group: 'inline' },
    text: { group: 'inline' }
  },
  marks: { bold: {} }
})
const text = (value: string) => schema.text(value)
const paragraph = (id: string, value: string) => schema.node('paragraph', { id }, text(value))

describe('issue anchors', () => {
  it('maps rich text, multilingual characters and atomic inline nodes without adding marks to the document', () => {
    const block = schema.node('paragraph', { id: 'a' }, [
      text('💡 '),
      schema.text('A', [schema.mark('bold')]),
      schema.node('citation'),
      schema.node('internalLink'),
      schema.node('hardBreak'),
      text('B and C')
    ])
    const doc = schema.node('doc', null, block)
    const snapshot = doc.toJSON()
    const segments = selectionSegments(doc, TextSelection.create(doc, 4, 9))
    expect(segments).toEqual([{ block_id: 'a', start: 3, end: 8, quote: 'A\uFFFC\uFFFC\nB' }])
    const marks = decorations(doc, [{ id: 'i', body: 'verify', segments }], 'i').find()
    expect(marks.map(({ from, to }) => [from, to])).toEqual([
      [4, 5],
      [5, 6],
      [6, 7],
      [7, 8],
      [8, 9]
    ])
    expect(doc.toJSON()).toEqual(snapshot)
  })
  it('splits selections across top-level blocks and ignores nested structural tokens', () => {
    const q = schema.node('blockquote', { id: 'Q' }, [paragraph('X', 'one'), paragraph('Y', 'two')])
    const doc = schema.node('doc', null, [q, paragraph('P', 'three')])
    const segments = selectionSegments(doc, TextSelection.create(doc, 3, q.nodeSize + 3))
    expect(segments).toEqual([
      { block_id: 'Q', start: 1, end: 6, quote: 'netwo' },
      { block_id: 'P', start: 0, end: 2, quote: 'th' }
    ])
    const matches = decorations(doc, [{ id: 'i', body: 'why?', segments }]).find()
    expect(matches.map((m) => doc.textBetween(m.from, m.to)).sort()).toEqual(['ne', 'th', 'two'])
  })
  it('anchors figures and unselected paragraphs as entire blocks', () => {
    const doc = schema.node('doc', null, [schema.node('figure', { id: 'chart' }), paragraph('P', 'more')])
    const segments = selectionSegments(doc, NodeSelection.create(doc, 0))
    expect(segments).toEqual([{ block_id: 'chart' }])
    expect(decorations(doc, [{ id: 'i', body: 'proof', segments }]).find()).toMatchObject([
      { from: 0, to: 1 }
    ])
    expect(selectionSegments(doc, TextSelection.create(doc, 3))).toEqual([{ block_id: 'P' }])
  })
  it('recovers unique quotes, rejects ambiguous repeats and never highlights a deleted passage', () => {
    const issue = { id: 'i', body: 'why?', segments: [{ block_id: 'P', start: 0, end: 2, quote: 'me' }] }
    const matches = (value: string) =>
      decorations(schema.node('doc', null, paragraph('P', value)), [issue]).find()
    expect(matches('find me')).toMatchObject([{ from: 6, to: 8 }])
    expect(matches('find me or me')).toEqual([])
    expect(matches('other')).toEqual([])
  })
})
