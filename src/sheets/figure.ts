import { chartData } from './chart'
import { call } from '../api'
import { address, position, type Sheet, type Format } from './model'
export { renderChart } from './chartSvg'

export type Figure = {
  kind: 'table' | 'bar' | 'line' | 'image'
  sheet_id: string | null
  revision: number | null
  range: string | null
  title: string
  image: { id: string; name: string } | null
  data: (string | number | boolean)[][]
  formulas: string[][]
  formats?: (Format | null)[][]
}

export async function buildFigure(sheet: Sheet, range: string, kind: Figure['kind']): Promise<Figure> {
  const parts = range.toUpperCase().replaceAll('$', '').split(':')
  if (parts.length > 2) throw new Error('Enter a range like A1:C12.')
  const [start, end = start] = parts.map(position)
  const left = Math.min(start.col, end.col),
    top = Math.min(start.row, end.row)
  const w = Math.abs(start.col - end.col) + 1,
    h = Math.abs(start.row - end.row) + 1
  if (w > 20 || h > 100 || w * h > 500)
    throw new Error('Select up to 500 cells, 20 columns and 100 rows for a document.')
  const key = address(top, left)
  const result: Figure = {
    sheet_id: sheet.id,
    title: sheet.title,
    range: key + ':' + address(top + h - 1, left + w - 1),
    revision: sheet.revision,
    kind,
    image: null,
    data: [],
    formulas: [],
    formats: []
  }
  if (kind === 'image') {
    if (!sheet.cells[key]?.image || w * h !== 1) throw new Error('Select one cell containing a picture.')
    return { ...result, image: sheet.cells[key].image! }
  }
  const { snapshotValues } = await import('./snapshot')
  const values = snapshotValues(sheet.cells)
  await call('cache_sheet_values', { id: sheet.id, revision: sheet.revision, values })
  for (let r = top; r < top + h; r++) {
    const keys = Array.from({ length: w }, (_, i) => address(r, left + i))
    const row = keys.map((k) => values[k] ?? '')
    if (row.some((v) => String(v).length > 4096))
      throw new Error('A cell is too long to include in the document.')
    result.data.push(row)
    result.formats!.push(keys.map((k) => sheet.cells[k]?.format ?? null))
    result.formulas.push(keys.map((k) => sheet.cells[k]?.raw ?? ''))
  }
  if (!result.data.some((row) => row.some((v) => v !== '')))
    throw new Error('Choose cells with values to send.')
  if (kind !== 'table') {
    chartData(result.range!, values, sheet.cells)
  }
  return result
}
