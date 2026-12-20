import { expect, test } from '@playwright/test'
import { call } from './api'

test('a scheduled reminder reaches the open tab and clears the queue', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('heading', { name: 'Today', exact: true })).toBeVisible()
  const title = 'Reminder ' + crypto.randomUUID().slice(0, 8)
  const deadline = await call(page, 'create_deadline', {
    title,
    due_local: '2099-10-12T12:00',
    timezone: 'UTC',
    reminders: [{ at: new Date(Date.now() + 3000).toISOString() }]
  })
  const pending = () => call(page, 'list_reminders', { deadline_id: deadline.id })
  expect(await pending()).toHaveLength(1)
  await expect(page.locator('.toast')).toContainText(title, { timeout: 12000 })
  await expect.poll(pending).toHaveLength(0)
})
