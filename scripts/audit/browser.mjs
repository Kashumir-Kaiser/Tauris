import { chromium } from 'playwright'
import { createRequire } from 'node:module'
import { mkdir, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

const require = createRequire(import.meta.url)
const tags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']
const hashed = /^\/assets\/[^/]+-[\w-]{8}\.(?:js|css|woff2?|svg)$/
const robots = (value = '') =>
  ['noindex', 'nofollow', 'noarchive'].every((rule) =>
    value
      .toLowerCase()
      .split(/[,\s]+/)
      .includes(rule)
  )

async function seed(page, origin) {
  async function call(action, args) {
    const response = await page.request.post(origin + '/api', {
      headers: { Origin: origin, 'X-Tauris': '1' },
      data: { action, args: { ...args, operation_id: crypto.randomUUID() } }
    })
    if (!response.ok()) throw Error(action + ' HTTP ' + response.status())
    const { result, error } = await response.json()
    if (error) throw Error(action + ' failed. ' + error)
    return result
  }
  const due_local = await page.evaluate(() => new Intl.DateTimeFormat('sv-SE').format(new Date()))
  const deadline = await call('create_deadline', { title: 'Review $NWND guidance', due_local, reminders: [] })
  await call('save_research_note', {
    deadline_id: deadline.id,
    title: 'Q3 outlook',
    body: 'Update the quarterly forecast.',
    tags: ['Research']
  })
  const draft = await call('create_document', { title: 'Quarterly analysis', project_id: 'personal' })
  const sheet = await call('create_sheet', {
    title: 'Forecast',
    project_id: 'personal',
    cells: { A1: { raw: '45' }, B1: { raw: '=A1*2' } }
  })
  return { draft, sheet }
}

// Use a fresh browser context, then an ordinary second navigation using the
// same cache. Keep both axe and Playwright request interception out of timings.
async function measure(page, origin, metrics) {
  const cdp = await page.context().newCDPSession(page)
  for (const phase of ['cold', 'warm']) {
    const res = await page.goto(origin + (phase === 'cold' ? '/' : '/?warm'))
    if (!res?.ok()) throw Error('Could not open Tauris')
    await page.getByRole('region', { name: "Today's agenda" }).waitFor()
    const stats = await page.evaluate(async () => {
      await document.fonts.ready
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      const resources = performance.getEntriesByType('resource')
      const assets = resources.filter((item) => new URL(item.name).pathname.startsWith('/assets/'))
      const [nav] = performance.getEntriesByType('navigation')
      return {
        readyMs: Math.round(performance.now()),
        assetTransferBytes: assets.reduce((sum, r) => sum + r.transferSize, 0),
        transferBytes: nav.transferSize + resources.reduce((sum, r) => sum + r.transferSize, 0)
      }
    })
    metrics[phase + 'TodayReadyMs'] = stats.readyMs
    metrics[phase + 'TodayTransferBytes'] = stats.transferBytes
    metrics[phase + 'AssetTransferBytes'] = stats.assetTransferBytes
    await cdp.send('HeapProfiler.collectGarbage')
    metrics[phase + 'TodayJsHeapBytes'] = (await cdp.send('Runtime.getHeapUsage')).usedSize
  }
  const fixture = await seed(page, origin)
  await page.goto(origin + '/?perf#sheet/' + fixture.sheet.id)
  await page.locator('[data-cell="B1"]').filter({ hasText: '90' }).waitFor()
  metrics.sheetReadyMs = await page.evaluate(() => Math.round(performance.now()))
  await cdp.send('HeapProfiler.collectGarbage')
  metrics.sheetJsHeapBytes = (await cdp.send('Runtime.getHeapUsage')).usedSize
  await cdp.detach()
  return fixture
}

async function scanPage(page, dir, name) {
  const report = await page.evaluate(async (included) => {
    await document.fonts.ready
    const result = await window.axe.run(document, {
      runOnly: { type: 'tag', values: included },
      resultTypes: ['violations', 'incomplete']
    })
    function summarize({ id, impact, help, helpUrl, nodes }) {
      return {
        id,
        impact,
        help,
        helpUrl,
        nodes: nodes.map(({ target, failureSummary }) => ({ target, failureSummary }))
      }
    }
    return {
      version: result.testEngine.version,
      viewport: [innerWidth, innerHeight],
      theme: document.documentElement.dataset.theme,
      passed: result.passes.length,
      violations: result.violations.map(summarize),
      manualReview: result.incomplete.map(summarize)
    }
  }, tags)
  const filename = name.toLowerCase().replaceAll(/[^a-z0-9]+/g, '-') + '.json'
  await writeFile(join(dir, filename), JSON.stringify(report, null, 2) + '\n')
  const issues = report.violations.map((v) => v.id + ' (' + v.nodes.length + ')')
  const blocked = report.violations.some((v) => ['critical', 'serious'].includes(v.impact))
  return {
    name: 'Accessibility · ' + name,
    status: blocked ? 'fail' : issues.length ? 'warn' : 'pass',
    detail: (issues.join(', ') || report.passed + ' rules passed') + ' · accessibility/' + filename
  }
}

function monitor(page, origin, check) {
  const errors = new Set(),
    cacheErrors = new Set(),
    remote = new Set(),
    seen = new Set()
  page.on('pageerror', (error) => errors.add(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') errors.add(message.text().slice(0, 250))
  })
  page.on('request', (request) => {
    const url = new URL(request.url())
    if (url.origin !== origin && !['blob:', 'data:'].includes(url.protocol)) remote.add(url.origin)
  })
  page.on('response', (response) => {
    const path = new URL(response.url()).pathname
    if (response.status() >= 400) errors.add(response.status() + ' ' + path)
    if (!response.ok()) return
    const headers = response.headers(),
      cache = headers['cache-control'] || ''
    if (['/', '/api', '/changes'].includes(path)) {
      seen.add(path)
      if (!cache.includes('no-store')) cacheErrors.add(path + ' must use no-store')
      if (path === '/' && !robots(headers['x-robots-tag'])) cacheErrors.add('Missing robots header')
    } else if (hashed.test(path)) {
      seen.add('assets')
      if (!cache.includes('private') || !cache.includes('immutable')) cacheErrors.add(path + ' cache policy')
    }
  })
  return () => {
    for (const key of ['/', '/api', '/changes', 'assets'])
      if (!seen.has(key)) cacheErrors.add('Missing response ' + key)
    check(
      'HTTP privacy and static cache',
      !cacheErrors.size,
      [...cacheErrors].slice(0, 5).join(', ') || 'Private assets and uncached app data'
    )
    check('Local requests only', !remote.size, [...remote].join(', ') || 'No external requests')
    check(
      'Browser errors',
      !errors.size,
      [...errors].slice(0, 5).join(', ') || 'No script, console or HTTP errors'
    )
  }
}

async function exercise(page, origin, dir, fixture, checks, check) {
  const button = (name) => page.getByRole('button', { name, exact: true })
  const nav = (name) => page.locator('.sidebar nav').getByRole('button', { name, exact: true }).click()
  const today = page.getByRole('region', { name: "Today's agenda" })
  const scan = async (name, ready) => {
    await ready.waitFor()
    checks.push(await scanPage(page, dir, name))
  }
  const escape = async () => {
    await page.keyboard.press('Escape')
    await page.getByRole('dialog').first().waitFor({ state: 'hidden' })
  }
  const scenario = async (name, run) => {
    try {
      await run()
    } catch (e) {
      check(name, false, e.message.slice(0, 500))
      // A failed dialog or route should not suppress the remaining screens.
      await page.goto(origin)
    }
  }

  await page.addInitScript({ path: require.resolve('axe-core/axe.min.js') })
  await page.goto(origin)
  await scenario('Dashboard and dialogs', async () => {
    await scan('Today', today)
    const meta = await page.evaluate(() => ({
      title: document.title,
      description: document.querySelector('meta[name=description]')?.content,
      robots: document.querySelector('meta[name=robots]')?.content
    }))
    const privateMetadata = !!(meta.title?.trim() && meta.description?.trim() && robots(meta.robots))
    check(
      'Private page metadata',
      privateMetadata,
      privateMetadata
        ? 'Title, description and robots directives present'
        : 'Check the title, description and noindex, nofollow, noarchive directives'
    )
    await page.keyboard.press('Control+k')
    await scan('Search', page.getByRole('dialog').getByRole('searchbox'))
    await escape()
    await page.keyboard.press('n')
    await scan('New deadline', page.getByLabel('Deadline title'))
    await escape()
    await button('New project').click()
    await scan('New project', page.getByLabel('Project name'))
    await escape()
  })
  await scenario('Calendar', async () => {
    await nav('Calendar')
    const event = page.locator('.event').filter({ hasText: 'Review $NWND guidance' }).first()
    await scan('Calendar month', event)
    for (const view of ['Week', 'Agenda']) {
      await button(view).click()
      await scan('Calendar ' + view, event)
    }
  })
  await scenario('Projects', async () => {
    await nav('Projects')
    const project = page.getByRole('button', { name: /^Open project Personal\b/ })
    await scan('Projects', project)
    await project.click()
    const views = page.getByRole('navigation', { name: 'Project views' })
    await scan('Project overview', views)
    await views.getByRole('button', { name: 'Workspace' }).click()
    await scan('Workspace', page.getByLabel('Search project items'))
    await views.getByRole('button', { name: 'Map', exact: true }).click()
    const card = button('Document · ' + fixture.draft.title)
    await scan('Map', card)
    await card.press('Enter')
    await scan('Map details', button('Close details'))
  })
  await scenario('Documents', async () => {
    await nav('Documents')
    await scan('Documents', page.locator('.doc-item').first())
    await nav('Archive')
    await scan('Archive', button('Trash'))
    await page.goto(origin + '/?audit#document/' + fixture.draft.id)
    const body = page.getByRole('textbox', { name: 'Document body' })
    await body.fill('Quarterly revenue grew by 8%.')
    await scan('Editor', body)
    await page.locator('.save-state').filter({ hasText: 'Saved' }).waitFor()
  })
  await scenario('Research', async () => {
    await nav('Research')
    await scan('Research', page.locator('.note').first())
    await button('Library').click()
    await scan('Source library', button('Paste transcript'))
    await button('Paste transcript').click()
    await page.getByLabel('Transcript title').fill('Quarterly results')
    await page
      .getByLabel('Transcript text')
      .fill('00:00:30 CFO: Sales grew 8%.\n00:02:51 CEO: Guidance is unchanged.')
    await button('Save transcript').click()
    await page.locator('.words').waitFor()
    await page.getByLabel('Quick note').fill('Compare $NWND with the filing.')
    await button('Add note').click()
    const ticker = page.locator('.notes article').getByRole('button', { name: '$NWND', exact: true })
    await scan('Transcript and notes', ticker)
    await ticker.click()
    await scan('Entity activity', page.getByRole('region', { name: 'Research activity' }))
    await button('All entities').click()
    await scan('Entities', page.getByLabel('Search entities'))
  })
  await scenario('Settings', async () => {
    await nav('Settings')
    await scan('Settings', button('View history'))
    await button('View history').click()
    await scan('Recovery history', button('Preview').first())
  })
  await scenario('Spreadsheets', async () => {
    await nav('Sheets')
    await scan('Sheets', page.getByText(fixture.sheet.title, { exact: true }).first())
    await page.goto(origin + '/?audit#sheet/' + fixture.sheet.id)
    const grid = page.getByRole('grid', { name: 'Spreadsheet' })
    await scan('Grid', page.locator('[data-cell="B1"]'))
    await page.locator('[data-cell="A1"]').click()
    await page.keyboard.press('ArrowRight')
    const current = () =>
      grid.evaluate(
        (node) => document.getElementById(node.getAttribute('aria-activedescendant'))?.dataset.cell
      )
    const moved = (await current()) === 'B1'
    await page.keyboard.press('Tab')
    const left = () => grid.evaluate((node) => !node.contains(document.activeElement))
    const forward = await left()
    await grid.focus()
    await page.keyboard.press('Shift+Tab')
    const backward = await left()
    const failures = [
      !moved && 'ArrowRight missed B1',
      !forward && 'Tab stayed in the grid',
      !backward && 'Shift+Tab stayed in the grid'
    ].filter(Boolean)
    check(
      'Sheet keyboard navigation',
      !failures.length,
      failures.join(', ') || 'Arrows select cells. Tab and Shift+Tab exit.'
    )
    await button('Find X').click()
    await scan('Goal seek', page.getByLabel('Target value'))
    await escape()
  })
  await page.setViewportSize({ width: 390, height: 844 })
  await page.emulateMedia({ colorScheme: 'dark' })
  await scenario('Narrow screens', async () => {
    await page.goto(origin + '/?narrow#sheet/' + fixture.sheet.id)
    const grid = page.getByRole('grid', { name: 'Spreadsheet' })
    await grid.evaluate((node) => (node.scrollTop = 5000))
    await page.locator('[data-cell="A170"]').waitFor()
    await scan('Dark mobile grid', grid)
    await page.goto(origin)
    await page.locator('html[data-theme=dark]').waitFor()
    await scan('Dark mobile Today', today)
    await button('Open navigation').click()
    await scan('Dark mobile navigation', button('Close navigation'))
    await page.keyboard.press('Escape')
    const returned = await button('Open navigation').evaluate((node) => document.activeElement === node)
    check(
      'Drawer focus return',
      returned,
      returned ? 'Escape restored toggle focus' : 'Focus lost after closing the drawer'
    )
  })
}

// Only the audit runner's disposable loopback workspace is valid here. These
// scenarios intentionally create synthetic records and exercise autosave.
export async function auditBrowser({ baseURL, executablePath, dir }) {
  const { origin, hostname, protocol } = new URL(baseURL)
  if (protocol !== 'http:' || hostname !== '127.0.0.1') throw Error('Expected the local audit server')
  await mkdir(dir, { recursive: true })
  const checks = [],
    metrics = {}
  const check = (name, ok, detail) => checks.push({ name, status: ok ? 'pass' : 'fail', detail })
  const browser = await chromium.launch({ executablePath })
  try {
    const page = await browser.newPage({
      viewport: { width: 1360, height: 840 },
      colorScheme: 'light',
      serviceWorkers: 'block'
    })
    page.setDefaultTimeout(15000)
    const finish = monitor(page, origin, check)
    const fixture = await measure(page, origin, metrics)
    check(
      'Warm asset cache',
      metrics.warmAssetTransferBytes < metrics.coldAssetTransferBytes,
      metrics.coldAssetTransferBytes + ' cold bytes, ' + metrics.warmAssetTransferBytes + ' warm bytes'
    )
    await exercise(page, origin, dir, fixture, checks, check)
    finish()
    return { checks, metrics }
  } finally {
    await browser.close()
  }
}
