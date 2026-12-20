import { describe, expect, it, vi } from 'vitest'
import type { ContentTable } from 'pdfmake/interfaces'
import * as pdf from '../pdf'
import { call } from '../api'
import { parseDelimited, sheetBlob } from './io'
import { address, type Cells, type Sheet } from './model'

vi.mock('../api', () => ({ call: vi.fn() }))

function sheet(cells: Cells): Sheet {
  return {
    id: '1',
    title: 'Monthly [cash] / forecast?',
    deadline_id: null,
    deadline_title: null,
    updated_at: '2028-01-01T00:00:00Z',
    revision: 1,
    cells,
    widths: { 0: 180, 1: 100 }
  }
}

describe('Delimited files and clipboard', () => {
  it('reads escaped quotes, commas, multi-line text, empty fields, BOM and mixed line endings', () => {
    expect(parseDelimited('\ufeffName,Text,Cost\r\nZoë,"A ""quote"",\r\nthen more",\r,OK,-4\n')).toEqual([
      ['Name', 'Text', 'Cost'],
      ['Zoë', 'A "quote",\r\nthen more', ''],
      ['', 'OK', '-4']
    ])
    expect(parseDelimited('first, last\t=SUM(A1,A2)\n"one\ttwo"\t')).toEqual([
      ['first, last', '=SUM(A1,A2)'],
      ['one\ttwo', '']
    ])
    expect(parseDelimited('=SUM(1,2)\n\n-4.5', '\t')).toEqual([['=SUM(1,2)'], [''], ['-4.5']])
    expect(parseDelimited('"a\tb",b')).toEqual([['a\tb', 'b']])
  })
  it('rejects malformed or oversize input without truncating it', () => {
    expect(() => parseDelimited('ok,"unclosed')).toThrow(/row 1/)
    expect(() => parseDelimited('a,"bad"b')).toThrow(/row 1/)
    expect(() => parseDelimited(','.repeat(100))).toThrow(/100 columns/)
    expect(() => parseDelimited('\n'.repeat(10001))).toThrow(/10,000 rows/)
    expect(() => parseDelimited('a,' + 'x'.repeat(4097))).toThrow(/B1/)
    expect(() => parseDelimited(('x,'.repeat(99) + 'x\n').repeat(501))).toThrow(/50,000/)
  })
  it.each(['csv', 'tsv', 'txt'] as const)(
    'writes evaluated values and neutralizes formula text in %s',
    async (format) => {
      const s = sheet({
        A1: { raw: '"a"\n,\tb' },
        B1: { raw: '=1+2' },
        D1: { raw: 'FALSE' },
        A3: { raw: '-20' },
        B3: { raw: '\t  =5' },
        C3: { raw: '=-2.5' },
        D3: { raw: '=A1' },
        A4: { raw: '+formula' },
        B4: { raw: '-1+2' },
        C4: { raw: '@SUM(1)' },
        D4: { raw: '-1.2e-6' }
      })
      const blob = await sheetBlob(s, { B1: 3, D1: false, C3: -2.5, D3: '  =2+2' }, format)
      expect(parseDelimited(await blob.text(), format === 'csv' ? ',' : '\t')).toEqual([
        ['"a"\n,\tb', '3', '', 'FALSE'],
        ['', '', '', ''],
        ['-20', "'\t  =5", '-2.5', "'  =2+2"],
        ["'+formula", "'-1+2", "'@SUM(1)", '-1.2e-6']
      ])
    }
  )
})

describe('Excel download', () => {
  it('writes typed values, widths, formatting and only local formulas', async () => {
    const cells: Cells = {
      A1: { raw: 'Revenue', bold: true },
      B1: { raw: '-12.5', format: 'currency', italic: true },
      A2: { raw: 'TRUE' },
      B2: { raw: '10%', format: 'percent' },
      C2: { raw: '=SUM($B$1;B2)', format: 'accounting' },
      D2: { raw: '2028-02-29', format: 'date' },
      E2: { raw: '=0+0', format: 'integer' },
      F2: { raw: '=1>2' },
      G2: { raw: "'0007" },
      A4: { raw: '=[workbook]Sheet!A1' },
      B4: { raw: '=UNSUPPORTED(1)' },
      C4: { raw: "'=SUM(9,9)" }
    }
    const blob = await sheetBlob(
      sheet(cells),
      {
        B1: -12.5,
        A2: true,
        B2: 0.1,
        C2: -12.4,
        E2: 0,
        F2: false,
        G2: '0007',
        A4: '#REF!',
        B4: '#NAME?',
        C4: '=SUM(9,9)'
      },
      'xlsx'
    )
    expect(blob.type).toContain('spreadsheetml.sheet')
    const { default: Excel } = await import('exceljs')
    const book = new Excel.Workbook()
    await book.xlsx.load(await blob.arrayBuffer())
    const page = book.worksheets[0]
    expect(page.name).not.toMatch(/[\[\]/?]/)
    expect(page.getColumn(1).width).toBeCloseTo(25)
    expect(page.getCell('A1').font.bold).toBe(true)
    expect(page.getCell('B1').font.italic).toBe(true)
    expect(page.getCell('B1').value).toBe(-12.5)
    expect(page.getCell('B1').numFmt).toContain('$')
    expect(page.getCell('A2').value).toBe(true)
    expect(page.getCell('B2').numFmt).toContain('%')
    expect(page.getCell('C2').numFmt).toContain('(')
    expect(page.getCell('C2').formula).toBe('SUM($B$1,B2)')
    expect(page.getCell('C2').result).toBe(-12.4)
    expect(page.getCell('D2').value).toEqual(new Date('2028-02-29T00:00:00Z'))
    expect(page.getCell('E2').result).toBe(0)
    expect(page.getCell('F2').result).toBe(false)
    expect(page.getCell('G2').value).toBe('0007')
    expect(page.getCell('A4').value).toBe(cells.A4.raw)
    expect(page.getCell('B4').value).toBe(cells.B4.raw)
    expect(page.getCell('C4').value).toBe('=SUM(9,9)')
  }, 15000)
})

