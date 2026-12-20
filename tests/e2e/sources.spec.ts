import { test, expect, type Page } from '@playwright/test'
import { strToU8, zipSync } from 'fflate'
import { call } from './api'

async function library(page: Page) {
  await page.goto('/')
  const project = 'Reading ' + crypto.randomUUID().slice(0, 8)
  await page.getByRole('button', { name: 'New project' }).click()
  await page.getByLabel('Project name').fill(project)
  await page.getByRole('dialog').getByRole('button', { name: 'Create project' }).click()
  await page.getByRole('button', { name: project, exact: true }).click()
  await page
    .getByRole('navigation', { name: 'Project views' })
    .getByRole('button', { name: 'Library' })
    .click()
  await expect(page.getByLabel('Search library')).toBeVisible()
  return (await call(page, 'get_context', {})).projects.find((p: { name: string }) => p.name === project)
    .id as string
}

async function picture(page: Page) {
  const png = await page.evaluate(() => {
    const c = document.createElement('canvas')
    c.width = 1100
    c.height = 250
    const ctx = c.getContext('2d')!
    ctx.fillStyle = 'white'
    ctx.fillRect(0, 0, c.width, c.height)
    ctx.fillStyle = 'black'
    ctx.font = '70px sans-serif'
    ctx.fillText('LOCAL RESEARCH', 60, 145)
    return c.toDataURL().split(',')[1]
  })
  return Buffer.from(png, 'base64')
}

// A short, searchable PDF with a generated xref table and a standard font.
function pdf() {
  const body = 'BT /F1 22 Tf 50 680 Td (Reading notes on energy) Tj ET'
  const nodes = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Count 1 /Kids [3 0 R] >>',
    '<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R /MediaBox [0 0 595 842] >>',
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
    '<< /Length ' + body.length + ' >>\nstream\n' + body + '\nendstream'
  ]
  // Span multiple upload chunks and force the reader to fetch a later range.
  let data = '%PDF-1.4\n' + ('%' + ' '.repeat(998) + '\n').repeat(1200),
    refs = 'xref\n0 6\n0000000000 65535 f \n'
  nodes.forEach((node, i) => {
    refs += String(data.length).padStart(10, '0') + ' 00000 n \n'
    data += i + 1 + ' 0 obj\n' + node + '\nendobj\n'
  })
  return Buffer.from(
    data + refs + 'trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n' + data.length + '\n%%EOF\n'
  )
}

test('a web source links to a local PDF and a saved quote keeps its location', async ({ page }) => {
  const project_id = await library(page)
  await page.getByRole('button', { name: 'Add link' }).click()
  await page.getByLabel('Web address').fill('https://example.org/' + project_id)
  await page.getByLabel('Title', { exact: true }).fill('Energy article')
  await page.getByRole('button', { name: 'Save link' }).click()
  const attach = page.waitForEvent('filechooser')
  await page.getByRole('button', { name: 'Attach file' }).click()
  await (await attach).setFiles({ name: 'Energy.pdf', mimeType: 'application/pdf', buffer: pdf() })
  await page.getByRole('button', { name: /Energy.pdf.*source/ }).click()
  await expect(page.locator('.frame canvas')).toBeVisible({ timeout: 20000 })
  const text = page.getByText('Reading notes on energy', { exact: true })
  await expect(text).toBeVisible()
  await text.evaluate((el) => window.getSelection()?.selectAllChildren(el))
  await page.getByRole('button', { name: 'Save quote' }).click()
  await page.getByRole('button', { name: 'Save note' }).click()
  await expect(page.getByRole('dialog')).toBeHidden()
  const notes = await call(page, 'list_notes', { project_id })
  expect(notes[0]).toMatchObject({ locator: 'Page 1', quote: 'Reading notes on energy' })
  const source = (await call(page, 'list_sources', { project_id })).find(
    (s: { format: string }) => s.format === 'pdf'
  )
  expect(notes[0]).toMatchObject({ source_id: source.id, source_page: 1 })
  await expect
    .poll(async () => (await call(page, 'get_connections', { kind: 'source', id: source.id })).links)
    .toEqual(
      expect.arrayContaining([
        expect.objectContaining({ from_kind: 'note', locator: 'Page 1', to_id: source.id }),
        expect.objectContaining({ from_kind: 'source', to_id: source.id })
      ])
    )
})

test('indexes slides and speaker notes, displays an embedded picture and runs English OCR locally', async ({
  page
}) => {
  const project_id = await library(page)
  const zip = zipSync({
    'ppt/presentation.xml': strToU8(
      '<p:presentation><p:sldIdLst><p:sldId r:id="r1"/></p:sldIdLst></p:presentation>'
    ),
    'ppt/_rels/presentation.xml.rels': strToU8(
      '<Relationships><Relationship Id="r1" Type="x/slide" Target="slides/slide1.xml"/></Relationships>'
    ),
    'ppt/slides/slide1.xml': strToU8(
      '<p:sld><a:p><a:t>Research design</a:t></a:p><a:blip r:embed="r2"/></p:sld>'
    ),
    'ppt/slides/_rels/slide1.xml.rels': strToU8(
      '<Relationships><Relationship Id="r2" Type="x/image" Target="../media/image1.png"/><Relationship Id="r3" Type="x/notesSlide" Target="../notesSlides/notesSlide1.xml"/></Relationships>'
    ),
    'ppt/notesSlides/notesSlide1.xml': strToU8('<p:notes><a:p><a:t>Observe weather</a:t></a:p></p:notes>'),
    'ppt/media/image1.png': await picture(page)
  })
  const choose = page.waitForEvent('filechooser')
  await page.getByRole('button', { name: 'Upload files' }).click()
  await (
    await choose
  ).setFiles({
    name: 'Slides.pptx',
    mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
    buffer: Buffer.from(zip)
  })
  await page.getByRole('button', { name: 'Open Slides.pptx' }).click()
  await expect(page.getByText(/Speaker notes\s+Observe weather/)).toBeVisible({ timeout: 12000 })
  await expect(page.locator('.frame canvas')).toBeVisible()
  await page.getByRole('button', { name: 'Run English OCR' }).click()
  await expect(page.getByText(/LOCAL RESEARCH/)).toBeVisible({ timeout: 30000 })
  const hits = await call(page, 'search_sources', { project_id, query: 'weather' })
  expect(hits[0]).toMatchObject({ locator: 'Slide 1', title: 'Slides.pptx' })
  await page.getByRole('button', { name: 'Library', exact: true }).last().click()
  await page.getByLabel('Search library').fill('weather')
  await page.getByRole('button', { name: /Slide 1.*Observe weather/ }).click()
  await expect(page.locator('.frame canvas')).toBeVisible()
})
