import { test, expect, type Page } from '@playwright/test'
import { call } from './api'

async function create(page: Page) {
  await page.goto('/')
  const title = 'Writing ' + crypto.randomUUID().slice(0, 8)
  const { id } = await call(page, 'create_deadline', { title, due_local: '2028-12-10' })
  await page.goto('/?editor#deadline/' + id)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeVisible()
  return { id, body }
}
test('saves rich text, cites an immutable excerpt and exports a trail', async ({ page }) => {
  const { id, body } = await create(page)
  await body.click()
  await page.keyboard.press('/')
  await page.getByRole('button', { name: 'Heading 2', exact: true }).click()
  await expect(body).toBeFocused()
  await page.keyboard.insertText('Literature review')
  await expect(body.locator('h2')).toHaveText('Literature review')
  await page.keyboard.press('Enter')
  await page.keyboard.insertText('Monetary policy influences inflation. ')
  if (!(await page.getByText('New note', { exact: true }).isVisible())) {
    await page.locator('.research-toggle').click()
  }
  await page.getByText('New note', { exact: true }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title', { exact: true }).fill('Annual report')
  await dialog.getByLabel('Author').fill('Bank')
  await dialog.getByLabel('Exact quotation').fill('Changes in prices.')
  await dialog.getByRole('button', { name: 'Save note' }).click()
  await page.getByRole('button', { name: 'Cite', exact: true }).click()
  await expect(body.locator('.evidence')).toHaveText('[Bank]')
  await expect(page.locator('.save-state')).toContainText('Saved')
  const deadline_id = id
  const [note] = await call(page, 'list_notes', { deadline_id })
  await call(page, 'save_research_note', { ...note, quote: 'New excerpt' })
  await page.reload()
  await body.locator('.evidence').click()
  await expect(dialog.locator('blockquote')).toHaveText('Changes in prices.')
  await dialog.getByRole('button', { name: 'Close note' }).click()
  await page.getByRole('button', { name: 'Export', exact: true }).click()
  const download = page.waitForEvent('download')
  await page.getByRole('button', { name: 'Research trail' }).click()
  expect((await download).suggestedFilename()).toContain('Research trail')
})

test('reviews a proposed edit and restores the previous version', async ({ page }) => {
  const { id, body } = await create(page)
  await body.fill('Original wording')
  await expect(page.locator('.save-state')).toContainText('Saved')
  const { revision } = await call(page, 'read_document', { deadline_id: id })
  await call(page, 'propose_document_edit', {
    deadline_id: id,
    revision,
    mode: 'append',
    text: 'Suggested sentence'
  })
  await page.reload()
  await page.getByRole('button', { name: 'Suggested edits' }).click()
  await expect(body).not.toContainText('Suggested sentence')
  await page.getByRole('button', { name: 'Accept', exact: true }).click()
  await expect(body).toContainText('Suggested sentence')
  await page.getByRole('button', { name: 'Version history' }).click()
  await page.locator('.revision').nth(1).click()
  await page.getByRole('button', { name: 'Restore', exact: true }).click()
  await expect(body).toHaveText('Original wording')
})

test('draft mentions preserve clickable entity references across reload', async ({ page }) => {
  const { body } = await create(page)
  const symbol = 'Z' + crypto.randomUUID().slice(0, 6).toUpperCase()
  const ticker = await call(page, 'create_entity', { kind: 'ticker', name: 'Markets ' + symbol, symbol })
  await body.click()
  await page.keyboard.insertText('$' + symbol)
  await expect(page.getByRole('option', { name: new RegExp(symbol) })).toBeVisible()
  await page.keyboard.press('Enter')
  const links = body.locator('[data-kind="entity"]')
  await expect(links).toHaveAttribute('data-target', ticker.id)
  await page.keyboard.press('Space')
  await page.keyboard.press('@')
  await page.getByLabel('Filter options').fill(symbol)
  await page
    .getByRole('dialog')
    .getByRole('button', { name: new RegExp(symbol) })
    .click()
  await expect(links).toHaveCount(2)
  await expect(page.locator('.save-state')).toContainText('Saved')
  await page.reload()
  await expect(links).toHaveCount(2)
  await links.first().click()
  await expect(page).toHaveURL(new RegExp('#entity/' + ticker.id))
})
