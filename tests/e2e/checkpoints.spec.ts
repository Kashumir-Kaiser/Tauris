import { test, expect, type Page } from '@playwright/test'
import { call } from './api'

const recovery = (page: Page) => page.getByRole('dialog', { name: 'Recover unsaved changes' })

// Only observe committed checkpoints. Opening an uninitialized DB would race
// creation of its stores and invalidate the result.
async function checkpoints(page: Page) {
  return page.evaluate(async () => {
    if (!(await indexedDB.databases()).some((x) => x.name === 'tauris-recovery')) return []
    return new Promise<Array<{ id: string; content: string }>>((resolve, reject) => {
      const db = indexedDB.open('tauris-recovery')
      db.onerror = () => reject(db.error)
      db.onsuccess = () => {
        const read = db.result.transaction('checkpoints').objectStore('checkpoints').getAll()
        read.onsuccess = () => resolve(read.result)
        read.onerror = () => reject(read.error)
        db.result.close()
      }
    })
  })
}

test('uncommitted formula survives an interrupted tab without exposing its active draft to a second window', async ({
  page,
  context
}) => {
  await page.goto('/')
  const sheet = await call(page, 'create_sheet', { title: 'Recovery formula', cells: { A1: { raw: '11' } } })
  const identity = await call(page, 'get_bootstrap', {})
  await page.route('**/api', (route) =>
    route.request().postDataJSON().action === 'save_sheet' ? route.abort() : route.continue()
  )
  await page.goto('/?edit#sheet/' + sheet.id)
  await page.locator('[data-cell="B3"]').click()
  await page.getByLabel('Formula bar').fill('=A1*7')
  await expect.poll(async () => (await checkpoints(page))[0]?.content).toContain('=A1*7')
  const other = await context.newPage()
  await other.goto('/')
  await expect(other.getByRole('button', { name: 'New deadline', exact: true })).toBeVisible()
  await expect(recovery(other)).not.toBeVisible()
  // A normal close can flush on visibilitychange after page routes are detached.
  // Interrupt the connection first and verify the write never reached the host.
  await context.setOffline(true)
  try {
    await page.close()
  } finally {
    await context.setOffline(false)
  }
  expect((await call(other, 'get_sheet', { id: sheet.id })).revision).toBe(sheet.revision)
  await other.reload()
  const dialog = recovery(other)
  await expect(dialog).toContainText('=A1*7')
  const saved = other.waitForRequest(
    (r) => r.url().endsWith('/api') && r.postDataJSON().action === 'save_sheet'
  )
  await dialog.getByRole('button', { name: 'Apply draft' }).click()
  expect((await saved).postDataJSON().args.workspace_epoch).toBe(identity.workspace_epoch)
  await expect(dialog).toBeHidden()
  expect((await call(other, 'get_sheet', { id: sheet.id })).cells.B3.raw).toBe('=A1*7')
  await expect.poll(() => checkpoints(other)).toHaveLength(0)
})

test('a newer document revision requires a separate recovery copy', async ({ page, context }) => {
  await page.goto('/')
  const title = 'Draft ' + crypto.randomUUID().slice(0, 8)
  const { id, revision } = await call(page, 'create_document', { title })
  await page.route('**/api', (route) =>
    route.request().postDataJSON().action === 'save_document' ? route.abort() : route.continue()
  )
  await page.goto('/?edit#document/' + id)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await body.click()
  await page.keyboard.insertText('Text from a closed window')
  await expect.poll(async () => (await checkpoints(page))[0]?.content).toContain('Text from a closed window')
  const other = await context.newPage()
  await other.goto('/')
  await call(other, 'save_document', {
    document_id: id,
    revision,
    content: {
      type: 'doc',
      content: [
        {
          type: 'paragraph',
          attrs: { id: crypto.randomUUID() },
          content: [{ type: 'text', text: 'Newer text' }]
        }
      ]
    }
  })
  await page.close()
  await other.reload()
  const dialog = recovery(other)
  await expect(dialog).toContainText('The saved version changed')
  await expect(dialog.getByRole('button', { name: 'Apply draft' })).toHaveCount(0)
  await dialog.getByRole('button', { name: 'Save a copy' }).click()
  await expect(dialog).toBeHidden()
  const docs = await call(other, 'list_items', { kind: 'document', query: title })
  const copy = docs.find((d: { id: string }) => d.id !== id)
  expect(JSON.stringify((await call(other, 'read_document', { document_id: id })).content)).toContain(
    'Newer text'
  )
  expect(JSON.stringify((await call(other, 'read_document', { document_id: copy.id })).content)).toContain(
    'Text from a closed window'
  )
  await expect.poll(() => checkpoints(other)).toHaveLength(0)
})