describe('Image cells', () => {
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='
  const image = { id: 'abc', name: 'Picture.png' }
  const grid = sheet({ B2: { raw: '', image }, C5: { raw: 'Caption', image } })

  it('embeds a single copy of the photo at both positions and keeps its caption in Excel', async () => {
    vi.mocked(call).mockResolvedValueOnce({ data: png })
    const blob = await sheetBlob(grid, {}, 'xlsx')
    const { default: Excel } = await import('exceljs')
    const book = new Excel.Workbook()
    await book.xlsx.load(await blob.arrayBuffer())
    const page = book.worksheets[0]
    const pictures = page.getImages()
    expect(pictures).toHaveLength(2)
    expect(pictures[0].imageId).toBe(pictures[1].imageId)
    expect(pictures.map((p) => [p.range.tl.row, p.range.tl.col])).toEqual([
      [1, 1],
      [4, 2]
    ])
    expect(page.getCell('C5').value).toBe('Caption')
    expect(page.getRow(2).height).toBeGreaterThan(40)
  }, 15000)

  it('renders a photo in PDF and falls back to its name for plain text', async () => {
    vi.mocked(call).mockResolvedValueOnce({ data: png })
    const blob = await sheetBlob(grid, {}, 'pdf')
    expect(Buffer.from(await blob.arrayBuffer()).toString('latin1')).toMatch(/\/Subtype \/Image/)
    expect(await (await sheetBlob(grid, {}, 'csv')).text()).toContain('Picture.png')
  }, 15000)

  it('refuses to include a non-picture attachment', async () => {
    vi.mocked(call).mockResolvedValueOnce({ data: 'PGh0bWw+' })
    await expect(sheetBlob(grid, {}, 'xlsx')).rejects.toThrow(/PNG or JPEG/)
  })
})

describe('PDF download', () => {
  it('generates an actual multi-page landscape PDF for a wide table', async () => {
    const cells: Cells = {}
    for (let i = 0; i < 47; i++)
      for (let j = 0; j < 6; j++) cells[address(i, j)] = { raw: i ? String(i * j) : 'Column ' + j }
    const blob = await sheetBlob(sheet(cells), {}, 'pdf')
    const data = Buffer.from(await blob.arrayBuffer()).toString('latin1')
    expect(data.startsWith('%PDF-')).toBe(true)
    expect(data.match(/\/Type \/Page\b/g)?.length).toBeGreaterThan(1)
    expect(data).toMatch(/\/MediaBox \[0 0 841[.\d]* 595[.\d]*\]/)
  }, 15000)
  it('repeats headings, splits column groups, preserves formatting and skips empty space', async () => {
    const pdfCall = vi.spyOn(pdf, 'pdfBlob').mockResolvedValueOnce(new Blob())
    try {
      const cells: Cells = {}
      for (let i = 0; i < 9; i++) {
        cells[address(0, i)] = { raw: 'Column ' + i }
        cells[address(9999, i)] = { raw: '=3/4', format: 'percent', italic: true }
      }
      await sheetBlob(sheet(cells), { A10000: 0.75 }, 'pdf')
      const [parts, wide] = pdfCall.mock.calls[0]
      expect(wide).toBe(true)
      const tables = parts.filter((part): part is ContentTable => typeof part === 'object' && 'table' in part)
      expect(tables).toHaveLength(2)
      expect(tables[0].table.headerRows).toBe(2)
      expect(tables[0].table.body).toHaveLength(3)
      expect(tables[0].table.body[2][0]).toMatchObject({ text: '10000' })
      expect(tables[0].table.body[2][1]).toMatchObject({ text: '75.00%', italics: true })
    } finally {
      pdfCall.mockRestore()
    }
  })
})
