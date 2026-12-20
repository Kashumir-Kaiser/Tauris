import { expect, test, type Page } from '@playwright/test'
import { call } from './api'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })

async function checkCompactTools(page: Page, kind: 'Document' | 'Sheet') {
  const controls = page.getByRole('group', { name: kind + ' tools' })
  const more = button(page, 'More tools')
  await expect(more).toBeInViewport({ ratio: 1 })
  await expect(button(page, 'Open navigation')).toBeInViewport({ ratio: 1 })
  await expect.poll(() => controls.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0)
  await more.focus()
  await page.keyboard.press('Enter')
  const menu = page.getByRole('group', { name: 'More tools' })
  await expect(menu).toBeInViewport({ ratio: 1 })
  await page.keyboard.press('End')
  await expect(button(page, 'Connections')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(more).toBeFocused()
  await expect(menu).toBeHidden()
  await button(page, 'Open navigation').click()
  await button(page, 'Close navigation').click()
}

test('compact draft tools preserve the selection and expose secondary panels', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 600 })
  await page.goto('/')
  const { id } = await call(page, 'create_deadline', {
    title: 'Draft ' + crypto.randomUUID(),
    due_local: '2029-12-04'
  })
  await page.goto('/?compact-draft#deadline/' + id)
  await checkCompactTools(page, 'Document')
  const body = page.getByRole('textbox', { name: 'Document body' })
  await body.fill('Evidence')
  await body.press('Control+a')
  await button(page, 'More tools').click()
  await button(page, 'Underline').click()
  await expect(body.locator('u')).toHaveText('Evidence')
  await button(page, 'More document actions').click()
  await button(page, 'Version history').click()
  await expect(page.getByRole('heading', { name: 'Version history' })).toBeVisible()
  await button(page, 'Close sidebar').click()
  await page.setViewportSize({ width: 1260, height: 700 })
  await expect(button(page, 'Open navigation')).toBeHidden()
  await expect(button(page, 'More tools')).toBeHidden()
  await expect(button(page, 'Underline')).toHaveAttribute('aria-pressed', 'true')
})

test('narrow spreadsheet tools expose range actions and linked documents', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 650 })
  await page.goto('/')
  const { id: deadline_id } = await call(page, 'create_deadline', {
    title: 'Sheet ' + crypto.randomUUID(),
    due_local: '2029-12-04'
  })
  const { id } = await call(page, 'create_sheet', {
    title: 'Inputs ' + crypto.randomUUID(),
    deadline_id,
    cells: { A1: { raw: '1' } }
  })
  await page.goto('/?compact-sheet#sheet/' + id)
  await checkCompactTools(page, 'Sheet')
  await button(page, 'More tools').click()
  await button(page, 'Sort').click()
  await expect(page.getByRole('dialog', { name: 'Sort selection' })).toBeVisible()
  await page.keyboard.press('Escape')
  await button(page, 'More sheet actions').click()
  await button(page, 'Open linked document').click()
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeVisible()
})
