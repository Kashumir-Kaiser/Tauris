import type { CellFormulaValue } from 'exceljs'
import type { Content, TableCell } from 'pdfmake/interfaces'
import { imageUrl } from '../editor/figure-media'
import { pdfBlob } from '../pdf'
import {
  address,
  cellLimit,
  colNames,
  columns,
  display,
  position,
  rows,
  type Cells,
  type Format,
  type Sheet
} from './model'

export type SheetFormat = 'xlsx' | 'pdf' | 'csv' | 'tsv' | 'txt'
type Scalar = string | number | boolean
type Values = Record<string, Scalar>

// Detect tabs outside quotes on the first record. Pasted TSV often contains
// commas in ordinary text or numeric labels.
function separator(text: string): string {
  let quoted = false
  for (const c of text) {
    if (c === '"') quoted = !quoted
    if (quoted) continue
    if (c === '\t') return c
    if (c === '\r' || c === '\n') break
  }
  return ','
}

/** Keep the input strings intact so the grid can apply its own type rules. */
export function parseDelimited(text: string, delimiter?: string): string[][] {
  text = text.replace(/^\uFEFF/, '')
  const sep = delimiter ?? separator(text)
  if (sep.length !== 1 || /["\r\n]/.test(sep)) throw new Error('Choose a single column separator.')
  const table: string[][] = []
  let offset = 0,
    count = 0
  while (offset < text.length) {
    if (table.length >= rows) throw new Error('A sheet can have up to 10,000 rows.')
    const row: string[] = []
    for (;;) {
      if (row.length >= columns) throw new Error('A sheet can have up to 100 columns.')
      let value = ''
      if (text[offset] === '"') {
        offset++
        for (;;) {
          const end = text.indexOf('"', offset)
          if (end === -1) throw new Error(`Unclosed quoted field in row ${table.length + 1}.`)
          value += text.slice(offset, end)
          offset = end + 1
          if (text[offset] !== '"') break
          value += '"'
          offset++
          if (value.length > 8192) throw new Error('Each cell can hold up to 4,096 characters.')
        }
        while (text[offset] === ' ' && sep !== ' ') offset++
        if (offset < text.length && text[offset] !== sep && !/[\r\n]/.test(text[offset])) {
          throw new Error(`Unexpected text after a quoted field in row ${table.length + 1}.`)
        }
      } else {
        const start = offset
        while (
          offset < text.length &&
          text[offset] !== sep &&
          text[offset] !== '\r' &&
          text[offset] !== '\n'
        ) {
          offset++
        }
        value = text.slice(start, offset)
      }
      // Match the Rust store's Unicode scalar limit.
      if (value.length > 8192 || (value.length > 4096 && Array.from(value).length > 4096)) {
        throw new Error(`${address(table.length, row.length)} exceeds 4,096 characters.`)
      }
      if (value && ++count > cellLimit) throw new Error('A sheet can have up to 50,000 populated cells.')
      row.push(value)
      if (text[offset] !== sep) break
      offset++
    }
    table.push(row)
    if (text[offset] === '\r') offset++
    if (text[offset] === '\n') offset++
  }
  return table
}

function field(value: Scalar, sep: string): string {
  let text = typeof value === 'boolean' ? (value ? 'TRUE' : 'FALSE') : String(value)
  // CSV quoting alone does not prevent an office app from executing a formula.
  // Keep signed numbers usable, including decimal and scientific notation.
  if (
    typeof value === 'string' &&
    (/^[\t\r\n]/.test(text) ||
      (/^\s*[=+@＝＋－＠-]/u.test(text) && !/^[+-](?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(text.trim())))
  ) {
    text = "'" + text
  }
  return text.includes(sep) || /["\r\n]/.test(text) ? '"' + text.replaceAll('"', '""') + '"' : text
}

function delimited(cells: Cells, values: Values, format: 'csv' | 'tsv' | 'txt') {
  const sep = format === 'csv' ? ',' : '\t'
  const mime = { csv: 'text/csv', tsv: 'text/tab-separated-values', txt: 'text/plain' }[format]
  // Accumulate sparse rows. Joining the holes keeps the original coordinates
  // without allocating and formatting every empty cell in a large rectangle.
  const lines: string[][] = []
  let width = 0
  for (const [key, cell] of Object.entries(cells)) {
    if (!cell.raw && !cell.image) continue
    const { row, col } = position(key)
    const line = (lines[row] ??= [])
    line[col] = field(!cell.raw && cell.image ? cell.image.name : (values[key] ?? cell.raw), sep)
    width = Math.max(width, col + 1)
  }
  const body: string[] = []
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? []
    line.length = width
    body.push(line.join(sep))
  }
  return new Blob([format === 'csv' ? '\uFEFF' : '', body.join('\r\n')], { type: mime + ';charset=utf-8' })
}

const numberFormats: Record<Format, string> = {
  general: 'General',
  number: '#,##0.00',
  integer: '#,##0',
  percent: '0.00%',
  date: 'yyyy-mm-dd',
  currency: '"$"#,##0.00;-"$"#,##0.00',
  accounting: '_("$"* #,##0.00_);_("$"* (#,##0.00);_("$"* "-"??_);_(@_)'
}

function worksheetName(title: string) {
  const cleaned = title
    .replace(/[*?:/\\[\]]/g, ' ')
    .trim()
    .replace(/^'+/, '')
  // Excel limits sheet names to 31 UTF-16 code units.
  const name = cleaned
    .slice(0, 31)
    .replace(/[\ud800-\udbff]$/, '')
    .replace(/[\s']+$/, '')
  return !name || name.toLowerCase() === 'history' ? 'Sheet' : name
}

function excelValue(value: Scalar, format: Format): Scalar | Date {
  if (format === 'date' && typeof value === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(value)) {
    const date = new Date(value + 'T00:00:00Z')
    if (Number.isFinite(date.getTime()) && date.toISOString().startsWith(value)) return date
  }
  return value
}

async function workbook(sheet: Sheet, values: Values) {
  const [{ default: Excel }, { toExcelFormula }] = await Promise.all([import('exceljs'), import('./engine')])
  const book = new Excel.Workbook()
  book.creator = 'Tauris'
  book.title = sheet.title
  const page = book.addWorksheet(worksheetName(sheet.title), {
    properties: { defaultColWidth: 16 },
    pageSetup: { fitToPage: true, fitToWidth: 1, fitToHeight: 0 }
  })
  for (const [col, width] of Object.entries(sheet.widths)) {
    // Excel measures in character widths with a five-pixel cell margin.
    page.getColumn(Number(col) + 1).width = Math.round(((width - 5) / 7) * 100) / 100
  }
  const pictures = new Map<string, { id: number; ratio: number }>()
  for (const [key, cell] of Object.entries(sheet.cells)) {
    const target = page.getCell(key)
    const raw = cell.raw
    const formulaCell = raw.trimStart().startsWith('=')
    const value = values[key] ?? raw
    const format =
      cell.format ??
      (typeof value === 'number' && raw.trim().endsWith('%') && !formulaCell
        ? 'percent'
        : /^\s*=\s*(DATE|TODAY|EOMONTH|EDATE)\s*\(/i.test(raw)
          ? 'date'
          : 'general')
    const typed = excelValue(value, format)
    if (formulaCell) {
      // Only the local parser can produce an executable expression. Unsupported
      // functions and outside references remain literal shared strings.
      const formula = toExcelFormula(raw)
      if (formula) {
        const expression: CellFormulaValue = { formula }
        if (values[key] !== undefined) expression.result = typed
        target.value = expression
      } else target.value = raw
    } else target.value = raw ? typed : null
    if (format !== 'general') target.numFmt = numberFormats[format]
    if (cell.bold || cell.italic) target.font = { bold: cell.bold, italic: cell.italic }
    if (typeof value === 'string' && /[\r\n]/.test(value)) target.alignment = { wrapText: true }
    if (cell.image) {
      let picture = pictures.get(cell.image.id)
      if (!picture) {
        const base64 = await imageUrl(cell.image.id)
        const extension = base64.startsWith('data:image/png;') ? 'png' : 'jpeg'
        let ratio = 1
        if (typeof Image !== 'undefined') {
          const img = new Image()
          img.src = base64
          await img.decode()
          ratio = img.naturalWidth / img.naturalHeight
        }
        picture = { id: book.addImage({ base64, extension }), ratio }
        pictures.set(cell.image.id, picture)
      }
      // Excel stores pictures as anchored drawings. Keep the image inside
      // this cell, leaving any underlying text visible at the bottom.
      const { row, col } = position(key)
      const width = Math.min((sheet.widths[col] ?? 112) - 5, 100 * picture.ratio)
      const height = width / picture.ratio
      const line = page.getRow(row + 1)
      line.height = Math.max(line.height || 0, height * 0.75 + (raw ? 20 : 4))
      page.addImage(picture.id, { tl: { row, col }, ext: { width, height }, editAs: 'oneCell' })
    }
  }
  const data = await book.xlsx.writeBuffer()
  return new Blob([new Uint8Array(data)], {
    type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
  })
}

// pdfmake lays out every table cell in memory. Use only occupied rows within
// each column band, with original coordinates so sparse sheets stay legible.
async function paper(sheet: Sheet, values: Values) {
  const byColumn = new Map<number, Set<number>>()
  let characters = 0,
    breaks = 0
  for (const [key, cell] of Object.entries(sheet.cells)) {
    if (!cell.raw && !cell.image) continue
    const { row, col } = position(key)
    if (!byColumn.has(col)) byColumn.set(col, new Set())
    byColumn.get(col)!.add(row)
    const value = values[key] ?? cell.raw
    if (typeof value === 'string') {
      characters += value.length
      breaks += value.split(/\r\n?|\n/).length - 1
    }
  }
  if (!byColumn.size) return pdfBlob([{ text: sheet.title, fontSize: 20, bold: true }])
  if (characters > 2_000_000 || breaks > 100_000) {
    throw new Error(
      'This sheet has too much text to lay out as a PDF. Download XLSX or CSV to keep every cell.'
    )
  }
  const used = Array.from(byColumn.keys()).sort((a, b) => a - b)
  const weight = (col: number) => Math.min(Math.max(sheet.widths[col] ?? 112, 72), 240)
  const wide = used.length > 5 || used.reduce((sum, col) => sum + weight(col), 0) > 650
  // A4 with the margins in pdfBlob. Balance bands so the last page never
  // consists of just one narrow overflow column.
  const bands = Math.ceil(used.length / 8)
  const pageWidth = wide ? 780 : 496
  const parts: Content[] = []
  const images = new Map<string, string>()
  let cellCount = 0
  for (let band = 0; band < bands; band++) {
    const cols = used.slice(
      Math.floor((used.length * band) / bands),
      Math.floor((used.length * (band + 1)) / bands)
    )
    const active = new Set<number>()
    for (const col of cols) for (const row of byColumn.get(col)!) active.add(row)
    cellCount += active.size * (cols.length + 1)
    if (cellCount > 125_000)
      throw new Error('This sheet would need too many PDF pages. Download XLSX or CSV instead.')
    const caption = bands > 1 ? '   ·   ' + colNames[cols[0]] + ' – ' + colNames[cols[cols.length - 1]] : ''
    parts.push({
      text: sheet.title + caption,
      color: '#193f39',
      fontSize: 17,
      bold: true,
      margin: [0, 0, 0, 12],
      pageBreak: band ? 'before' : undefined
    })
    const hasHead =
      active.size > 1 &&
      cols.every((col) => {
        const key = address(0, col),
          value = values[key] ?? sheet.cells[key]?.raw
        return (
          !sheet.cells[key]?.image &&
          typeof value === 'string' &&
          !!value &&
          value.length <= 64 &&
          !/[\r\n]/.test(value)
        )
      })
    const totalWeight = cols.reduce((sum, col) => sum + weight(col), 0)
    const remaining = pageWidth - 30 - 8 * (cols.length + 1) - 54 * cols.length
    const widths = cols.map((col) => 54 + (remaining * weight(col)) / totalWeight)
    const body: TableCell[][] = [
      ['Row', ...cols.map((col) => colNames[col])].map((text) => ({
        text,
        bold: true,
        color: '#193f39',
        fillColor: '#dfebe4',
        fontSize: 8
      }))
    ]
    let longRow = false
    for (const row of [...active].sort((a, b) => a - b)) {
      const heading = hasHead && row === 0
      const fill = heading ? '#ecf3ee' : body.length % 2 === 0 ? '#f5f8f6' : '#ffffff'
      const cells: TableCell[] = [{ text: String(row + 1), color: '#547266', fontSize: 8, fillColor: fill }]
      for (const [i, col] of cols.entries()) {
        const key = address(row, col),
          cell = sheet.cells[key]
        const value = values[key] ?? cell?.raw
        const text = display(value, cell)
        if (text.length > 140 || /[\n\r]/.test(text)) longRow = true
        const split =
          text.length > widths[i] / 9 && text.split(/\s/).some((token) => token.length * 6 > widths[i])
        const label: TableCell = {
          text,
          fillColor: fill,
          bold: heading || cell?.bold,
          italics: cell?.italic,
          alignment: typeof value === 'number' ? 'right' : 'left',
          wordBreak: split ? 'break-all' : 'normal'
        }
        if (cell?.image) {
          const image = images.get(cell.image.id) ?? (await imageUrl(cell.image.id))
          images.set(cell.image.id, image)
          const stack: Content[] = [{ image, fit: [widths[i], 72] }]
          if (cell.raw) stack.push(label)
          cells.push({ stack, fillColor: fill })
        } else cells.push(label)
      }
      body.push(cells)
    }
    parts.push({
      fontSize: 9,
      color: '#202d28',
      table: { body, widths: [30, ...widths], headerRows: hasHead ? 2 : 1, dontBreakRows: !longRow },
      layout: {
        hLineColor: '#dce5df',
        hLineWidth: () => 0.4,
        vLineWidth: () => 0,
        paddingTop: () => 4,
        paddingBottom: () => 4
      }
    })
  }
  return pdfBlob(parts, wide)
}

export async function sheetBlob(sheet: Sheet, values: Values, format: SheetFormat): Promise<Blob> {
  if (format === 'xlsx') return workbook(sheet, values)
  if (format === 'pdf') return paper(sheet, values)
  return delimited(sheet.cells, values, format)
}
