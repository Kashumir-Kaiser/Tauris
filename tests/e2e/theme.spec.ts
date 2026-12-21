import { test, expect, type Page } from '@playwright/test'
import { call } from './api'

// Let the browser resolve color-mix, relative colors and translucent backgrounds
// into sRGB before measuring the contrast of the actual rendered controls.
async function checkContrast(page: Page, screen: string) {
  const result = await page.evaluate(() => {
    const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!
    const colors = new Map<string, number[]>()
    function rgb(color: string) {
      if (!colors.has(color)) {
        ctx.clearRect(0, 0, 1, 1)
        ctx.fillStyle = color
        ctx.fillRect(0, 0, 1, 1)
        colors.set(color, Array.from(ctx.getImageData(0, 0, 1, 1).data))
      }
      return colors.get(color)!
    }
    const luminance = (color: number[]) => {
      const [r, g, b] = color
        .map((n) => n / 255)
        .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
      return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    const failures: string[] = []
    let checked = 0
    const backgrounds = new Map<Element, number[]>()
    function background(el: Element): number[] {
      if (!backgrounds.has(el)) {
        const top = rgb(getComputedStyle(el).backgroundColor)
        const alpha = top[3] / 255
        const below = alpha < 1 && el.parentElement ? background(el.parentElement) : top
        backgrounds.set(
          el,
          top.map((v, i) => v * alpha + below[i] * (1 - alpha))
        )
      }
      return backgrounds.get(el)!
    }
    for (const el of document.querySelectorAll('body *')) {
      if (!el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) || el.closest(':disabled'))
        continue
      const style = getComputedStyle(el)
      const bg = background(el)
      const measure = (color: string, min: number, role: string) => {
        const fg = rgb(color)
        const a = luminance(fg)
        const b = luminance(bg)
        const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
        checked++
        if (contrast < min)
          failures.push(
            [
              el.tagName,
              el.getAttribute('class'),
              role,
              el.textContent?.trim().slice(0, 18),
              contrast.toFixed(2),
              color,
              bg.slice(0, 3).join(',')
            ].join(' ')
          )
      }
      if (el.matches('svg')) measure(style.color, 3, 'icon')
      if (el.matches('input[placeholder], textarea[placeholder]'))
        measure(getComputedStyle(el, '::placeholder').color, 4.5, 'placeholder')
      if (
        el.matches('input, select, textarea') ||
        Array.from(el.childNodes).some((n) => n.nodeType === Node.TEXT_NODE && n.textContent?.trim())
      )
        measure(style.color, parseFloat(style.fontSize) >= 24 ? 3 : 4.5, 'text')
      if (el.matches('.event.project-tone')) measure(style.borderLeftColor, 3, 'event marker')
    }
    return { failures, checked }
  })
  expect(result.checked, screen).toBeGreaterThan(10)
  expect(result.failures, screen).toEqual([])
}

