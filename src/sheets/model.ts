export type Format = 'general' | 'number' | 'currency' | 'percent' | 'integer' | 'date' | 'accounting'
export type Cell = {
  raw: string
  format?: Format
  bold?: boolean
  italic?: boolean
  image?: { id: string; name: string }
}
export type Cells = Record<string, Cell>
export type SheetMeta = {
  pending?: number
  id: string
  title: string
  deadline_id: string | null
  deadline_title: string | null
  revision: number
  updated_at: string
}
export type SheetData = { cells: Cells; widths: Record<string, number> }
export type Sheet = SheetMeta & SheetData
export type Point = { row: number; col: number }
export const rows = 10000,
  columns = 100,
  cellLimit = 50000
export const colNames = Array.from(
  { length: columns },
  (_, i) => (i >= 26 ? String.fromCharCode(64 + Math.floor(i / 26)) : '') + String.fromCharCode(65 + (i % 26))
)
export function address(row: number, col: number): string {
  if (row < 0 || row >= rows || col < 0 || col >= columns) throw new Error('Cell outside A1:CV10000')
  return colNames[col] + (row + 1)
}
export function position(key: string): Point {
  const m = /^([A-Z]{1,2})([1-9]\d{0,4})$/.exec(key.toUpperCase().trim())
  if (!m) throw new Error('Enter a cell address such as B3.')
  const col = colNames.indexOf(m[1]),
    row = Number(m[2]) - 1
  if (col < 0 || row >= rows) throw new Error('Cell outside A1:CV10000')
  return { row, col }
}
export const labels: Record<Format, string> = {
  general: 'General',
  number: 'Number',
  currency: 'USD ($)',
  accounting: 'Accounting',
  percent: 'Percent',
  integer: 'Integer',
  date: 'Date'
}
const two = { minimumFractionDigits: 2, maximumFractionDigits: 2 }
const decimal = (params: Intl.NumberFormatOptions) => new Intl.NumberFormat('en-US', params)
const formats = {
  general: decimal({ useGrouping: false, maximumSignificantDigits: 12 }),
  number: decimal(two),
  integer: decimal({ maximumFractionDigits: 0 }),
  currency: decimal({ style: 'currency', currency: 'USD' }),
  accounting: decimal({ style: 'currency', currency: 'USD', currencySign: 'accounting' }),
  percent: decimal({ style: 'percent', ...two })
}
export function display(value: string | number | boolean | undefined, cell?: Cell): string {
  if (value === undefined) return ''
  if (typeof value === 'boolean') return value ? 'TRUE' : 'FALSE'
  if (typeof value !== 'number') return value
  const fmt =
    cell?.format ?? (cell?.raw?.trim().endsWith('%') && !cell.raw.startsWith('=') ? 'percent' : 'general')
  if (fmt === 'date') {
    const date = new Date(Date.UTC(1899, 11, 30) + Math.floor(value) * 86400000)
    return isNaN(date.getTime()) ? '#NUM!' : date.toISOString().slice(0, 10)
  }
  if (fmt === 'general' && (Math.abs(value) >= 1e12 || (value !== 0 && Math.abs(value) < 1e-8)))
    return value.toExponential(6)
  return formats[fmt].format(value)
}
