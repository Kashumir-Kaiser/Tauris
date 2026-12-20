import { expect, test } from '@playwright/test'
import { readFile } from 'node:fs/promises'
import { call } from './api'

test('downloads a saved draft from the keyboard and opens linked sheets on narrow screens', async ({
  page
}) => {
  test.setTimeout(60000)
  await page.setViewportSize({ width: 390, height: 700 })
  await page.goto('/')
  const title = 'Report ' + crypto.randomUUID().slice(0, 8)
  const { id } = await call(page, 'create_deadline', { title, due_local: '2029-05-10' })
  await page.goto('/?downloads#deadline/' + id)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await body.fill('Trade & growth — Αθήνα')
  const button = page.getByRole('button', { name: 'Export', exact: true })
  await button.click()
  await expect(page.getByRole('button', { name: 'PDF', exact: true })).toBeFocused()
  await page.keyboard.press('ArrowDown')
  await expect(page.getByRole('button', { name: 'Word document' })).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(button).toBeFocused()

  for (const [option, extension, signature] of [
    ['PDF', 'pdf', '%PDF-'],
    ['Word document', 'docx', 'PK'],
    ['Plain text', 'txt', 'Trade & growth — Αθήνα'],
    ['Web page', 'html', 'Trade &amp; growth — Αθήνα'],
    ['CSV', 'csv', 'Trade & growth — Αθήνα']
  ]) {
    await button.click()
    const received = page.waitForEvent('download')
    await page.getByRole('button', { name: option, exact: true }).click()
    const file = await received
    expect(file.suggestedFilename()).toBe(title + '.' + extension)
    const bytes = await readFile(await file.path())
    expect(bytes.includes(Buffer.from(signature))).toBe(true)
  }

  const sheets = page.getByRole('button', { name: 'Sheets for this deadline' })
  await expect(sheets).toBeInViewport()
  await sheets.click()
  await expect(page.getByRole('heading', { name: 'Linked sheets' })).toBeVisible()
  await expect(page.getByRole('button', { name: title, exact: true })).toBeVisible()
})
