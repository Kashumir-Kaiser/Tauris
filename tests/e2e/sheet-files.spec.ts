import { expect, test as base, type Page } from '@playwright/test'
import { readFile } from 'node:fs/promises'
import ExcelJS from 'exceljs'
import { call } from './api'

const test = base.extend<{ sheet: { id: string; title: string } }>({
  sheet: async ({ page }, use) => {
    await page.goto('/')
    const title = 'Sales ' + crypto.randomUUID().slice(0, 8)
    const { id } = await call(page, 'create_sheet', {
      title,
      widths: { 0: 180, 1: 130 },
      cells: {
        A1: { raw: 'Item', bold: true },
        B1: { raw: 'Amount', bold: true },
        A2: { raw: 'Café, April' },
        B2: { raw: '12.5', format: 'currency', italic: true },
        A3: { raw: 'May' },
        B3: { raw: '35', format: 'currency' },
        A4: { raw: 'Total' },
        B4: { raw: '=SUM(B2:B3)', format: 'currency', bold: true }
      }
    })
    await page.goto('/?sheet-files#sheet/' + id)
    await expect(page.getByLabel('Sheet name')).toHaveValue(title)
    await use({ id, title })
  }
})

async function download(page: Page, title: string, extension: string) {
  await page.getByRole('button', { name: 'Download sheet' }).click()
  const dialog = page.getByRole('dialog', { name: 'Download sheet' })
  const pending = page.waitForEvent('download')
  await dialog
    .getByRole('button')
    .filter({ hasText: '.' + extension })
    .click()
  const file = await pending
  expect(file.suggestedFilename()).toBe(title + '.' + extension)
  await expect(dialog).toBeHidden()
  return file.path()
}

async function reimport(page: Page, name: string, path: string, mimeType: string) {
  await page.getByRole('button', { name: 'Back to sheets' }).click()
  const pick = page.waitForEvent('filechooser')
  await page.getByRole('button', { name: 'Import', exact: true }).click()
  await (await pick).setFiles({ name, mimeType, buffer: await readFile(path) })
  await expect(page.getByLabel('Sheet name')).toHaveValue(name.slice(0, name.lastIndexOf('.')))
  await expect(page).toHaveURL(/#sheet\/[a-f0-9-]+$/)
  const id = new URL(page.url()).hash.split('/')[1]
  return call(page, 'get_sheet', { id })
}

test('downloads a workbook with live formulas and imports it through the sheet library', async ({
  page,
  sheet
}) => {
  const path = await download(page, sheet.title, 'xlsx')
  const workbook = new ExcelJS.Workbook()
  await workbook.xlsx.readFile(path)
  const tab = workbook.worksheets[0]
  expect(tab.name).toBe(sheet.title)
  expect(tab.getCell('B4').formula).toBe('SUM(B2:B3)')
  expect(tab.getCell('B4').result).toBe(47.5)
  expect(tab.getCell('B2').numFmt).toContain('$')
  expect(tab.getCell('B2').font.italic).toBe(true)
  const imported = await reimport(
    page,
    sheet.title + ' copy.xlsx',
    path,
    'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
  )
  expect(imported.id).not.toBe(sheet.id)
  expect(imported.cells.A2.raw).toBe('Café, April')
  expect(imported.cells.B2).toMatchObject({ raw: '12.5', format: 'currency', italic: true })
  expect(imported.cells.B4).toMatchObject({ raw: '=SUM(B2:B3)', format: 'currency', bold: true })
})

test('downloads a PDF and delimited values, then imports the quoted CSV', async ({ page, sheet }) => {
  const pdf = await readFile(await download(page, sheet.title, 'pdf'))
  expect(pdf.subarray(0, 5).toString()).toBe('%PDF-')
  expect(pdf.subarray(-32).toString()).toContain('%%EOF')
  for (const extension of ['txt', 'tsv']) {
    const text = await readFile(await download(page, sheet.title, extension), 'utf8')
    expect(text).toContain('Café, April\t12.5')
    expect(text).toContain('Total\t47.5')
    expect(text).not.toContain('=SUM')
  }
  const csv = await download(page, sheet.title, 'csv')
  const text = await readFile(csv, 'utf8')
  expect(text).toContain('"Café, April",12.5')
  expect(text).toContain('Total,47.5')
  const imported = await reimport(page, sheet.title + ' values.csv', csv, 'text/csv')
  expect(imported.id).not.toBe(sheet.id)
  expect(imported.cells.A2.raw).toBe('Café, April')
  expect(imported.cells.B4.raw).toBe('47.5')
})
