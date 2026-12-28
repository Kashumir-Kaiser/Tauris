import { test, expect } from '@playwright/test'
import type { Settings } from '../../src/api'

// Playwright runs against a private, disposable Tauris workspace.
test('preferences persist and restoring a snapshot always disables assistant access', async ({ page }) => {
  await page.goto('/')
  const settings = page.locator('nav').getByRole('button', { name: 'Settings', exact: true })
  await settings.click()
  const local = page.locator('#local-access')
  await local.click()
  const mcp = page.getByRole('switch', { name: 'Local MCP access' })
  const dark = page.getByRole('button', { name: 'Dark', exact: true })
  const light = page.getByRole('button', { name: 'Light', exact: true })
  await dark.click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  if (!(await mcp.isChecked())) await mcp.click()
  await expect(mcp).toBeChecked()
  await page.reload()
  await settings.click()
  await local.click()
  await expect(mcp).toBeChecked()
  await expect(dark).toHaveAttribute('aria-pressed', 'true')

  await page.getByRole('button', { name: 'Back up now' }).click()
  await expect(page.getByText(/^Saved to /)).toBeVisible()
  await light.click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await page.locator('summary').filter({ hasText: 'Restore points' }).click()
  const latest = page.getByRole('button', { name: 'Restore', exact: true }).first()
  const dialog = page.getByRole('dialog', { name: 'Restore this workspace?' })
  await latest.click()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toBeHidden()
  await expect(mcp).toBeChecked()
  await latest.click()
  await Promise.all([
    page.waitForEvent('load'),
    dialog.getByRole('button', { name: 'Restore backup' }).click()
  ])
  await settings.click()
  await local.click()
  await expect(mcp).not.toBeChecked()
  await expect(dark).toHaveAttribute('aria-pressed', 'true')
  await page.locator('summary').filter({ hasText: 'Restore points' }).click()
  await expect(page.getByText(/· Before restore/).first()).toBeVisible()
  await light.click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
})

test('cloud sync distinguishes local pause from remote access and reports the last good sync', async ({
  page
}) => {
  let cloud: Settings['cloud_status'] = {
    configured: false,
    tools: false,
    enabled: false,
    last_sync: null,
    error: null
  }
  const changes: boolean[] = []
  await page.route('**/api', async (route) => {
    const { action, args } = route.request().postDataJSON()
    if (action === 'set_preferences') {
      expect(args).not.toHaveProperty('assistant')
      changes.push(args.cloud_sync)
      cloud = { ...cloud, enabled: args.cloud_sync }
      return route.fulfill({ json: { result: true } })
    }
    if (action !== 'get_settings') return route.continue()
    const response = await route.fetch()
    const data = await response.json()
    data.result.cloud_status = cloud
    data.result.assistant = false
    await route.fulfill({ response, json: data })
  })
  await page.goto('/')
  const settings = page.locator('nav').getByRole('button', { name: 'Settings', exact: true })
  await settings.click()
  const region = page.getByRole('region', { name: 'Tauris Cloud' })
  await expect(region.getByText(/Files stay on this computer/)).toBeVisible()
  await expect(region.getByText('Setup Tauris Cloud.cmd', { exact: true })).toBeVisible()
  await expect(region.getByText(/HTTPS URL/)).toContainText('OAuth')
  await expect(region.getByText(/disconnect and reconnect/)).toBeVisible()
  await expect(region.getByText('Click Allow access, then Refresh')).toBeVisible()
  await expect(region.locator('input')).toHaveCount(0)
  await expect(page.getByRole('switch', { name: 'Local MCP access' })).toBeHidden()
  await expect(region.getByRole('switch')).toHaveCount(0)
  await region.locator('summary').filter({ hasText: 'What syncs' }).click()
  await expect(region.getByText('Queued requests include proposed text')).toBeVisible()
  await expect(region.getByText('can pass through Cloudflare to ChatGPT')).toContainText('entity names')

  cloud = { ...cloud, configured: true }
  await page.reload()
  await settings.click()
  await expect(region.getByText('Your pairing still uses the original seven tools')).toBeVisible()
  await expect(region.getByText('Setup Tauris Cloud.cmd', { exact: true })).toBeVisible()
  cloud = { ...cloud, tools: true }
  await region.getByRole('button', { name: 'Refresh sync status' }).click()
  await expect(region.getByText('Your pairing still uses the original seven tools')).toHaveCount(0)
  const sync = region.getByRole('switch', { name: 'Cloudflare sync' })
  await expect(sync).not.toBeChecked()
  await expect(region.getByRole('status')).toHaveText('Paused on this computer')
  await expect(region.getByText(/ChatGPT can still read synced deadlines/)).toBeVisible()
  cloud = { ...cloud, last_sync: 1700000000 }
  await sync.click()
  await expect(sync).toBeChecked()
  await expect(region.getByRole('status')).toHaveText('Enabled')
  await expect(region.getByText(/^Last sync/)).toContainText('2023')
  cloud = { ...cloud, error: 'Could not reach the Worker.' }
  await region.getByRole('button', { name: 'Refresh sync status' }).click()
  await expect(region.getByRole('status')).toHaveText('Sync failed')
  await expect(region.getByRole('alert')).toHaveText(cloud.error!)
  await expect(region.getByText(/^Last sync/)).toContainText('2023')
  await sync.click()
  await expect(sync).not.toBeChecked()
  await expect(region.getByRole('status')).toHaveText('Paused on this computer')
  expect(changes).toEqual([true, false])
})
