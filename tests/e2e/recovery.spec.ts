import { test, expect } from '@playwright/test'
import { call } from './api'

test('recover a single formula from a verified point, keeping newer work', async ({ page }) => {
  await page.goto('/')
  const title = 'Estimate ' + crypto.randomUUID().slice(0, 8)
  const sheet = await call(page, 'create_sheet', { title, cells: { A1: { raw: '=7*11' } } })
  const point = await call(page, 'protect_now', {})
  await call(page, 'save_sheet', { ...sheet, cells: { A1: { raw: '2' } } })
  const later = await call(page, 'create_sheet', { title: title + ' later', cells: {} })
  await page.getByRole('button', { name: 'Settings', exact: true }).click()
  await page.getByRole('button', { name: 'View history', exact: true }).click()
  const panel = page.getByRole('region', { name: 'Recovery history' })
  await panel
    .getByText(new RegExp('#' + point.sequence + '$'))
    .locator('../..')
    .getByRole('button', { name: 'Preview' })
    .click()
  await expect(panel.getByText(/Verified/)).toBeVisible()
  await panel
    .getByText(title, { exact: true })
    .locator('../..')
    .getByRole('button', { name: 'Recover item' })
    .click()
  await page
    .getByRole('dialog', { name: 'Recover this item?' })
    .getByRole('button', { name: 'Recover item' })
    .click()
  await expect(panel.getByRole('status')).toContainText('Other items are unchanged.')
  expect((await call(page, 'get_sheet', { id: sheet.id })).cells.A1.raw).toBe('=7*11')
  expect((await call(page, 'get_sheet', { id: later.id })).title).toBe(title + ' later')
  await panel.getByRole('button', { name: 'ChatGPT activity' }).click()
  await expect(panel.getByPlaceholder('Filter by group ID')).toBeVisible()
})
