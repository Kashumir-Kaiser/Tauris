import type { Cell as ExcelCell, CellValue } from 'exceljs'
import type { SaxesTagPlain } from 'saxes'
import { isSafeFormula } from './engine'
import { address, cellLimit, columns, position, rows, type Cell, type Cells, type Format } from './model'

const MiB = 1024 * 1024
const formatError = 'Choose a valid, unencrypted .xlsx workbook without macros.'
const sizeError = 'The workbook exceeds the 8 MiB file or 32 MiB expanded size limit.'
const gridError = 'The first worksheet exceeds 10,000 rows, 100 columns or 50,000 cells.'
const saveError = 'The imported sheet exceeds the 4 MiB storage limit.'
const encoder = new TextEncoder()

class ImportError extends Error {}

function check(ok: unknown, message = formatError): asserts ok {
  if (!ok) throw new ImportError(message)
}

// Check the ZIP directory without inflating anything. Count actual output as well,
// since an archive can report smaller lengths than its deflate streams produce.
async function unpack(bytes: Uint8Array) {
  const { Unzip, UnzipInflate, unzipSync } = await import('fflate')
  const sizes = new Map<string, number>()
  let declared = 0
  unzipSync(bytes, {
    filter({ name, originalSize, compression }) {
      check(!sizes.has(name) && sizes.size < 512 && (compression === 0 || compression === 8))
      check(!/(\.bin$|macrosheets\/|activex\/|embeddings\/|vbaproject)/i.test(name))
      declared += originalSize
      check(declared <= 32 * MiB, sizeError)
      sizes.set(name, originalSize)
      return false
    }
  })

  const parts = new Map<string, Uint8Array>()
  const stream = new Unzip((entry) => {
    const length = sizes.get(entry.name)
    check(length !== undefined)
    sizes.delete(entry.name)
    const keep =
      /^(?:\[Content_Types\]\.xml|xl\/(?:_rels\/workbook\.xml\.rels|(?:workbook|styles|sharedStrings|worksheets\/sheet\d+)\.xml))$/.test(
        entry.name
      )
    const data = keep ? new Uint8Array(length) : null
    let offset = 0
    entry.ondata = (error, chunk, final) => {
      check(!error && chunk.length <= length - offset)
      data?.set(chunk, offset)
      offset += chunk.length
      if (final) {
        check(offset === length)
        if (data) parts.set(entry.name, data)
      }
    }
    entry.start()
  })
  stream.register(UnzipInflate)
  for (let i = 0; i < bytes.length; i += 4096) {
    stream.push(bytes.subarray(i, i + 4096), i + 4096 >= bytes.length)
  }
  check(!sizes.size)
  return parts
}