test('system appearance changes live, manual theme persists across reloads', async ({ page }) => {
  await page.goto('/')
  await page.locator('nav').getByRole('button', { name: 'Settings', exact: true }).click()
  await page.getByRole('button', { name: 'System', exact: true }).click()
  const root = page.locator('html')
  for (const colorScheme of ['dark', 'light'] as const) {
    await page.emulateMedia({ colorScheme })
    await expect(root).toHaveCSS('color-scheme', colorScheme)
    await expect(page.getByRole('button', { name: 'System', exact: true })).toHaveAttribute(
      'aria-pressed',
      'true'
    )
  }
  await page.getByRole('button', { name: 'Switch to dark mode' }).click()
  await expect(page.getByRole('button', { name: 'Dark', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true'
  )
  await expect(page.getByRole('button', { name: 'Switch to light mode' })).toBeEnabled()
  await page.reload()
  await expect(page.getByRole('region', { name: "Today's agenda" })).toBeVisible()
  await expect(root).toHaveCSS('color-scheme', 'dark')
  await page.getByRole('button', { name: 'Switch to light mode' }).click()
  await expect(root).toHaveCSS('color-scheme', 'light')
})

for (const theme of ['dark', 'light'] as const) {
  test(theme + ' theme keeps text, icons and project markers legible', async ({ page }) => {
    await page.goto('/')
    const title = 'Contrast ' + crypto.randomUUID().slice(0, 8)
    const today = await page.evaluate(() => new Intl.DateTimeFormat('sv-SE').format(new Date()))
    const project = 'Project ' + title
    await call(page, 'set_preferences', { theme })
    await call(page, 'save_project', { name: project, color: theme === 'dark' ? '#020403' : '#fffffc' })
    const { id } = await call(page, 'create_deadline', { title, project, due_local: today, reminders: [] })
    await call(page, 'save_research_note', {
      deadline_id: id,
      title,
      quote: 'The evidence is here.',
      tags: ['research']
    })
    await page.reload()
    const nav = (name: string) => page.locator('.sidebar nav').getByRole('button', { name, exact: true })
    await expect(page.locator('html')).toHaveCSS('color-scheme', theme)
    await expect(page.getByRole('heading', { name: 'Upcoming deadlines' })).toBeVisible()
    await checkContrast(page, 'Today')
    await page.getByRole('button', { name: 'New project' }).click()
    await expect(page.locator('dialog[open]')).toBeVisible()
    await checkContrast(page, 'project colors')
    await page.keyboard.press('Escape')
    await nav('Settings').click()
    await expect(page.locator('.themes')).toBeVisible()
    await checkContrast(page, 'settings')
    await nav('Projects').click()
    const openProject = page.getByRole('button', { name: 'Open project ' + project, exact: true })
    await expect(openProject).toBeVisible()
    await checkContrast(page, 'projects')
    await openProject.click()
    const tabs = page.getByRole('navigation', { name: 'Project views' })
    await expect(tabs).toBeVisible()
    await checkContrast(page, 'project overview')
    for (const view of ['Workspace', 'Library', 'Map', 'Issues']) {
      await tabs.getByRole('button', { name: view, exact: true }).click()
      if (view === 'Map') await expect(page.locator('canvas').first()).toBeVisible()
      await checkContrast(page, 'project ' + view)
    }
    await nav('Calendar').click()
    // Other cases can fill today's month cell and put this fixture behind “more”.
    await page.getByLabel('Filter by project').selectOption(project)
    const event = page.locator('.event').filter({ hasText: title }).first()
    await event.hover()
    await checkContrast(page, 'month')
    for (const name of ['Week', 'Agenda']) {
      await page.getByRole('button', { name, exact: true }).click()
      await expect(event).toBeVisible()
      await checkContrast(page, name)
    }
    await page.getByRole('button', { name: 'Work session', exact: true }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    await checkContrast(page, 'work session form')
    await page.keyboard.press('Escape')
    await page.getByTitle('New deadline (N)').click()
    await expect(page.getByLabel('Deadline title')).toBeVisible()
    await checkContrast(page, 'deadline form')
    await page.keyboard.press('Escape')
    await nav('Documents').click()
    await expect(page.locator('.doc-item').first()).toBeVisible()
    await checkContrast(page, 'documents')
    await nav('Sheets').click()
    const template = page.getByRole('button', { name: /Loan calculator Estimate/ })
    await expect(template).toBeVisible()
    await checkContrast(page, 'sheet library')
    await template.click()
    await expect(page.locator('[data-cell="B7"]')).toHaveText('$103.28')
    await checkContrast(page, 'spreadsheet')
    await page.getByRole('button', { name: 'Find X', exact: true }).click()
    await expect(page.getByLabel('Target value')).toBeVisible()
    await checkContrast(page, 'goal seek')
    await page.keyboard.press('Escape')
    await nav('Research').click()
    await expect(page.locator('.note').first()).toBeVisible()
    await checkContrast(page, 'research')
    await page.getByRole('button', { name: 'New note', exact: true }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    await checkContrast(page, 'research form')
    await page.keyboard.press('Escape')
    await page.goto('/?theme#deadline/' + id)
    await expect(page.getByRole('textbox', { name: 'Document body' })).toBeVisible()
    await checkContrast(page, 'editor')
    if (theme === 'dark') {
      await page.emulateMedia({ media: 'print' })
      await expect(page.locator('.draft .paper')).toHaveCSS('background-color', 'rgb(255, 255, 255)')
      await expect(page.locator('.draft .tiptap')).toHaveCSS('color', 'rgb(0, 0, 0)')
    }
  })
}

for (const theme of ['dark', 'light'] as const) {
  test(theme + ' research, automatic backlinks and recovery history stay readable', async ({ page }) => {
    await page.goto('/')
    await call(page, 'set_preferences', { theme })
    await page.reload()
    const button = (name: string) => page.getByRole('button', { name, exact: true })
    await button('Research').click()
    await button('Library').click()
    await button('Paste transcript').click()
    const symbol = 'TRUS' + crypto.randomUUID().slice(0, 6).toUpperCase()
    await page.getByLabel('Transcript title').fill('Investor call ' + symbol)
    await page.getByLabel('Transcript text').fill('00:01:52 CFO: Sales grew 8% at ' + symbol + '.')
    await button('Save transcript').click()
    await expect(page.locator('.words')).toContainText(symbol)
    await page.getByLabel('Quick note').fill('Reconcile $' + symbol + ' sales with the filing.')
    await button('Add note').click()
    const tagged = page.locator('.notes article').getByRole('button', { name: '$' + symbol, exact: true })
    await expect(tagged).toBeVisible()
    await checkContrast(page, 'reading and notebook')
    await tagged.click()
    await expect(page.getByRole('region', { name: 'Research activity' })).toBeVisible()
    await checkContrast(page, 'entity activity')
    await button('Settings').click()
    await button('View history').click()
    await expect(button('Preview').first()).toBeVisible()
    await checkContrast(page, 'recovery')
  })
}
