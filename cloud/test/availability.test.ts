import { env } from 'cloudflare:workers'
import { SELF } from 'cloudflare:test'
import { expect, it } from 'vitest'
import desktop from '../src/desktop-tools.json'

function probe(token: string, body?: string) {
  return SELF.fetch('https://example.com/sync/catalog', {
    method: 'POST',
    headers: { Authorization: 'Bearer ' + token },
    body
  })
}

it('checks the migrated database and exact installed MCP catalog without forwarding calls', async () => {
  for (const secret of ['', env.OWNER_SECRET, 'unknown']) {
    expect((await probe(secret)).status).toBe(401)
  }
  expect((await SELF.fetch('https://example.com/sync/catalog')).status).toBe(405)
  const result = await probe(env.SYNC_SECRET)
  expect(result.status).toBe(200)
  expect(result.headers.get('Cache-Control')).toBe('no-store')
  expect(await result.json()).toEqual({ tools: [...desktop.map((t) => t.name), 'list_operations'] })
  expect((await probe(env.SYNC_SECRET, JSON.stringify({ method: 'tools/call' }))).status).toBe(400)
})
