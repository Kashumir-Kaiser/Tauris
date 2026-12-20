import type { JSONContent } from '@tiptap/core'
import {
  AlignmentType,
  BorderStyle,
  Document,
  ExternalHyperlink,
  Footer,
  HeadingLevel,
  ImageRun,
  LevelFormat,
  Packer,
  PageNumber,
  Paragraph,
  Table,
  TableCell,
  TableRow,
  TextRun,
  WidthType,
  type IParagraphOptions,
  type INumberingOptions,
  type ParagraphChild
} from 'docx'
import { inline, level, span, start } from './exports'

const accent = '194F40'
const headings = [HeadingLevel.TITLE, HeadingLevel.HEADING_1, HeadingLevel.HEADING_2, HeadingLevel.HEADING_3]
const heading = (size: number) => ({
  run: { size, bold: true, color: accent },
  paragraph: { keepNext: true, spacing: { before: 240, after: 160 } }
})
const border = { style: BorderStyle.SINGLE, size: 5, color: 'B7C8C1' }
type Context = {
  depth: number
  quote?: boolean
  header?: boolean
  list?: Pick<IParagraphOptions, 'numbering' | 'bullet'>
  task?: string
}

function runs(n: JSONContent, ctx: Context) {
  const children: ParagraphChild[] = ctx.task ? [new TextRun(ctx.task)] : []
  for (const part of n.content ?? []) {
    const { text, marks, link, citation } = inline(part)
    const code = n.type === 'codeBlock' || marks.has('code')
    const parts = text.split('\n').map(
      (line, i) =>
        new TextRun({
          text: line,
          break: i ? 1 : undefined,
          bold: ctx.header || marks.has('bold') || undefined,
          italics: ctx.quote || marks.has('italic') || undefined,
          underline: link || marks.has('underline') ? {} : undefined,
          strike: marks.has('strike') || undefined,
          superScript: citation || undefined,
          color: link || citation ? accent : undefined,
          font: code ? 'Consolas' : undefined,
          shading: code ? { fill: 'EFF4EF' } : undefined
        })
    )
    if (link) children.push(new ExternalHyperlink({ link, children: parts }))
    else children.push(...parts)
  }
  return children
}

export function word(title: string, blocks: JSONContent[]) {
  const config: INumberingOptions['config'][number][] = []
  function block(n: JSONContent, ctx: Context): (Paragraph | Table)[] {
    const children = n.content ?? []
    switch (n.type) {
      case 'visual': {
        const { url, title, width, height } = n.attrs!
        const scale = Math.min(600 / width, 720 / height, 1)
        return [
          new Paragraph({
            keepNext: true,
            children: [
              new ImageRun({
                type: url.startsWith('data:image/png') ? 'png' : 'jpg',
                data: Uint8Array.from(atob(url.split(',')[1]), (c) => c.charCodeAt(0)),
                transformation: {
                  width: Math.max(1, Math.round(width * scale)),
                  height: Math.max(1, Math.round(height * scale))
                },
                altText: { name: title, title, description: title }
              })
            ]
          })
        ]
      }
      case 'table': {
        const rows = children.map(
          (row, index) =>
            new TableRow({
              tableHeader: index === 0 && row.content?.every((c) => c.type === 'tableHeader'),
              children: (row.content ?? []).map((cell) => {
                const header = cell.type === 'tableHeader'
                return new TableCell({
                  columnSpan: span(cell, 'colspan'),
                  rowSpan: span(cell, 'rowspan'),
                  shading: header ? { fill: 'E6EFE9' } : undefined,
                  children: (cell.content ?? []).flatMap((c) => block(c, { depth: 0, header }))
                })
              })
            })
        )
        return [
          new Table({
            rows,
            width: { size: 100, type: WidthType.PERCENTAGE },
            margins: { top: 80, bottom: 80, left: 120, right: 120 },
            borders: {
              top: border,
              right: border,
              bottom: border,
              left: border,
              insideHorizontal: border,
              insideVertical: border
            }
          })
        ]
      }
      case 'bulletList':
      case 'orderedList':
      case 'taskList': {
        const depth = Math.min(8, ctx.depth)
        const reference = 'list-' + config.length
        if (n.type === 'orderedList') {
          config.push({
            reference,
            levels: [
              {
                level: 0,
                format: LevelFormat.DECIMAL,
                text: '%1.',
                start: start(n),
                alignment: AlignmentType.START,
                style: { paragraph: { indent: { left: 540 * (depth + 1), hanging: 320 } } }
              }
            ]
          })
        }
        return children.flatMap((item) =>
          (item.content ?? []).flatMap((part, i) => {
            const child: Context = { ...ctx, depth: depth + 1, list: undefined, task: undefined }
            if (i === 0) {
              if (n.type === 'orderedList') child.list = { numbering: { reference, level: 0 } }
              else if (n.type === 'bulletList') child.list = { bullet: { level: depth } }
              else child.task = item.attrs?.checked ? '[x] ' : '[ ] '
            }
            return block(part, child)
          })
        )
      }
      case 'blockquote':
        return children.flatMap((c) => block(c, { ...ctx, quote: true }))
      case 'horizontalRule':
        return [new Paragraph({ thematicBreak: true })]
      default:
        return [
          new Paragraph({
            heading: n.type === 'title' ? headings[0] : n.type === 'heading' ? headings[level(n)] : undefined,
            ...ctx.list,
            indent: ctx.list ? undefined : { left: 540 * ctx.depth + (ctx.quote ? 340 : 0) },
            border: ctx.quote ? { left: { ...border, color: accent, space: 9, size: 12 } } : undefined,
            children: runs(n, ctx),
            widowControl: true
          })
        ]
    }
  }
  const children = blocks.flatMap((b) => block(b, { depth: 0 }))
  return Packer.toBlob(
    new Document({
      creator: 'Tauris',
      title,
      numbering: { config },
      styles: {
        default: {
          document: {
            run: { font: 'Cambria', size: 23, color: '202D28' },
            paragraph: { spacing: { after: 150, line: 300 } }
          },
          title: heading(46),
          heading1: heading(34),
          heading2: heading(29),
          heading3: heading(25)
        }
      },
      sections: [
        {
          children,
          footers: {
            default: new Footer({
              children: [
                new Paragraph({
                  alignment: AlignmentType.RIGHT,
                  children: [
                    new TextRun({
                      children: [PageNumber.CURRENT, ' / ', PageNumber.TOTAL_PAGES],
                      size: 18,
                      color: '515F58'
                    })
                  ]
                })
              ]
            })
          }
        }
      ]
    })
  )
}