async function firstSheet(data: ArrayBuffer) {
  check(data.byteLength <= 8 * MiB, sizeError)
  check(data.byteLength >= 22 && new DataView(data).getUint32(0, true) === 0x04034b50)
  const [parts, { SaxesParser }, { zipSync }] = await Promise.all([
    unpack(new Uint8Array(data)),
    import('saxes'),
    import('fflate')
  ])

  // Bound expansion of structural XML (sparse rows, column ranges and shared
  // strings) before ExcelJS constructs workbook objects and their indexes.
  function inspect(path: string, visit?: (tag: SaxesTagPlain) => void) {
    const bytes = parts.get(path)
    check(bytes)
    const parser = new SaxesParser()
    let depth = 0,
      count = 0
    parser.on('doctype', () => {
      throw new ImportError(formatError)
    })
    parser.on('opentag', (tag) => {
      check(++depth <= 64 && ++count <= 350_000, 'Worksheet structure is too complex to import.')
      visit?.(tag)
    })
    parser.on('closetag', () => {
      depth--
    })
    parser.write(new TextDecoder('utf-8', { fatal: true }).decode(bytes)).close()
    return bytes
  }

  let xlsx = false,
    date1904 = false,
    count = 0,
    name = '',
    target = ''
  inspect('[Content_Types].xml', ({ attributes: a }) => {
    check(!/macroenabled|vbaproject|activex/i.test(a.ContentType))
    if (
      a.PartName === '/xl/workbook.xml' &&
      a.ContentType === 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml'
    )
      xlsx = true
  })
  check(xlsx)
  const sheets = new Map<string, string>()
  inspect('xl/_rels/workbook.xml.rels', ({ attributes: a }) => {
    if (a.Type?.endsWith('/worksheet') && a.TargetMode !== 'External') {
      const path = a.Target?.replace(/^\/xl\//, '')
      check(/^worksheets\/sheet\d+\.xml$/.test(path))
      sheets.set(a.Id, 'xl/' + path)
    }
  })
  inspect('xl/workbook.xml', ({ name: tag, attributes: a }) => {
    if (tag === 'workbookPr') date1904 = ['1', 'true'].includes(a.date1904)
    if (tag === 'sheet' && sheets.has(a['r:id']) && ++count === 1) {
      name = a.name
      target = sheets.get(a['r:id'])!
    }
  })
  check(name && name.length <= 100 && target)
  const widths: Record<string, number> = {}
  const warnings = new Set<string>()
  if (count > 1) warnings.add('Only the first worksheet was imported.')
  let nodes = 0,
    row = 0,
    occupied = 0,
    empty = false
  const worksheet = inspect(target, ({ name: tag, attributes: a }) => {
    if (tag === 'row') {
      check(/^[1-9]\d{0,4}$/.test(a.r) && +a.r > row && +a.r <= rows, gridError)
      row = +a.r
    } else if (tag === 'c' || tag === 'dimension') {
      // Bound blank, styled cells separately from the populated-cell quota.
      if (tag === 'c') {
        check(++nodes <= cellLimit * 2, gridError)
        empty = true
      }
      const refs = tag === 'c' ? [a.r] : a.ref.split(':')
      for (const ref of refs) {
        try {
          const point = position(ref)
          check(tag !== 'c' || point.row + 1 === row, gridError)
        } catch {
          throw new ImportError(gridError)
        }
      }
    } else if (empty && (tag === 'f' || tag === 'v' || tag === 'is')) {
      check(++occupied <= cellLimit, gridError)
      empty = false
    } else if (tag === 'col' && a.width) {
      const min = +a.min,
        max = +a.max,
        width = +a.width
      check(
        Number.isInteger(min) && min >= 1 && Number.isInteger(max) && max >= min && Number.isFinite(width)
      )
      for (let i = min - 1; i < Math.min(columns, max); i++) {
        widths[i] = Math.max(56, Math.min(480, Math.round(width * 7 + 5)))
      }
    } else if (
      [
        'hyperlinks',
        'drawing',
        'mergeCells',
        'tableParts',
        'conditionalFormatting',
        'dataValidations'
      ].includes(tag)
    ) {
      warnings.add('Links, merges, drawings and advanced formatting were omitted.')
    }
  })

  // Give ExcelJS only one bounded local worksheet. No external relationships,
  // named ranges, attachments, drawing data or additional sheets are passed on.
  const clean: Record<string, Uint8Array> = {
    'xl/workbook.xml': encoder.encode(
      `<workbook><workbookPr date1904="${date1904 ? 1 : 0}"/><sheets><sheet name="Import" sheetId="1" r:id="rId1"/></sheets></workbook>`
    ),
    'xl/_rels/workbook.xml.rels': encoder.encode(
      '<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>'
    ),
    'xl/worksheets/sheet1.xml': worksheet
  }
  for (const part of ['xl/styles.xml', 'xl/sharedStrings.xml']) {
    if (parts.has(part)) clean[part] = inspect(part)
  }
  const binary = zipSync(clean, { level: 0 })
  const { default: ExcelJS } = await import('exceljs')
  const book = new ExcelJS.Workbook()
  await book.xlsx.load(binary.buffer, {
    ignoreNodes: [
      'cols',
      'mergeCells',
      'dataValidations',
      'hyperlinks',
      'conditionalFormatting',
      'tableParts',
      'drawing',
      'picture',
      'extLst',
      'autoFilter',
      'rowBreaks',
      'sheetViews',
      'sheetProtection',
      'headerFooter'
    ]
  })
  check(book.worksheets.length === 1)
  return { sheet: book.worksheets[0], name, widths, warnings }
}

function numberFormat(pattern: string, warnings: Set<string>): Format {
  if (!pattern || pattern === 'General') return 'general'
  // Ignore color, locale and condition codes such as [Red] and [$-409],
  // which otherwise look like date tokens or currency symbols.
  const symbols = pattern.replace(/\[[^\]]*]|"[^"]*"|\\./g, '')
  if (symbols.includes('%')) return 'percent'
  if (/[ymd]/i.test(symbols)) return 'date'
  if (/[€£¥₹]/.test(pattern)) {
    warnings.add('Non-dollar currency amounts were kept as numbers without conversion.')
    return 'number'
  }
  if (pattern.replace(/\[\$-[^\]]*]/g, '').includes('$')) {
    return /\*|_\(|;[^;]*\(/.test(pattern) ? 'accounting' : 'currency'
  }
  if (/[0#]/.test(symbols)) return symbols.includes('.') ? 'number' : 'integer'
  return 'general'
}

function literal(text: string): string {
  // Excel string cells and cached formula strings must remain inert, even
  // when they look like formulas or have significant leading zeros.
  const input = text.trim()
  const typed = /^(?:true|false|[+-]?(?:\d+\.?\d*|\.\d+)(?:[Ee][+-]?\d+)?%?)$/i.test(input)
  return text.startsWith("'") || input.startsWith('=') || typed ? "'" + text : text
}

function valueOf(cell: ExcelCell, warnings: Set<string>): Cell {
  let value: CellValue = cell.value
  const format = numberFormat(cell.numFmt, warnings)
  if (value && typeof value === 'object' && ('formula' in value || 'sharedFormula' in value)) {
    const formula = cell.formula
    if (formula && formula.length < 4096 && isSafeFormula('=' + formula)) {
      return { raw: '=' + formula, format }
    }
    // Read result directly. ExcelJS's copied value object can omit 0 and false.
    value = cell.result
    if (value == null) {
      warnings.add('Unsupported formulas without cached results were marked #N/A.')
      return { raw: '#N/A' }
    }
    warnings.add('Unsupported or cross-sheet formulas were replaced with cached values.')
  }
  if (value instanceof Date) {
    check(Number.isFinite(value.getTime()))
    if (value.getTime() % 86400000) warnings.add('Date cells retain the calendar day only.')
    return { raw: value.toISOString().slice(0, 10), format: 'date' }
  }
  if (typeof value === 'number') {
    check(Number.isFinite(value))
    return { raw: String(value), format }
  }
  if (typeof value === 'boolean') return { raw: value ? 'TRUE' : 'FALSE' }
  if (typeof value === 'string') return { raw: literal(value) }
  if (value && 'richText' in value) return { raw: literal(value.richText.map((run) => run.text).join('')) }
  if (value && 'text' in value) return { raw: literal(value.text) }
  if (value && 'error' in value) return { raw: literal(value.error) }
  return { raw: '' }
}

export async function importWorkbook(data: ArrayBuffer): Promise<{
  cells: Cells
  widths: Record<string, number>
  name: string
  warning: string
}> {
  try {
    const { sheet, widths, name, warnings } = await firstSheet(data)
    const cells: Cells = {}
    let chars = 0,
      populated = 0
    sheet.eachRow((row, r) => {
      row.eachCell((source, c) => {
        const key = address(r - 1, c - 1)
        const cell = valueOf(source, warnings)
        if (!cell.raw) return
        check(++populated <= cellLimit, gridError)
        check(
          cell.raw.length <= 4096 || (cell.raw.length <= 8192 && Array.from(cell.raw).length <= 4096),
          `Cell ${key} exceeds 4,096 characters.`
        )
        if (source.font?.bold) cell.bold = true
        if (source.font?.italic) cell.italic = true
        if (cell.format === 'general') delete cell.format
        // Early cut-off for one long shared string referenced by many cells.
        chars += cell.raw.length
        check(chars <= 4 * MiB, saveError)
        cells[key] = cell
      })
    })
    check(encoder.encode(JSON.stringify({ cells, widths })).byteLength <= 4 * MiB, saveError)
    return { cells, widths, name, warning: [...warnings].join(' ') }
  } catch (error) {
    if (error instanceof ImportError) throw error
    throw new ImportError(formatError)
  }
}
