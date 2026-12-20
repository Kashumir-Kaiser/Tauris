import { chartData, chartGeometry, truncate } from './chart'
import { address, cellLimit, columns, position, rows, type Cells } from './model'
import type { Figure } from './figure'

// All data-derived strings go into text nodes, never element names, attributes or CSS.
function xml(text: string) {
  return text
    .replace(/[^\u0009\u000a\u000d\u0020-\ud7ff\ue000-\ufffd\u{10000}-\u{10ffff}]/gu, '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;')
}

const palette = ['#194f40', '#664593', '#835110', '#982f25', '#165886', '#743359', '#376525', '#584b76']
const color = (i: number) => palette[i % palette.length]
const width = 760

type ChartFigure = Pick<Figure, 'kind' | 'title' | 'data'> &
  Partial<Pick<Figure, 'range' | 'formulas' | 'formats'>>

export function renderChart(figure: ChartFigure): string {
  const { title, data } = figure
  const bars = figure.kind === 'bar'
  const chartTitle = title || (bars ? 'Bar chart' : 'Line chart')
  const svg = (height: number, content: string) =>
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img">
      <title>${xml(chartTitle)}</title>
      <rect width="${width}" height="${height}" fill="#ffffff"/>
      <g font-family="Arial, sans-serif" font-size="12" fill="#46574d">
        <text x="24" y="32" font-size="18" font-weight="bold" fill="#183c30">${xml(truncate(chartTitle, 64))}</text>
        ${content}
      </g>
    </svg>`
  // An old or incomplete document should still open even if its chart is invalid.
  const empty = () => svg(96, '<text x="24" y="61">No numeric chart data.</text>')
  if (!Array.isArray(data) || !data.length || data.length > rows) return empty()
  const count = data.reduce((n, row) => (Array.isArray(row) ? Math.max(n, row.length) : n), 0)
  if (!count || count > columns || data.length * count > cellLimit) return empty()
  let p: ReturnType<typeof chartGeometry>
  try {
    const first = figure.range?.split(':')[0] || 'A1'
    const origin = position(first)
    const last = address(origin.row + data.length - 1, origin.col + count - 1)
    const values: Record<string, string | number | boolean> = {}
    const cells: Cells = {}
    data.forEach((row, r) => {
      if (!Array.isArray(row)) return
      row.forEach((v, c) => {
        const id = address(origin.row + r, origin.col + c)
        values[id] = v
        cells[id] = { raw: figure.formulas?.[r]?.[c] ?? '', format: figure.formats?.[r]?.[c] ?? undefined }
      })
    })
    const plot = chartData(first + ':' + last, values, cells)
    p = chartGeometry(plot, width - 48, bars, color)
  } catch {
    return empty()
  }

  const body: string[] = ['<g transform="translate(24,44)">']
  for (const tick of p.ticks) {
    const y = p.top + tick.fraction * (p.bottom - p.top)
    body.push(
      `<line x1="${p.left}" x2="${width - 56}" y1="${y}" y2="${y}" stroke="${tick.zero ? '#748379' : '#dbe3dc'}"/>`,
      `<text x="${p.left - 10}" y="${y + 4}" text-anchor="end">${xml(tick.label)}</text>`
    )
  }
  for (const label of p.labels) {
    body.push(
      `<text x="${label.position}" y="${p.bottom + 24}" text-anchor="middle">${xml(label.text)}</text>`
    )
  }
  const legendTop = p.height + 18
  const perRow = Math.min(3, p.series.length)
  const slot = (width - 48) / perRow
  p.series.forEach((series, i) => {
    body.push(
      `<path d="${series.path}" fill="${bars ? series.color : 'none'}" stroke="${bars ? 'none' : series.color}" stroke-linejoin="round" stroke-linecap="round" stroke-width="2.5"/>`
    )
    if (!bars && series.points.length <= 32) {
      series.points.forEach((point, j) => {
        if (point)
          body.push(
            `<circle cx="${p.x(j)}" cy="${p.y(point.value)}" r="3.5" fill="${series.color}" stroke="#ffffff"/>`
          )
      })
    }
    const x = (i % perRow) * slot,
      y = legendTop + Math.floor(i / perRow) * 22
    body.push(
      `<circle cx="${x + 5}" cy="${y - 4}" r="5" fill="${series.color}"/>`,
      `<text x="${x + 18}" y="${y}">${xml(truncate(series.label, Math.floor((slot - 22) / 8)))}</text>`
    )
  })
  body.push('</g>')
  return svg(legendTop + 44 + 22 * Math.ceil(p.series.length / perRow), body.join(''))
}
