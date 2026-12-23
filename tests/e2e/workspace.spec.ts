import { expect, test } from '@playwright/test'
import { createHash, randomUUID } from 'node:crypto'

test('production bootstrap keeps data private and caches only versioned assets', async ({
  page,
  request
}) => {
  const firstCall = page.waitForResponse((response) => new URL(response.url()).pathname === '/api')
  const root = await page.goto('/')
  const headers = root!.headers()
  expect(headers['cache-control']).toBe('no-store')
  expect(headers['x-robots-tag']).toContain('noindex')
  await expect(page.locator('meta[name="robots"]')).toHaveAttribute('content', /\bnoindex\b/)
  const api = await firstCall
  expect(api.ok()).toBe(true)
  expect(api.headers()['cache-control']).toBe('no-store')

  // Hash the inline bytes as parsed, including line endings from Windows checkouts.
  const theme = await page.locator('head script:not([src])').textContent()
  expect(theme).toContain('tauris-theme')
  const hash = createHash('sha256').update(theme!).digest('base64')
  const scripts = headers['content-security-policy']
    .split(';')
    .find((rule) => rule.trim().startsWith('script-src '))
  expect(scripts).toContain("'sha256-" + hash + "'")
  expect(scripts).not.toContain("'unsafe-inline'")

  const entry = await page.locator('script[type="module"][src]').getAttribute('src')
  expect(entry).toMatch(/^\/assets\/.+-[\w-]{8}\.js$/)
  const asset = await request.get(entry!, { headers: { 'Accept-Encoding': 'gzip' } })
  expect(asset.ok()).toBe(true)
  expect(asset.headers()['content-encoding']).toBe('gzip')
  expect(asset.headers()['vary']).toMatch(/accept-encoding/i)
  expect(asset.headers()['cache-control']).toContain('private')
  expect(asset.headers()['cache-control']).toContain('immutable')
  const missing = await request.get('/assets/missing-12345678.js')
  expect(missing.status()).toBe(404)
  expect(missing.headers()['cache-control']).toBe('no-store')
})

test('create a project, type and search a draft, complete and recover its deadline', async ({ page }) => {
  const suffix = randomUUID().slice(0, 8)
  const project = 'Science ' + suffix
  const title = 'Independent study ' + suffix
  const body = 'Mineralogy' + suffix
  await page.goto('/')
  await page.getByRole('button', { name: 'New project' }).click()
  await page.getByLabel('Project name').fill(project)
  await page.getByRole('dialog').getByRole('button', { name: 'Create project' }).click()
  await expect(page.getByRole('button', { name: project, exact: true })).toBeVisible()
  await page.keyboard.press('n')
  const form = page.getByRole('dialog')
  await form.getByLabel('Deadline title').fill(title)
  await form.getByRole('combobox', { name: 'Project', exact: true }).selectOption(project)
  await form.getByRole('button', { name: 'Create deadline' }).click()
  const draft = page.getByRole('textbox', { name: 'Document body' })
  await draft.fill(body)
  await page.getByRole('button', { name: 'Back', exact: true }).click()
  // The title is visible in both views. Wait for navigation to finish before
  // sending the global search shortcut to the workspace.
  await expect(draft).toBeHidden()
  await expect(page.getByText(title, { exact: true }).first()).toBeVisible()
  await page.keyboard.press('Control+k')
  await form.getByRole('searchbox').fill(body)
  await form.locator('.result').filter({ hasText: body }).click()
  await expect(draft).toHaveText(body)
  await page.getByRole('button', { name: project, exact: true }).click()
  await page.getByTitle('Mark complete').click()
  await expect(page.getByText('Marked complete', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(page.getByText(title, { exact: true })).toBeVisible()
  await page.getByTitle('Move to trash').click()
  await expect(page.getByText('Moved to trash', { exact: true })).toBeVisible()
  await page.locator('nav').getByRole('button', { name: 'Archive', exact: true }).click()
  await page.getByRole('button', { name: 'Trash', exact: true }).click()
  await page.locator('.doc-item', { hasText: title }).getByTitle('Restore').click()
  await expect(page.locator('.doc-item', { hasText: title })).toHaveCount(0)
  await page.getByRole('button', { name: project, exact: true }).click()
  await page.getByText(title, { exact: true }).click()
  await expect(draft).toHaveText(body)
  await expect(page).toHaveTitle('Document · Tauris')
})

test('narrow display keeps navigation, search and deadline creation in reach', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/')
  await expect(page.getByRole('heading', { name: 'Today', exact: true })).toBeVisible()
  await expect(page.locator('.cal')).toBeVisible()
  expect(await page.locator('.pane').evaluate((e) => e.scrollWidth - e.clientWidth)).toBe(0)
  await page.getByRole('button', { name: 'Open navigation' }).click()
  await page.getByRole('button', { name: 'Calendar', exact: true }).click()
  await page.getByTitle('New deadline (N)').click()
  await expect(page.getByLabel('Deadline title')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).not.toBeVisible()
})

test('local API rejects requests from other origins', async ({ request }) => {
  const result = await request.post('/api', {
    headers: { Origin: 'https://example.com', 'X-Tauris': '1' },
    data: { action: 'get_context', args: {} }
  })
  expect(result.status()).toBe(403)
  expect(result.headers()['cache-control']).toBe('no-store')
})

test('a new document opens immediately and is searchable without a deadline', async ({ page }) => {
  const title = 'Unscheduled ' + randomUUID().slice(0, 8)
  const body = 'Working notes ' + randomUUID().slice(0, 8)
  await page.goto('/')
  await page.getByRole('button', { name: 'Documents', exact: true }).click()
  await page.getByRole('button', { name: 'New document', exact: true }).click()
  const form = page.getByRole('dialog', { name: 'New document' })
  await expect(form.getByRole('combobox', { name: 'Project' })).toHaveValue('')
  await form.getByLabel('Document title').fill(title)
  await form.getByRole('button', { name: 'Create document' }).click()
  await expect(page).toHaveURL(/#document\//)
  const draft = page.getByRole('textbox', { name: 'Document body' })
  await draft.fill(body)
  await page.getByRole('button', { name: 'Back', exact: true }).click()
  await page.getByRole('button', { name: 'Without a deadline' }).click()
  await page.getByRole('searchbox', { name: 'Filter titles' }).fill(title)
  await page.getByText(title, { exact: true }).click()
  await expect(draft).toHaveText(body)
})
