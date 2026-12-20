import type { JSONContent } from '@tiptap/core'
import type { Content, ContentText, Decoration, TableCell } from 'pdfmake/interfaces'
import { pdfBlob } from '../pdf'
import { grid, inline, level, span, start } from './exports'

const accent = '#194f40'
function run(n: JSONContent): ContentText {
  const { text, link, marks, citation } = inline(n)
  const decoration: Decoration[] = []
  if (marks.has('underline') || link) decoration.push('underline')
  if (marks.has('strike')) decoration.push('lineThrough')
  return {
    text,
    link,
    ...(marks.has('bold') ? { bold: true } : {}),
    ...(marks.has('italic') ? { italics: true } : {}),
    ...(marks.has('code') ? { background: '#eff4ef' } : {}),
    ...(citation ? { sup: true } : {}),
    ...(citation || link ? { color: accent } : {}),
    ...(decoration.length ? { decoration } : {})
  }
}
function block(n: JSONContent): Content {
  const children = n.content ?? []
  switch (n.type) {
    case 'visual':
      return { image: n.attrs!.url, fit: [480, 560], margin: [0, 6, 0, 4] }
    case 'title':
    case 'heading': {
      const size = n.type === 'title' ? 25 : [18, 15, 13][level(n) - 1]
      return {
        text: children.map(run),
        fontSize: size,
        bold: true,
        color: accent,
        margin: [0, n.type === 'title' ? 0 : 10, 0, 10]
      }
    }
    case 'blockquote':
      return { stack: children.map(block), italics: true, color: accent, margin: [18, 4, 18, 4] }
    case 'codeBlock':
      return {
        text: children.map(run),
        background: '#eff4ef',
        fontSize: 10,
        preserveLeadingSpaces: true,
        margin: [8, 2, 8, 10]
      }
    case 'horizontalRule':
      return {
        canvas: [{ type: 'line', x1: 0, y1: 0, x2: 100, y2: 0, lineWidth: 1, lineColor: '#829c90' }],
        margin: [0, 6, 0, 12]
      }
    case 'bulletList':
      return { ul: children.map(block), margin: [8, 0, 0, 6] }
    case 'orderedList':
      return { ol: children.map(block), start: start(n), margin: [8, 0, 0, 6] }
    case 'taskList':
      return { stack: children.map(block), margin: [8, 0, 0, 6] }
    case 'taskItem':
      return {
        columns: [{ width: 22, text: n.attrs?.checked ? '[x]' : '[ ]' }, { stack: children.map(block) }]
      }
    case 'listItem':
      return { stack: children.map(block) }
    case 'table': {
      const rows = grid(n)
      if (!rows[0]?.length) return ''
      const body: TableCell[][] = rows.map((row) =>
        row.map((cell): TableCell => {
          if (!cell) return {}
          const header = cell.type === 'tableHeader'
          return {
            stack: (cell.content ?? []).map(block),
            colSpan: span(cell, 'colspan'),
            rowSpan: span(cell, 'rowspan'),
            bold: header,
            fillColor: header ? '#e6efe9' : undefined,
            margin: [3, 5, 3, 0]
          }
        })
      )
      return {
        table: {
          headerRows: children[0].content?.every((c) => c.type === 'tableHeader') ? 1 : 0,
          widths: rows[0].map(() => '*'),
          body
        },
        layout: 'lightHorizontalLines',
        margin: [0, 5, 0, 12],
        fontSize: 10
      }
    }
    default:
      return { text: children.length ? children.map(run) : ' ', lineHeight: 1.3, margin: [0, 0, 0, 8] }
  }
}

export function pdf(blocks: JSONContent[]) {
  return pdfBlob(blocks.map(block))
}
