import { expect, test, type Page } from '@playwright/test'
import { readFile } from 'node:fs/promises'
import { unzipSync } from 'fflate'
import { call } from './api'

async function seed(page: Page) {
  await page.goto('/')
  const title = 'Evidence ' + crypto.randomUUID().slice(0, 8)
  const { id } = await call(page, 'create_deadline', { title, due_local: '2029-01-04' })
  const cells = { A1: { raw: 'Key' }, B1: { raw: 'Value' }, A2: { raw: 'Growth' }, B2: { raw: '=10+2' } }
  const sheet = await call(page, 'create_sheet', { title, deadline_id: id, cells })
  await page.goto('/?figures#deadline/' + id)
  return { id, sheet, title }
}

async function insert(page: Page) {
  await page.getByRole('button', { name: 'Insert', exact: true }).click()
  return page.getByRole('dialog', { name: 'Insert figure' })
}

async function download(page: Page, name: string) {
  await page.getByRole('button', { name: 'Export', exact: true }).click()
  const event = page.waitForEvent('download')
  await page.getByRole('button', { name, exact: true }).click()
  const file = await event
  return readFile(await file.path())
}

test('insert a verified table, update it explicitly and retain the evidence after sheet deletion', async ({
  page
}) => {
  const { id, sheet, title } = await seed(page)
  const dialog = await insert(page)
  await expect(dialog.getByRole('combobox', { name: 'Sheet', exact: true })).toHaveValue(sheet.id)
  await dialog.getByLabel('Cell range').fill('A1:B2')
  await expect(dialog.getByRole('cell', { name: '12' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Insert figure' }).click()
  const figure = page.getByRole('figure', { name: title })
  await expect(figure).toContainText('Revision 1')
  await figure.getByText('Source details').click()
  await expect(figure.getByRole('cell', { name: '=10+2' })).toBeVisible()
  await expect
    .poll(async () => (await call(page, 'read_document', { deadline_id: id })).content.content[0].type)
    .toBe('figure')
  const next = await call(page, 'save_sheet', { ...sheet, cells: { ...sheet.cells, B2: { raw: '=20+5' } } })
  await page.reload()
  await expect(figure.getByRole('cell', { name: '12' })).toBeVisible()
  await figure.getByRole('button', { name: 'Update', exact: true }).click()
  await expect(figure.getByRole('cell', { name: '25' })).toBeVisible()
  await expect
    .poll(
      async () => (await call(page, 'read_document', { deadline_id: id })).content.content[0].attrs.revision
    )
    .toBe(2)
  await call(page, 'delete_sheet', { id: sheet.id, revision: next.revision })
  await page.reload()
  await expect(figure).toContainText('Snapshot retained')
  await expect(figure.getByRole('cell', { name: '25' })).toBeVisible()
  const trail = (await download(page, 'Research trail')).toString()
  expect(trail).toContain('=20+5')
  expect(trail).toContain('A1:B2')
  expect(trail).toContain(sheet.id)
  await figure.getByRole('button', { name: 'Remove figure' }).click()
  await expect(figure).toHaveCount(0)
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(figure).toContainText('Revision 2')
})

test('insert a linked chart and local image, reuse the attachment and download self-contained documents', async ({
  page
}) => {
  test.setTimeout(90000)
  const { id, sheet, title } = await seed(page)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await body.fill('A report with figures.')
  const dialog = await insert(page)
  await dialog.getByRole('button', { name: 'Bar chart' }).click()
  await dialog.getByLabel('Cell range').fill('A1:B2')
  await expect(dialog.getByRole('img')).toBeVisible()
  await dialog.getByRole('button', { name: 'Insert figure' }).click()
  const chart = page.getByRole('figure', { name: title })
  await expect(chart.getByRole('img')).toBeVisible()
  await insert(page)
  await dialog.getByRole('button', { name: 'Upload image' }).click()
  const picture = await page.screenshot({ clip: { x: 0, y: 0, width: 120, height: 90 } })
  await dialog
    .getByLabel('Image file')
    .setInputFiles({ name: 'Field report.png', mimeType: 'image/png', buffer: picture })
  await expect(dialog.getByLabel('Caption')).toHaveValue('Field report')
  await dialog.getByRole('button', { name: 'Insert figure' }).click()
  const image = page.getByRole('figure', { name: 'Field report' })
  await expect(image.getByRole('img')).toBeVisible()
  const figures = async () =>
    (await call(page, 'read_document', { deadline_id: id })).content.content.filter(
      (n: { type: string }) => n.type === 'figure'
    )
  await expect.poll(async () => (await figures()).length).toBe(2)
  const shared = (await figures())[1].attrs.image
  await call(page, 'save_sheet', { ...sheet, cells: { ...sheet.cells, C1: { raw: '', image: shared } } })
  await insert(page)
  await dialog.getByRole('button', { name: 'Image', exact: true }).click()
  await expect(dialog.getByRole('combobox', { name: 'Image cell' })).toHaveValue('C1')
  await dialog.getByRole('button', { name: 'Insert figure' }).click()
  await expect.poll(async () => (await figures()).length).toBe(3)
  expect((await figures())[2].attrs.image).toEqual(shared)
  await page.reload()
  await expect(page.getByRole('figure')).toHaveCount(3)
  const html = (await download(page, 'Web page')).toString()
  expect(html).toContain('data:image/svg+xml')
  expect(html).toContain('data:image/png;base64,' + picture.toString('base64'))
  const md = (await download(page, 'Markdown')).toString()
  expect(md).toContain('![Figure](data:image/png;base64,')
  expect(md).toContain('![Figure](data:image/svg+xml')
  const entries = unzipSync(await download(page, 'Word document'))
  expect(
    Object.keys(entries).filter((key) => key.startsWith('word/media/') && key.endsWith('.png'))
  ).toHaveLength(2)
  const pdf = await download(page, 'PDF')
  expect(pdf.includes(Buffer.from('/Subtype /Image'))).toBe(true)
})
