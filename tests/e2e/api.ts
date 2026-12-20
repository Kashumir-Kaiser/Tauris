import { expect, type Page } from '@playwright/test'

export async function call(page: Page, action: string, args: Record<string, unknown>) {
  const response = await page.request.post('/api', {
    headers: { Origin: new URL(page.url()).origin, 'X-Tauris': '1' },
    data: { action, args: { ...args, operation_id: crypto.randomUUID() } }
  })
  expect(response.ok()).toBeTruthy()
  const data = await response.json()
  expect(data.error).toBeFalsy()
  return data.result
}
