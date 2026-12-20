import type { JSONContent } from '@tiptap/core'
import type { Trail } from './research'
import { prepareFigures } from './exports-figures'

export type Format = 'pdf' | 'docx' | 'txt' | 'html' | 'csv'

export function safeLink(value: unknown): string | undefined {
  if (typeof value !== 'string' || !/^(https?:\/\/|mailto:)/i.test(value)) return
  try {
    return new URL(value).href
  } catch {
    return
  }
}

// Assemble the title and bibliography once so every renderer uses the exact
// evidence revisions referenced in the writing. Uncited notes stay private.
export function exportBlocks(title: string, doc: JSONContent, trail: Trail): JSONContent[] {
  const text = (text: string): JSONContent => ({ type: 'text', text })
  const blocks = [{ type: 'title', content: [text(title)] }, ...(doc.content ?? [])]
  const sources = new Map(trail.citations.map((c) => [c.evidence_id, c.evidence]))
  if (sources.size) {
    blocks.push({ type: 'heading', attrs: { level: 1 }, content: [text('References')] })
    for (const n of sources.values()) {
      const fields = [n.title, n.author, n.published, n.locator, n.attachment?.name].filter(Boolean)
      const content = [text(fields.join(' · '))]
      if (n.url)
        content.push(text(' · '), { ...text(n.url), marks: [{ type: 'link', attrs: { href: n.url } }] })
      blocks.push({ type: 'paragraph', content })
    }
  }
  return blocks
}

export function inline(n: JSONContent) {
  const marks = new Set(n.marks?.map((m) => m.type))
  const link = safeLink(n.marks?.find((m) => m.type === 'link')?.attrs?.href)
  const citation = n.type === 'citation'
  const text =
    n.type === 'internalLink'
      ? String(n.attrs?.label ?? '')
      : citation
        ? '[' + (n.attrs?.label ?? 'Source') + ']'
        : n.type === 'hardBreak'
          ? '\n'
          : (n.text ?? '')
  return { text, marks, link, citation }
}
export function start(n: JSONContent) {
  return Number.isSafeInteger(n.attrs?.start) ? Number(n.attrs?.start) : 1
}
export function span(n: JSONContent, key: 'rowspan' | 'colspan') {
  const width = n.attrs?.[key]
  return Number.isInteger(width) && width > 0 && width <= 1000 ? Number(width) : 1
}
export function level(n: JSONContent) {
  return [1, 2, 3].includes(n.attrs?.level) ? Number(n.attrs?.level) : 1
}

// CSV and pdfmake both require explicit placeholders under merged table cells.
export function grid(table: JSONContent) {
  const rows = (table.content ?? []).map((): Array<JSONContent | null> => [])
  let width = 0
  table.content?.forEach((row, y) => {
    let x = 0
    for (const cell of row.content ?? []) {
      while (rows[y][x] !== undefined) x++
      const h = Math.min(rows.length, y + span(cell, 'rowspan'))
      const w = x + span(cell, 'colspan')
      for (let j = y; j < h; j++) for (let i = x; i < w; i++) rows[j][i] = i === x && j === y ? cell : null
      x = w
      width = Math.max(width, w)
    }
  })
  return rows.map((row) => Array.from({ length: width }, (_, x) => row[x] ?? null))
}

function plain(n: JSONContent): string {
  const children = n.content ?? []
  switch (n.type) {
    case 'text':
    case 'internalLink':
    case 'citation':
    case 'hardBreak': {
      const { text, link } = inline(n)
      return link && link !== text ? text + ' (' + link + ')' : text
    }
    case 'heading':
    case 'title':
    case 'paragraph':
    case 'codeBlock':
      return children.map(plain).join('')
    case 'horizontalRule':
      return '———'
    case 'bulletList':
    case 'orderedList':
    case 'taskList':
      return children
        .map((item, i) => {
          let prefix = '• '
          if (n.type === 'orderedList') prefix = start(n) + i + '. '
          if (n.type === 'taskList') prefix = item.attrs?.checked ? '[x] ' : '[ ] '
          return prefix + plain(item).replaceAll('\n', '\n  ')
        })
        .join('\n')
    case 'blockquote':
      return children
        .map((c) =>
          plain(c)
            .split('\n')
            .map((s) => '> ' + s)
            .join('\n')
        )
        .join('\n')
    case 'tableRow':
      return children.map(plain).join('\t')
    default:
      return children.map(plain).join('\n')
  }
}

