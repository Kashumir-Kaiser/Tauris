import { test, expect } from '@playwright/test'

// Exercise the desktop-only controls without providing any real credentials.
// Rust on the Windows runner separately tests the actual client and adapter.
test('ChatGPT setup, pause, reconnect and disconnect keep credentials out of the webview', async ({
  page
}) => {
  const id = 'tunnel_0123456789abcdef0123456789abcdef'
  await page.addInitScript((detected) => {
    let tunnel_id: string | null = null
    let autostart = false
    let first = true
    const desktop = {
      transformCallback: () => 1,
      invoke: async (cmd: string, params: { action: string; args: Record<string, unknown> }) => {
        if (cmd !== 'request') return 1
        const { action, args } = params
        if (action === 'show_when_ready' || action === 'initial_target') return null
        if (action === 'native_status') return { chatgpt: true, autostart, notifications: true }
        if (action === 'phone_status') return { enabled: false, devices: [] }
        if (action.startsWith('chatgpt_')) {
          if (Object.keys(args).some((k) => /key|secret|password/i.test(k)))
            throw Error('Unexpected credential')
          if (action === 'chatgpt_connect') {
            if (first) {
              first = false
              return { cancelled: true }
            }
            if (args.tunnel_id !== detected) throw Error('Unexpected ID')
            tunnel_id = detected
            autostart = Boolean(args.autostart)
          }
          if (action === 'chatgpt_disconnect') tunnel_id = null
          return {
            tunnel_id,
            detected: args.detect ? detected : null,
            state: tunnel_id ? 'connected' : 'unconfigured'
          }
        }
        const response = await fetch('/api', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', 'X-Tauris': '1' },
          body: JSON.stringify(params)
        })
        const { result, error } = await response.json()
        if (error) throw Error(error)
        return result
      }
    }
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: desktop })
  }, id)
  await page.goto('/')
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  await button('Settings').click()
  await expect(page.locator('.connection')).toHaveCount(0)
  await page.locator('#local-access').click()
  const master = page.getByRole('switch', { name: 'Local MCP access' })
  const wasEnabled = await master.isChecked()
  if (!wasEnabled) await master.click()
  await button('Connect tunnel').click()
  await expect(page.locator('#tunnel-id')).toHaveValue(id)
  await expect(page.locator('input[type=password]')).toHaveCount(0)
  const enter = button('Enter key in Windows')
  await enter.click()
  await expect(enter).toBeEnabled()
  await enter.click()
  await expect(page.getByText(/Starts at Windows sign-in/)).toBeVisible()
  await button('Test connection').click()
  await button('Reconnect').click()
  await master.click()
  await expect(page.getByText(/Turn on local MCP access to resume/)).toBeVisible()
  await expect(button('Replace key')).toHaveCount(0)
  await master.click()
  await button('Disconnect').click()
  const dialog = page.getByRole('dialog', { name: 'Disconnect tunnel?' })
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await button('Disconnect').click()
  await dialog.getByRole('button', { name: 'Disconnect' }).click()
  await expect(button('Connect tunnel')).toBeVisible()
  await expect(master).toBeChecked()
  if (!wasEnabled) await master.click()
})
