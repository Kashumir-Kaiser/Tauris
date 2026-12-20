import type { Editor, JSONContent } from '@tiptap/core'
import type { Figure } from '../sheets/figure'
import { describe, figureUrl, displayCell } from './figure-media'
import type { Format } from './exports'

// Work on fresh export nodes. Nothing in a download consults a live sheet.
function table(f: Figure, format: Format): JSONContent {
  return {
    type: 'table',
    content: f.data.map((row, i) => ({
      type: 'tableRow',
      content: row.map((value, j) => ({
        type: i === 0 && typeof value === 'string' ? 'tableHeader' : 'tableCell',
        content: [
          {
            type: 'paragraph',
            content: [{ type: 'text', text: format === 'csv' ? String(value) : displayCell(f, i, j) }]
          }
        ]
      }))
    }))
  }
}

async function visual(f: Figure, format: Format): Promise<JSONContent> {
  let url = await figureUrl(f)
  if (format === 'html') return { type: 'visual', attrs: { title: f.title, url } }
  const image = new Image()
  image.src = url
  await image.decode()
  const { naturalWidth: width, naturalHeight: height } = image

  // Preserve originals for photos. Use a 2× PNG of each chart for readers
  // that do not support embedded SVGs in Word or PDF.
  if (f.kind !== 'image') {
    const canvas = document.createElement('canvas')
    canvas.width = 2 * width
    canvas.height = 2 * height
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('Unable to prepare the chart for download.')
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height)
    url = canvas.toDataURL('image/png')
  }
  return { type: 'visual', attrs: { url, title: f.title, width, height } }
}

export async function prepareFigures(blocks: JSONContent[], format: Format) {
  const out: JSONContent[] = []
  for (const b of blocks) {
    if (b.type !== 'figure') {
      out.push(b)
      continue
    }
    const f = b.attrs as Figure
    const rich = !['csv', 'txt'].includes(format)
    if (rich && f.kind !== 'table') out.push(await visual(f, format))
    else if (f.data.length) out.push(table(f, format))
    const caption = describe(f) + (!rich && f.image ? ' · ' + f.image.name + ' · SHA-256 ' + f.image.id : '')
    out.push({ type: 'paragraph', content: [{ type: 'text', text: caption, marks: [{ type: 'italic' }] }] })
  }
  return out
}

export async function markdownWithFigures(editor: Editor) {
  const doc = editor.getJSON()
  const markdown = editor.markdown
  if (!markdown) return editor.getMarkdown()
  for (const node of doc.content ?? []) {
    if (node.type !== 'figure' || node.attrs?.kind === 'table') continue
    const url = await figureUrl(node.attrs as Figure)
    // Parentheses terminate Markdown URL syntax even inside a data URI.
    node.attrs = { ...node.attrs, exportUrl: url.replaceAll('(', '%28').replaceAll(')', '%29') }
  }
  return markdown.serialize(doc)
}
