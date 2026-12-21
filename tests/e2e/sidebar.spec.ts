import { expect, test, type Page } from '@playwright/test'
import { call } from './api'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const shell = (page: Page) => page.locator('.sidebar')

async function fits(page: Page) {
  await expect
    .poll(() =>
      shell(page).evaluate((node) => {
        const box = node.getBoundingClientRect()
        const reachable = [...node.querySelectorAll('button')]
          .filter((btn) => btn.offsetWidth)
          .every((btn) => {
            const rect = btn.getBoundingClientRect()
            return (
              rect.top >= box.top &&
              rect.bottom <= box.bottom &&
              rect.left >= box.left &&
              rect.right <= box.right
            )
          })
        return reachable && node.scrollHeight === node.clientHeight && node.scrollWidth === node.clientWidth
      })
    )
    .toBe(true)
  await expect(shell(page).getByRole('button', { name: 'Settings' })).toBeInViewport({ ratio: 1 })
}

test('project shortcuts fit around fixed controls with long names and an active ChatGPT focus', async ({
  page
}) => {
  // Avoid filling the shared test workspace with a hundred synthetic projects.
  await page.route('**/api', async (route) => {
    if (route.request().postDataJSON().action !== 'get_bootstrap') return route.continue()
    const response = await route.fetch()
    const data = await response.json()
    data.result.projects = Array.from({ length: 100 }, (_, i) => ({
      id: String(i),
      color: '#285942',
      name: i + ' – ' + 'Finance '.repeat(10)
    }))
    data.result.focus = { kind: 'project', id: '0', title: 'Compare the budget with last year’s report' }
    await route.fulfill({ response, json: data })
  })
  await page.goto('/')
  await expect(shell(page).locator('.chat-focus')).toBeVisible()
  for (const mode of ['Minimize sidebar', 'Expand sidebar']) {
    for (const [width, height] of [
      [851, 520],
      [851, 559],
      [851, 560],
      [1060, 640],
      [1280, 720],
      [1366, 768],
      [1920, 1080],
      [912, 460],
      [912, 459],
      [912, 440],
      [912, 400],
      [912, 399],
      [900, 361],
      [900, 360],
      [900, 359],
      [900, 340],
      [900, 320]
    ]) {
      await page.setViewportSize({ width, height })
      await fits(page)
      if (height >= 520) await expect(button(page, 'All projects')).toBeInViewport()
    }
    await button(page, mode).click()
  }
})

test('the icon rail persists, the narrow drawer is temporary and keyboard focus returns', async ({
  page
}) => {
  await page.goto('/')
  await button(page, 'Minimize sidebar').click()
  await expect(shell(page)).toHaveCSS('width', '48px')
  await page.reload()
  await expect(button(page, 'Expand sidebar')).toHaveAttribute('aria-expanded', 'false')
  await expect(shell(page)).toHaveCSS('width', '48px')
  await button(page, 'Calendar').hover()
  await expect(button(page, 'Calendar')).toHaveAttribute('data-tip', 'Calendar')
  await page.setViewportSize({ width: 850, height: 520 })
  await expect(shell(page)).toBeHidden()
  await button(page, 'Open navigation').click()
  await expect(button(page, 'Close navigation')).toBeFocused()
  await fits(page)
  await page.keyboard.press('Shift+Tab')
  await expect(button(page, 'Settings')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(button(page, 'Open navigation')).toBeFocused()
  await page.setViewportSize({ width: 851, height: 520 })
  await expect(shell(page)).toHaveCSS('width', '48px')
  await page.keyboard.press('Control+Backslash')
  await expect(shell(page)).toHaveCSS('width', '200px')
})

test('toggling the sidebar preserves a draft selection and a pending sheet edit', async ({ page }) => {
  await page.goto('/')
  const doc = await call(page, 'create_document', { title: 'Draft ' + crypto.randomUUID() })
  const sheet = await call(page, 'create_sheet', { title: 'Sheet ' + crypto.randomUUID() })
  await page.goto('/?draft#document/' + doc.id)
  const draft = page.getByRole('textbox', { name: 'Document body' })
  await draft.fill('Pending edit')
  await page.keyboard.press('Control+a')
  await button(page, 'Minimize sidebar').click()
  await expect(draft).toHaveText('Pending edit')
  await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe('Pending edit')
  await button(page, 'Focus mode').click()
  await expect(shell(page)).toBeHidden()
  await page.keyboard.press('Escape')
  await expect(shell(page)).toHaveCSS('width', '48px')
  await expect(page.locator('.save-state')).toContainText('Saved')
  await page.goto('/?sheet#sheet/' + sheet.id)
  await page.locator('[data-cell="C5"]').click()
  const bar = page.getByLabel('Formula bar')
  await bar.fill('=9*8')
  await button(page, 'Expand sidebar').click()
  await expect(bar).toHaveValue('=9*8')
  await expect(page.getByLabel('Cell address')).toHaveValue('C5')
  await bar.press('Enter')
  await expect(page.locator('[data-cell="C5"]')).toHaveText('72')
})

test('search opens standalone work with the keyboard and direct links skip Today', async ({ page }) => {
  await page.goto('/')
  const title = 'Cashflow ' + crypto.randomUUID().slice(0, 8)
  const sheet = await call(page, 'create_sheet', { title })
  await page.keyboard.press('Control+k')
  const search = page.getByRole('searchbox')
  await expect(page.getByRole('dialog').getByText(title)).toBeVisible()
  await search.fill(title)
  await expect(page.locator('.result')).toHaveCount(1)
  await search.press('ArrowDown')
  await expect(page.locator('.result')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByLabel('Sheet name')).toHaveValue(title)
  const requests: { action: string; args: Record<string, unknown> }[] = []
  page.on('request', (r) => {
    if (r.url().endsWith('/api')) requests.push(r.postDataJSON())
  })
  await page.goto('/?direct#sheet/' + sheet.id)
  await expect(page.getByLabel('Sheet name')).toHaveValue(title)
  expect(requests.find((r) => r.action === 'get_bootstrap')?.args.today).toBeUndefined()
  expect(requests.some((r) => r.action === 'get_today')).toBe(false)
})
