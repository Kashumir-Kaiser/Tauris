import { test, expect } from '@playwright/test'
import { call } from './api'

test('notebook pages past 500 notes with one tag batch per page and keeps a pending quote', async ({
  page
}) => {
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  const title = 'Notebook ' + crypto.randomUUID()
  await page.goto('/')
  await button('Research').click()
  await button('Library').click()
  await button('Paste transcript').click()
  await page.getByLabel('Transcript title').fill(title)
  await page
    .getByLabel('Transcript text')
    .fill('00:00:01 CEO: Revenue rose.\n00:00:12 CFO: Cash flow improved.')
  await button('Save transcript').click()
  const words = page.locator('.words')
  await expect(words).toHaveText('Revenue rose.', { timeout: 18000 })
  const [source] = await call(page, 'list_sources', { query: title })

  // The Rust tests cover database paging. Simulate a slow filter and a long
  // notebook here without writing hundreds of records to the test workspace.
  const date = '2026-01-01T00:00:00Z'
  const rows = Array.from({ length: 501 }, (_, index) => ({
    id: 'note' + index,
    title: 'Entry ' + (index + 1),
    tags: [],
    created_at: date,
    body: 'Check $ACME',
    ...(index === 500 && { quote: 'Cash flow', source_anchor: { page: 2, start: 0, end: 9 } })
  }))
  const tag = { id: 'acme', kind: 'ticker', name: 'Acme', symbol: 'ACME', aliases: [] }
  const batches: number[] = []
  const offsets: number[] = []
  let individual = 0,
    highlights = 0
  let release!: () => void
  const held = new Promise<void>((resolve) => {
    release = resolve
  })
  await page.route('**/api', async (route) => {
    const { action, args } = route.request().postDataJSON()
    if (action === 'list_notes' && args.notebook_page) {
      if (args.highlights_only && ++highlights === 1) await held
      const start = args.cursor?.seq ?? 0
      if (!args.highlights_only) offsets.push(start)
      const pool = args.highlights_only ? rows.slice(-1) : rows
      const end = start + args.limit
      const next_cursor = end < pool.length ? { updated_at: date, seq: end } : null
      return route.fulfill({ json: { result: { items: pool.slice(start, end), next_cursor } } })
    }
    if (action === 'list_entity_tags_batch') {
      batches.push(args.ids.length)
      return route.fulfill({
        json: { result: Object.fromEntries(args.ids.map((id: string) => [id, [tag]])) }
      })
    }
    if (action === 'list_entity_tags' && args.kind === 'note') individual++
    return route.continue()
  })
  await page.goto('/?large#source/' + source.id)
  const notes = page.locator('.notes article')
  const tabs = page.locator('.notes .tabs')
  const more = page.locator('.notes > button', { hasText: 'Load more notes' })
  await expect(notes).toHaveCount(80)
  await words.evaluate((el) => {
    const text = document.createTreeWalker(el, NodeFilter.SHOW_TEXT).nextNode()!
    window.getSelection()?.setBaseAndExtent(text, 0, text, 7)
  })
  await expect(button('Save quote')).toBeVisible()
  await page.getByLabel('Quick note').fill('Follow up')
  await tabs.getByRole('button', { name: 'Highlights' }).click()
  await expect.poll(() => highlights).toBe(1)
  await tabs.getByRole('button', { name: /^All notes/ }).click()
  release()
  for (const count of [160, 240, 320, 400, 480, 501]) {
    await more.click()
    await expect(notes).toHaveCount(count)
  }
  await expect(more).toHaveCount(0)
  await expect(notes.last().getByRole('button', { name: '$ACME' })).toBeVisible()
  expect(offsets).toEqual([0, 80, 160, 240, 320, 400, 480])
  expect(batches).toEqual([80, 80, 80, 80, 80, 80, 21])
  expect(individual).toBe(0)
  await tabs.getByRole('button', { name: 'Highlights' }).click()
  await expect(notes).toHaveCount(1)
  await expect(notes).toContainText('Entry 501')
  await notes.getByTitle('Show passage').click()
  await expect(words.locator('.current')).toHaveText('Cash flow')
  await expect(page.locator('.notes .excerpt blockquote')).toHaveText('Revenue')
  await expect(page.getByLabel('Quick note')).toHaveValue('Follow up')
})

test('unfiltered entity activity and its agenda share one request', async ({ page }) => {
  await page.goto('/')
  const symbol = 'F' + crypto.randomUUID().slice(0, 7).toUpperCase()
  const { id } = await call(page, 'create_entity', { name: 'Issuer ' + symbol, kind: 'ticker', symbol })
  const title = 'Review $' + symbol
  await call(page, 'create_deadline', { title, due_local: '2099-03-20' })
  let reads = 0
  page.on('request', (request) => {
    if (request.url().endsWith('/api') && request.postDataJSON().action === 'get_entity_context') reads++
  })
  await page.goto('/?agenda#entity/' + id)
  const agenda = page.getByRole('complementary')
  await expect(agenda.getByText(title, { exact: true })).toBeVisible()
  await expect(agenda.getByRole('button', { name: 'View deadlines (1)' })).toBeVisible()
  expect(reads).toBe(1)
  await page.getByLabel('Item type').selectOption('note')
  await expect(page.getByText('No activity matches these filters.')).toBeVisible()
  await expect(agenda.getByText(title, { exact: true })).toBeVisible()
})
