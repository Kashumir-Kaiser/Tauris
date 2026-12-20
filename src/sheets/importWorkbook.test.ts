import ExcelJS from 'exceljs'
import { strToU8, unzipSync, zipSync } from 'fflate'
import { describe, expect, it } from 'vitest'
import { importWorkbook } from './importWorkbook'
import { address } from './model'

async function sample(fill: (sheet: ExcelJS.Worksheet, book: ExcelJS.Workbook) => void) {
  const book = new ExcelJS.Workbook()
  fill(book.addWorksheet('Budget & costs'), book)
  // The Node build of ExcelJS may return a view into a larger Buffer.
  return new Uint8Array(await book.xlsx.writeBuffer()).slice().buffer
}

describe('local XLSX import', () => {
  it('reads the first worksheet, formatting, dates, sparse values and bounded widths', async () => {
    const data = await sample((sheet, book) => {
      book.properties.date1904 = true
      sheet.addRow(['Amount', 12.75, 0.25, new Date('2032-02-29T00:00:00Z'), true, -42, 3])
      sheet.getCell('A1').font = { bold: true, italic: true }
      sheet.getCell('B1').numFmt = '"$"#,##0.00'
      sheet.getCell('C1').numFmt = '0.00%'
      sheet.getCell('D1').numFmt = 'yyyy-mm-dd'
      sheet.getCell('F1').numFmt = '_("$"* #,##0.00_);_("$"* (#,##0.00);_("$"* "-"??_);_(@_)'
      sheet.getCell('G1').numFmt = '#,##0'
      sheet.getColumn(1).width = 2
      sheet.getColumn(2).width = 20
      sheet.getColumn(3).width = 120
      sheet.getCell('CV10000').value = 0
      book.addWorksheet('Skipped').getCell('ZZ20000').value = 4
    })
    const { cells, name, widths, warning } = await importWorkbook(data)
    expect(name).toBe('Budget & costs')
    expect(cells).toEqual({
      A1: { raw: 'Amount', bold: true, italic: true },
      B1: { raw: '12.75', format: 'currency' },
      C1: { raw: '0.25', format: 'percent' },
      D1: { raw: '2032-02-29', format: 'date' },
      E1: { raw: 'TRUE' },
      F1: { raw: '-42', format: 'accounting' },
      G1: { raw: '3', format: 'integer' },
      CV10000: { raw: '0' }
    })
    expect(widths).toEqual({ 0: 56, 1: 145, 2: 480 })
    expect(warning).toMatch(/first worksheet/)
  })

  it('keeps supported formulas, converts unsupported formulas to inert results and strips links', async () => {
    const data = await sample((sheet, book) => {
      sheet.addRow([2, 3, '=A1+B1', '0012'])
      sheet.getCell('E1').value = { formula: 'SUM($A$1:B1)', result: 5 }
      sheet.getCell('F1').value = { formula: 'Other!A1', result: 0 }
      sheet.getCell('G1').value = { formula: 'OTHERFUNC()', result: '=8+8' }
      sheet.getCell('H1').value = { formula: 'Other!D5' }
      sheet.getCell('I1').value = { text: 'Example', hyperlink: 'https://example.org/' }
      sheet.getCell('J1').value = { richText: [{ text: '=' }, { text: '1+2' }] }
      sheet.getCell('K1').value = '   =A1'
      sheet.getCell('L1').value = '2026 prices'
      book.addWorksheet('Other').getCell('A1').value = 0
    })
    const { cells, warning } = await importWorkbook(data)
    expect(cells.C1.raw).toBe("'=A1+B1")
    expect(cells.D1.raw).toBe("'0012")
    expect(cells.E1.raw).toBe('=SUM($A$1:B1)')
    expect(cells.F1.raw).toBe('0')
    expect(cells.G1.raw).toBe("'=8+8")
    expect(cells.H1.raw).toBe('#N/A')
    expect(cells.I1).toEqual({ raw: 'Example' })
    expect(cells.J1.raw).toBe("'=1+2")
    expect(cells.K1.raw).toBe("'   =A1")
    expect(cells.L1.raw).toBe('2026 prices')
    expect(warning).toMatch(/cached values/)
    expect(warning).toMatch(/#N\/A/)
    expect(warning).toMatch(/Links/)
  })

  it('distinguishes color and locale codes from date and currency formats', async () => {
    const data = await sample((sheet) => {
      sheet.addRow([-2.75, 0])
      sheet.getCell('A1').numFmt = '#,##0.00;[Red](#,##0.00)'
      sheet.getCell('B1').value = { formula: 'DATE(2028,2,29)', result: 46812 }
      sheet.getCell('B1').numFmt = '[$-409]mmm d, yyyy'
    })
    const { cells } = await importWorkbook(data)
    expect(cells.A1).toEqual({ raw: '-2.75', format: 'number' })
    expect(cells.B1).toEqual({ raw: '=DATE(2028,2,29)', format: 'date' })
  })

  it('rejects invalid files and macro content', async () => {
    await expect(importWorkbook(strToU8('plain text').buffer)).rejects.toThrow(/xlsx/)
    const parts = unzipSync(new Uint8Array(await sample((s) => s.addRow([1]))))
    const macro = zipSync({ ...parts, 'xl/vbaProject.bin': new Uint8Array(1) })
    await expect(importWorkbook(macro.buffer)).rejects.toThrow(/macros/)
    parts['xl/workbook.xml'] = strToU8('<!DOCTYPE workbook><workbook/>')
    await expect(importWorkbook(zipSync(parts).buffer)).rejects.toThrow(/xlsx/)
  })

  it('bounds both input and expanded ZIP data before building a workbook', async () => {
    await expect(importWorkbook(new ArrayBuffer(8 * 1024 * 1024 + 1))).rejects.toThrow(/8 MiB/)
    const part = new Uint8Array(1024 * 1024)
    const files = Object.fromEntries(Array.from({ length: 33 }, (_, i) => ['page' + i, part]))
    const big = zipSync(files, { level: 1 })
    await expect(importWorkbook(big.buffer)).rejects.toThrow(/32 MiB/)
  })

  it.each(['A10001', 'CW1'])('rejects out-of-bounds address %s', async (key) => {
    const data = await sample((sheet) => {
      sheet.getCell(key).value = 1
    })
    await expect(importWorkbook(data)).rejects.toThrow(/10,000 rows/)
  })

  it('rejects more than 50,000 values before ExcelJS materializes the worksheet', async () => {
    const parts = unzipSync(new Uint8Array(await sample((sheet) => sheet.addRow([1]))))
    const body = Array.from({ length: 501 }, (_, row) => {
      const values = Array.from({ length: 100 }, (_, col) => `<c r="${address(row, col)}"><v>1</v></c>`)
      return `<row r="${row + 1}">${values.join('')}</row>`
    })
    parts['xl/worksheets/sheet1.xml'] = strToU8(
      `<worksheet><sheetData>${body.join('')}</sheetData></worksheet>`
    )
    await expect(importWorkbook(zipSync(parts, { level: 0 }).buffer)).rejects.toThrow(/50,000 cells/)
  })

  it('enforces per-cell limits and total serialized byte size even with shared strings', async () => {
    const long = await sample((sheet) => sheet.addRow(['x'.repeat(4097)]))
    await expect(importWorkbook(long)).rejects.toThrow(/4,096 characters/)
    const large = await sample((sheet) => {
      const text = '界'.repeat(4000)
      for (let i = 0; i < 360; i++) sheet.addRow([text])
    })
    await expect(importWorkbook(large)).rejects.toThrow(/4 MiB/)
  })
})
