import { address, cellLimit, colNames, display, position, type Cells } from './model'

type Values = Record<string, number | string | boolean>
type Point = { id: string; value: number }
type Series = { label: string; points: (Point | undefined)[] }
export type Plot = {
  categories: string[]
  series: Series[]
  min: number
  max: number
  unit: 'decimal' | 'currency' | 'percent'
}

export function chartData(range: string, values: Values, cells: Cells): Plot {
  const endpoints = range.trim().split(':')
  if (endpoints.length > 2 || endpoints.some((e) => !/^\s*\$?[A-Za-z]{1,2}\$?\d+\s*$/.test(e)))
    throw new Error('Enter a cell or range such as A1:C12.')
  const [start, end = start] = endpoints.map((key) => position(key.replaceAll('$', '')))
  const top = Math.min(start.row, end.row)
  const left = Math.min(start.col, end.col)
  const height = Math.abs(end.row - start.row) + 1
  const width = Math.abs(end.col - start.col) + 1
  if (height * width > cellLimit) throw new Error('Choose a range of up to 50,000 cells.')

  const rows = Array.from({ length: height }, (_, i) => top + i)
  const cols = Array.from({ length: width }, (_, i) => left + i)
  const isDate = (id: string) => {
    const cell = cells[id]
    return (
      cell?.format === 'date' ||
      (!cell?.format && /^\s*=\s*(DATE|TODAY|EDATE|EOMONTH)\s*\([^)]*\)\s*$/i.test(cell?.raw ?? ''))
    )
  }
  const text = (id: string) =>
    display(values[id], isDate(id) ? { raw: '', format: 'date' } : cells[id]).trim()
  const number = (id: string) => {
    const value = values[id]
    return typeof value === 'number' && Number.isFinite(value) && !isDate(id) ? value : undefined
  }
  // Avoid treating the first observation as a label just because a corner cell is text.
  const labels = (ids: string[]) => ids.every((id) => number(id) === undefined) && ids.some((id) => text(id))
  const hasHeader = height > 1 && labels(cols.map((c) => address(top, c)))
  if (hasHeader) rows.shift()
  const hasLabels = width > 1 && labels(rows.map((r) => address(r, left)))
  if (hasLabels) cols.shift()

  // A one-row selection is one series across columns, and vice versa.
  const across = rows.length < cols.length
  const rowLabel = (r: number) => (hasLabels && text(address(r, left))) || 'Row ' + (r + 1)
  const colLabel = (c: number) => (hasHeader && text(address(top, c))) || 'Column ' + colNames[c]
  const categories = across ? cols.map(colLabel) : rows.map(rowLabel)
  const series: Series[] = []
  let min = Infinity,
    max = -Infinity
  const units = new Set<Plot['unit']>()
  for (const group of across ? rows : cols) {
    const points = (across ? cols : rows).map((index) => {
      const id = across ? address(group, index) : address(index, group)
      const value = number(id)
      if (value === undefined) return undefined
      min = Math.min(min, value)
      max = Math.max(max, value)
      const cell = cells[id]
      const format = cell?.format
      if (format === 'currency' || format === 'accounting') units.add('currency')
      else if (format === 'percent' || (!format && cell?.raw.trim().endsWith('%'))) units.add('percent')
      else units.add('decimal')
      return { id, value }
    })
    if (points.some(Boolean)) series.push({ label: across ? rowLabel(group) : colLabel(group), points })
  }
  if (!series.length)
    throw new Error('No numbers to chart. Select cells containing numeric values or formulas.')
  return { categories, series, min, max, unit: units.size === 1 ? [...units][0] : 'decimal' }
}

// Scale to a bounded domain before subtracting to handle large positive and negative values.
export function chartScale({ min, max, unit }: Plot, bars: boolean) {
  const scale = Math.max(Math.abs(min), Math.abs(max)) || 1
  let lo = min / scale,
    hi = max / scale
  if (bars || lo === hi) {
    lo = Math.min(0, lo)
    hi = Math.max(0, hi)
    if (lo === hi) hi = 1
  }
  const rough = (hi - lo) / 4
  const order = 10 ** Math.floor(Math.log10(rough * scale || rough))
  const step = [1, 2, 2.5, 5, 10].find((m) => m * order >= rough * scale) ?? 10
  const interval = (step * order) / scale
  if (!Number.isFinite(interval) || !interval) throw new Error('These values are outside the chart scale.')
  const first = Math.floor(lo / interval)
  const last = Math.ceil(hi / interval)
  const low = first * interval
  const high = last * interval
  if (low === high || !Number.isFinite(high * scale) || !Number.isFinite(low * scale)) {
    throw new Error('These values are outside the chart scale.')
  }
  const format = new Intl.NumberFormat('en-US', {
    style: unit,
    currency: 'USD',
    maximumSignificantDigits: Math.max(4, Math.min(15, 2 - Math.floor(Math.log10(interval)))),
    notation: scale >= 10000 ? 'compact' : scale < 0.001 ? 'scientific' : 'standard'
  })
  const ticks = Array.from({ length: last - first + 1 }, (_, i) => {
    const value = (first + i) * interval
    return { fraction: (high - value) / (high - low), label: format.format(value * scale), zero: value === 0 }
  })
  return { ticks, fraction: (v: number) => (high - v / scale) / (high - low) }
}

export function truncate(value: string, limit: number) {
  const chars = Array.from(value)
  return chars.length > limit ? chars.slice(0, limit - 1).join('') + '…' : value
}

export function chartGeometry(
  data: Plot,
  width: number,
  bars: boolean,
  seriesColor: (index: number) => string
) {
  const scale = chartScale(data, bars)
  const left = Math.max(...scale.ticks.map((t) => t.label.length)) * 7 + 18
  const height = width < 460 ? 236 : 268
  const top = 16,
    bottom = height - 37
  const count = data.categories.length
  const stride = Math.max(1, width - left - 16) / count
  const step = Math.max(1, Math.ceil(82 / stride))
  const x = (i: number) => left + stride * (i + 0.5)
  const y = (v: number) => top + scale.fraction(v) * (bottom - top)
  const baseline = y(0)
  const barWidth = Math.min(46, (stride * 0.76) / data.series.length)
  const labels = data.categories.flatMap((value, i) => {
    if (i % step !== 0) return []
    const position = Math.max(left + 8, Math.min(width - 43, x(i)))
    const text = truncate(value, 11)
    return [{ position, text, value }]
  })

  // One SVG path per series keeps large selections cheap to render.
  // Missing observations split a line and never become a zero-valued bar.
  const series = data.series.map(({ label, points }, j) => {
    const color = seriesColor(j)
    const path = points
      .map((point, i) => {
        if (!point) return ''
        const a = x(i),
          b = y(point.value)
        if (bars) {
          const start = a + (j - data.series.length / 2 + 0.045) * barWidth
          return `M${start} ${baseline}V${b}h${barWidth * 0.91}V${baseline}Z`
        }
        return (points[i - 1] ? 'L' : 'M') + a + ' ' + b + (!points[i - 1] && !points[i + 1] ? 'h0' : '')
      })
      .join('')
    return { color, label, path, points }
  })
  return { top, bottom, left, height, stride, x, y, labels, series, ticks: scale.ticks }
}
