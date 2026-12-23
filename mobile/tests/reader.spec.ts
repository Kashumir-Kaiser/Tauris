import { test, expect, type Page } from '@playwright/test'
import { fileURLToPath } from 'node:url'

async function load(page: Page, paired = true) {
  // Match WebViewAssetLoader's production origin and path. No network or
  // running PC is involved, including for pictures and bundled fonts.
  await page.route('**/*', (route) => {
    const u = new URL(route.request().url())
    if (u.origin === 'https://appassets.androidplatform.net') {
      if (/^\/assets\/(index\.html|assets\/[\w.-]+)$/.test(u.pathname))
        return route.fulfill({
          path: fileURLToPath(new URL('../../dist-mobile/' + u.pathname.slice(8), import.meta.url))
        })
      if (u.pathname === '/images/' + 'a'.repeat(64))
        return route.fulfill({
          path: fileURLToPath(new URL('../../src-tauri/icons/icon.png', import.meta.url))
        })
    }
    return route.abort()
  })
  await page.addInitScript((paired) => {
    const today = new Date()
    const tomorrow = new Date(+today + 86400000)
    const iso = (date: Date) =>
      [
        date.getFullYear(),
        String(date.getMonth() + 1).padStart(2, '0'),
        String(date.getDate()).padStart(2, '0')
      ].join('-')
    const deadlines = [
      {
        id: 'north',
        title: 'Review earnings guidance',
        priority: 'high',
        project: 'Northern Markets',
        due_local: iso(today),
        description: 'Check Q4 revenue and operating costs.'
      },
      {
        id: 'east',
        title: 'Valuation memo',
        priority: 'normal',
        project: 'East Group',
        due_local: iso(tomorrow),
        description: ''
      },
      {
        id: 'loan',
        title: 'Loan reconciliation',
        priority: 'normal',
        project: 'Finance',
        due_local: iso(new Date(+today - 86400000)),
        description: ''
      }
    ]
    const doc = {
      id: 'report',
      title: 'Earnings overview',
      revision: 3,
      deadline_id: 'north',
      hash: 'r',
      updated_at: today.toISOString()
    }
    const sheet = {
      id: 'model',
      title: 'Revenue model',
      revision: 4,
      deadline_id: 'north',
      hash: 'm',
      updated_at: today.toISOString()
    }
    const state = {
      paired,
      syncing: false,
      lastSync: Date.now(),
      manifest: {
        v: 1,
        workspace_id: 'test',
        workspace_epoch: 'one',
        deadlines: 'd',
        documents: [doc],
        sheets: [sheet],
        images: []
      }
    }
    const api = {
      onmessage: (_: unknown) => {},
      postMessage(msg: string) {
        const { id, op, arg } = JSON.parse(msg)
        const reply = (v: unknown) => api.onmessage({ data: JSON.stringify(v) })
        let result: unknown = null
        if (op === 'preferences') result = null
        else if (op === 'status') result = state
        else if (op === 'pair') {
          state.paired = true
          reply({ status: state })
        } else if (op === 'forget') reply({ status: { paired: false, syncing: false, lastSync: 0 } })
        else if (op === 'refresh') reply({ status: { ...state, error: 'No Wi-Fi' } })
        else if (op === 'deadlines') result = deadlines
        else if (op === 'document' && arg === doc.id)
          result = {
            ...doc,
            content: [
              { type: 'heading', attrs: { level: 1 }, content: [{ type: 'text', text: 'Revenue growth' }] },
              {
                type: 'paragraph',
                content: [
                  { type: 'text', text: 'Net ' },
                  { type: 'text', text: 'earnings', marks: [{ type: 'bold' }] },
                  { type: 'text', text: ' rose through the fourth quarter.' },
                  { type: 'citation', attrs: { label: '10-K' } }
                ]
              },
              {
                type: 'figure',
                attrs: {
                  kind: 'bar',
                  sheet_id: sheet.id,
                  title: 'Revenue by quarter',
                  revision: 2,
                  range: 'A1:B5',
                  data: [
                    ['Period', 'Revenue'],
                    ['Q1', 44],
                    ['Q2', 50],
                    ['Q3', 47],
                    ['Q4', 65]
                  ],
                  formulas: [
                    ['Period', 'Revenue'],
                    ['Q1', '44'],
                    ['Q2', '50'],
                    ['Q3', '47'],
                    ['Q4', '65']
                  ]
                }
              },
              {
                type: 'figure',
                attrs: {
                  kind: 'image',
                  title: 'Proof',
                  image: { id: 'a'.repeat(64), name: 'Quote.png' },
                  data: [],
                  formulas: []
                }
              },
              { type: 'paragraph', content: [{ type: 'text', text: '<img src=x onerror=alert(1)>' }] }
            ]
          }
        else if (op === 'sheet' && arg === sheet.id) {
          const cells: Record<string, unknown> = {}
          for (let i = 1; i <= 10000; i++)
            for (const col of 'ABCDE') cells[col + i] = { raw: String(i), value: i }
          cells.A1 = { raw: '21', value: 21 }
          cells.B1 = { raw: '=A1*2', value: 42, format: 'currency' }
          cells.C1 = { raw: '=B1*2' }
          result = { ...sheet, widths: { 0: 80 }, cells }
        } else throw Error('Unexpected operation: ' + op)
        queueMicrotask(() => reply({ id, result }))
      }
    }
    Object.assign(window, { Tauris: api })
  }, paired)
  await page.goto('/assets/index.html')
}
test('first pairing, calendar, personal appearance, refresh and disconnect', async ({ page }) => {
  await load(page, false)
  await page.getByRole('button', { name: 'Scan pairing code' }).click()
  await expect(page.getByText('Review earnings guidance')).toBeVisible()
  await page.getByRole('button', { name: 'Calendar', exact: true }).click()
  await expect(page.getByText('Valuation memo')).toHaveCount(0)
  await page.getByRole('button', { name: 'Agenda', exact: true }).click()
  await page.getByRole('button', { name: /Refresh offline copy/ }).click()
  await expect(page.getByText('Offline', { exact: true })).toBeVisible()
  await expect(page.getByText('Valuation memo')).toBeVisible()
  await page.getByRole('button', { name: 'Reading settings' }).click()
  await page.getByRole('button', { name: /^dark$/i }).click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await page.getByRole('button', { name: /Disconnect and erase offline/ }).click()
  await page.getByRole('dialog').getByText('Disconnect and erase').click()
  await expect(page.getByText('Scan pairing code')).toBeVisible()
})
test('linked documents, frozen chart and 50,000 cells stay read-only', async ({ page }, info) => {
  const requests: string[] = []
  const errors: Error[] = []
  page.on('pageerror', (e) => {
    console.error(e)
    errors.push(e)
  })
  page.on('request', (r) => requests.push(r.url()))
  await load(page)
  await page.getByText('Review earnings guidance').waitFor()
  await page.screenshot({ path: info.outputPath('agenda.png') })
  await page.getByText('Review earnings guidance').click()
  await page.getByText('Earnings overview').click()
  await expect(page.getByText('[10-K]')).toBeVisible()
  await expect(page.locator('article img')).toHaveCount(2)
  await expect(page.getByRole('img', { name: 'Proof' })).toHaveJSProperty('naturalWidth', 256)
  await page.screenshot({ path: info.outputPath('report.png') })
  await page.getByRole('button', { name: 'Search document' }).click()
  await page.getByRole('searchbox').fill('Net earnings')
  await expect(page.getByText('1/1')).toBeVisible()
  await page.getByRole('button', { name: 'Close search' }).click()
  await page.getByRole('button', { name: /Enlarge Revenue by quarter/ }).click()
  await page.getByRole('button', { name: 'Zoom in' }).click()
  await expect(page.getByText('150%')).toBeVisible()
  await page.getByRole('button', { name: 'Close picture' }).click()
  await page.getByText('Open sheet').click()
  await expect(page.locator('#cell-B1')).toHaveText('$42.00')
  await page.locator('#cell-B1').click()
  await expect(page.getByText('=A1*2')).toBeVisible()
  await page.screenshot({ path: info.outputPath('sheet.png') })
  expect(await page.getByRole('gridcell').count()).toBeLessThan(500)
  await page.locator('#cell-C1').click()
  await expect(page.getByText('No saved result for this revision.')).toBeVisible()
  await page.getByRole('button', { name: 'Go to cell' }).click()
  await page.getByLabel('Cell address').fill('E10000')
  await page.getByRole('button', { name: 'Go', exact: true }).click()
  await expect(page.locator('#cell-E10000')).toHaveText('10000')
  await expect(page.locator('textarea, [contenteditable], input:not(dialog input)')).toHaveCount(0)
  await page.goBack()
  await expect(page.getByText('[10-K]')).toBeVisible()
  expect(
    requests.filter(
      (url) => !/^(data:|https:\/\/appassets\.androidplatform\.net\/(assets|images)\/)/.test(url)
    )
  ).toEqual([])
  expect(errors).toEqual([])
})
test('narrow screen and landscape with system dark theme', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 320, height: 594 })
  await load(page)
  await page.getByText('Review earnings guidance').waitFor()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await page.getByRole('button', { name: 'Documents', exact: true }).click()
  await page.getByRole('searchbox').fill('earnings')
  await page.getByText('Earnings overview').click()
  await page.getByRole('button', { name: 'Larger text' }).click()
  await page.setViewportSize({ width: 770, height: 345 })
  await expect(page.getByRole('heading', { name: 'Revenue growth' })).toBeVisible()
  expect(await page.locator('main').evaluate((el) => el.scrollWidth <= el.clientWidth)).toBeTruthy()
})
