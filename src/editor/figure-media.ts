import type { JSONContent } from '@tiptap/core'
import { display } from '../sheets/model'
import type { Figure } from '../sheets/figure'

export function describe(f: Figure) {
  if (!f.sheet_id) return f.title
  const range = f.range?.split(':')
  return [f.title, range?.[0] === range?.[1] ? range?.[0] : f.range, 'Revision ' + f.revision].join(' · ')
}

export function markdownTable(data: Figure['data']) {
  if (!data.length) return ''
  const rows = data.map(
    (row) =>
      '| ' +
      row
        .map((value) =>
          String(value)
            .replaceAll('\\', '\\\\')
            .replaceAll('|', '\\|')
            .replaceAll('<', '&lt;')
            .replaceAll('>', '&gt;')
            .replace(/\r?\n/g, '<br>')
        )
        .join(' | ') +
      ' |'
  )
  rows.splice(1, 0, '| ' + data[0].map(() => '---').join(' | ') + ' |')
  return rows.join('\n')
}

export async function imageUrl(id: string): Promise<string> {
  const { call } = await import('../api')
  const { data } = await call<{ data: string }>('read_file', { id })
  if (data.startsWith('iVBORw0KGgo')) return 'data:image/png;base64,' + data
  if (data.startsWith('/9j/')) return 'data:image/jpeg;base64,' + data
  throw new Error('Expected a PNG or JPEG picture.')
}
export async function figureUrl(f: Figure) {
  if (f.kind === 'image' && f.image) return imageUrl(f.image.id)
  const { renderChart } = await import('../sheets/chartSvg')
  return 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(renderChart(f))
}

export function figureTrail(doc: JSONContent) {
  const figures = doc.content?.filter((block) => block.type === 'figure') ?? []
  if (!figures.length) return ''
  const sections = ['## Figure sources']
  for (const block of figures) {
    const f = block.attrs as Figure
    sections.push('### ' + describe(f).replaceAll('<', '&lt;').replaceAll('>', '&gt;'))
    if (f.sheet_id) sections.push('Sheet ID · ' + f.sheet_id)
    if (f.image)
      sections.push(f.image.name.replaceAll('<', '&lt;').replaceAll('>', '&gt;') + ' · SHA-256 ' + f.image.id)
    else
      sections.push(
        '**Saved values**',
        markdownTable(f.data),
        '**Original entries and formulas**',
        markdownTable(f.formulas)
      )
  }
  return '\n' + sections.join('\n\n') + '\n'
}

export function displayCell(f: Figure, i: number, j: number) {
  return display(f.data[i][j], { raw: f.formulas[i][j], format: f.formats?.[i]?.[j] ?? undefined })
}