test('a rejected workspace epoch locks the window and preserves pending edits', async ({ page }) => {
  await page.goto('/')
  const sheet = await call(page, 'create_sheet', { title: 'Epoch guard', cells: {} })
  await page.goto('/?edit#sheet/' + sheet.id)
  await page.route('**/api', (route) =>
    route.request().postDataJSON().action === 'save_sheet'
      ? route.fulfill({ json: { error: 'Workspace changed. Reload Tauris before saving.' } })
      : route.continue()
  )
  await page.getByLabel('Formula bar').fill('Keep this text')
  await page.getByLabel('Formula bar').press('Enter')
  await expect(page.getByRole('dialog', { name: 'Workspace restored' })).toBeVisible()
  await expect.poll(async () => (await checkpoints(page))[0]?.content).toContain('Keep this text')
  expect((await call(page, 'get_sheet', { id: sheet.id })).cells.A1).toBeUndefined()
})

test('emergency bootstrap bypasses ordinary workspace loading and deep links', async ({ page }) => {
  const calls: string[] = []
  await page.route('**/api', (route) => {
    const { action } = route.request().postDataJSON()
    calls.push(action)
    if (action === 'get_bootstrap') return route.fulfill({ json: { result: { recovery_only: true } } })
    if (action === 'emergency_status')
      return route.fulfill({ json: { result: { error: 'Startup check failed', path: 'test', backups: [] } } })
    return route.fulfill({ json: { error: 'Unavailable during recovery' } })
  })
  await page.goto('/#sheet/' + crypto.randomUUID())
  await expect(page.getByRole('heading', { name: 'Workspace recovery' })).toBeVisible()
  await expect(page.getByText('Startup check failed')).toBeVisible()
  expect(calls).not.toContain('get_sheet')
  expect(calls).not.toContain('list_sources')
  await expect(page.getByRole('button', { name: 'New deadline' })).toHaveCount(0)
})

test('edits commit during continuous typing and escape clears a pending cell checkpoint', async ({
  page
}) => {
  await page.clock.install({ time: new Date('2028-02-01T08:00:00Z') })
  await page.goto('/')
  const sheet = await call(page, 'create_sheet', { title: 'Autosave', cells: {} })
  await page.goto('/?edit#sheet/' + sheet.id)
  const name = page.getByLabel('Sheet name')
  await expect(name).toHaveValue('Autosave')
  await page.clock.pauseAt(new Date('2028-02-01T08:05:00Z'))
  for (let i = 0; i < 8; i++) {
    await name.fill('Burst ' + i)
    await page.clock.runFor(200)
  }
  await expect.poll(async () => (await call(page, 'get_sheet', { id: sheet.id })).title).toBe('Burst 7')
  await expect.poll(() => checkpoints(page)).toHaveLength(0)
  const formula = page.getByLabel('Formula bar')
  await formula.fill('Uncommitted')
  await page.clock.runFor(1000)
  await expect.poll(async () => (await checkpoints(page))[0]?.content).toContain('Uncommitted')
  await formula.press('Escape')
  await expect.poll(() => checkpoints(page)).toHaveLength(0)
  expect((await call(page, 'get_sheet', { id: sheet.id })).cells.A1).toBeUndefined()
})

test('a cell reference on an entity opens its offscreen row and column', async ({ page }) => {
  await page.goto('/')
  const symbol = 'T' + crypto.randomUUID().slice(0, 7).toUpperCase()
  const entity = await call(page, 'create_entity', {
    kind: 'ticker',
    name: 'Equity ' + symbol,
    symbol,
    project_id: 'personal'
  })
  const cells = { AZ473: { raw: '$' + symbol } }
  const sheet = await call(page, 'create_sheet', {
    title: 'Forecast ' + symbol,
    project_id: 'personal',
    cells
  })
  await page.goto('/?entity#entity/' + entity.id)
  await page.getByRole('button', { name: 'AZ473', exact: true }).click()
  await expect(page).toHaveURL(new RegExp('#sheet/' + sheet.id))
  await expect(page.locator('[data-cell="AZ473"]')).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByLabel('Formula bar')).toHaveValue(cells.AZ473.raw)
})