function csvField(s: string) {
  // Treat formula-looking text as data in spreadsheet apps. Keep signed
  // decimal numbers numeric and quote embedded commas, quotes and line breaks.
  if (/^\s*[=+@\-＝＋＠－]/u.test(s) && !/^[+-]?\d+(?:\.\d+)?$/.test(s)) s = "'" + s
  return '"' + s.replaceAll('"', '""') + '"'
}
export function csv(blocks: JSONContent[]) {
  const rows: string[][] = []
  const visit = (n: JSONContent) => {
    if (n.type === 'table') {
      if (rows.length) rows.push([])
      for (const row of grid(n)) rows.push(row.map((c) => (c ? plain(c) : '')))
    } else n.content?.forEach(visit)
  }
  blocks.forEach(visit)
  if (!rows.length) {
    rows.push(['Position', 'Block', 'Text'])
    blocks.forEach((b, i) =>
      rows.push([String(i + 1), b.type === 'heading' ? 'Heading ' + level(b) : (b.type ?? ''), plain(b)])
    )
  }
  return rows.map((row) => row.map(csvField).join(',')).join('\r\n') + '\r\n'
}

const escape = (text: string) =>
  text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
function html(n: JSONContent): string {
  const inner = (n.content ?? []).map(html).join('')
  switch (n.type) {
    case 'text':
    case 'internalLink':
    case 'citation': {
      const { text, marks, link, citation } = inline(n)
      let content = escape(text)
      for (const [mark, tag] of Object.entries({
        bold: 'strong',
        italic: 'em',
        strike: 's',
        underline: 'u',
        code: 'code'
      })) {
        if (marks.has(mark)) content = '<' + tag + '>' + content + '</' + tag + '>'
      }
      if (citation) content = '<sup>' + content + '</sup>'
      return link ? '<a href="' + escape(link) + '" rel="noreferrer">' + content + '</a>' : content
    }
    case 'visual':
      return '<img src="' + escape(n.attrs!.url) + '" alt="' + escape(n.attrs!.title) + '">'
    case 'hardBreak':
      return '<br>'
    case 'horizontalRule':
      return '<hr>'
    case 'title':
      return '<h1>' + inner + '</h1>'
    case 'heading':
      return '<h' + (level(n) + 1) + '>' + inner + '</h' + (level(n) + 1) + '>'
    case 'paragraph':
      return '<p>' + (inner || '<br>') + '</p>'
    case 'codeBlock':
      return '<pre><code>' + inner + '</code></pre>'
    case 'blockquote':
      return '<blockquote>' + inner + '</blockquote>'
    case 'bulletList':
      return '<ul>' + inner + '</ul>'
    case 'orderedList':
      return '<ol start="' + start(n) + '">' + inner + '</ol>'
    case 'taskList':
      return '<ul class="tasks">' + inner + '</ul>'
    case 'listItem':
      return '<li>' + inner + '</li>'
    case 'taskItem':
      return '<li>' + (n.attrs?.checked ? '☑ ' : '☐ ') + inner + '</li>'
    case 'table':
      return '<table>' + inner + '</table>'
    case 'tableRow':
      return '<tr>' + inner + '</tr>'
    case 'tableCell':
    case 'tableHeader': {
      const tag = n.type === 'tableCell' ? 'td' : 'th'
      return `<${tag} colspan="${span(n, 'colspan')}" rowspan="${span(n, 'rowspan')}">${inner}</${tag}>`
    }
    default:
      return inner
  }
}
export function standalone(title: string, blocks: JSONContent[]) {
  return `<!doctype html>
<html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'">
<title>${escape(title)}</title>
<style>
body{max-width:70ch;margin:4rem auto;padding:0 6vw;color:#202d28;font:18px/1.6 Georgia,serif;overflow-wrap:anywhere}
h1,h2,h3,h4{color:#193f39;line-height:1.2;break-after:avoid}p,pre{white-space:pre-wrap}
blockquote{border-inline-start:3px solid #246b54;margin-inline:0;padding-inline-start:1em;font-style:italic}
a,sup{color:#175d4c}.tasks{list-style:none}li>p:first-child{display:inline}li{margin-block:.25em}
img{display:block;max-width:100%;height:auto;break-after:avoid}table{border-collapse:collapse;width:100%}th,td{border:1px solid #a3b5aa;padding:.5em;text-align:start}
tr{break-inside:avoid}td p,th p{margin:0}th,pre{background:#eff4ef}pre{padding:1em}
@media print{body{font-size:12pt;margin:0;padding:0;max-width:none}}
</style></head><body><article>${blocks.map(html).join('\n')}</article></body></html>`
}

export async function documentBlob(format: Format, title: string, doc: JSONContent, trail: Trail) {
  const blocks = await prepareFigures(exportBlocks(title, doc, trail), format)
  switch (format) {
    case 'docx':
      return (await import('./exports-word')).word(title, blocks)
    case 'pdf':
      return (await import('./exports-pdf')).pdf(blocks)
    case 'txt':
      return new Blob([blocks.map(plain).join('\n\n') + '\n'], { type: 'text/plain;charset=utf-8' })
    case 'html':
      return new Blob([standalone(title, blocks)], { type: 'text/html;charset=utf-8' })
    case 'csv':
      return new Blob(['\ufeff', csv(blocks)], { type: 'text/csv;charset=utf-8' })
  }
}
