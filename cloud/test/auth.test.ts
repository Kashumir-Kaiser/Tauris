import { createExecutionContext, waitOnExecutionContext } from 'cloudflare:test'
import { env } from 'cloudflare:workers'
import { beforeEach, expect, it } from 'vitest'
import app from '../src/index'

const bindings = env
const origin = 'https://tauris.example'
const resource = origin + '/mcp'
const redirect = 'https://chatgpt.com/connector_platform_oauth_redirect'
const verifier = 'x'.repeat(64)

// Miniflare shares the edge rate limiter across tests. Model separate visitors
// without changing the actual per-IP limit or resetting it between retries.
let visitor = 0
beforeEach(() => {
  visitor++
})

async function send(path: string, init?: RequestInit<IncomingRequestCfProperties>, config = bindings) {
  const ctx = createExecutionContext()
  const request = new Request<unknown, IncomingRequestCfProperties>(origin + path, init)
  request.headers.set('CF-Connecting-IP', '192.0.2.' + visitor)
  const result = await app.fetch(request, config, ctx)
  await waitOnExecutionContext(ctx)
  return result
}

function register(uris = [redirect]) {
  return send('/register', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      client_name: '<script>invalid()</script>',
      redirect_uris: uris,
      grant_types: ['authorization_code', 'refresh_token'],
      response_types: ['code'],
      token_endpoint_auth_method: 'none'
    })
  })
}

async function start() {
  const registration = await register()
  expect(registration.status).toBe(201)
  const { client_id } = await registration.json<{ client_id: string }>()
  const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier))
  const params = new URLSearchParams({
    client_id,
    redirect_uri: redirect,
    response_type: 'code',
    state: 'test-state',
    resource,
    scope: 'tauris offline_access',
    code_challenge_method: 'S256',
    code_challenge: btoa(String.fromCharCode(...new Uint8Array(hash)))
      .replace(/\+/g, '-')
      .replace(/\//g, '_')
      .replace(/=/g, '')
  })
  const path = '/authorize?' + params
  const page = await send(path)
  expect(page.status).toBe(200)
  expect(page.headers.get('Cache-Control')).toContain('no-store')
  const html = await page.text()
  expect(html).not.toContain('<script>')
  const handle = html.match(/name="handle" value="([^"]+)"/)?.[1]
  const permission = html.match(/name="permission" value="([^"]+)"/)?.[1]
  if (!permission) throw new Error('Missing workspace consent')
  const cookie = page.headers.get('Set-Cookie')?.split(';')[0]
  if (!handle || !cookie) throw new Error('Missing consent binding')
  const submit = (
    secret = bindings.OWNER_SECRET,
    decision = 'allow',
    source = origin,
    binding = cookie,
    level = '2',
    signature = permission
  ) =>
    send('/authorize?tools=' + level, {
      method: 'POST',
      headers: { Origin: source, Cookie: binding },
      body: new URLSearchParams({ decision, secret, handle, permission: signature })
    })
  return { client_id, submit, params, html }
}

function exchange(params: Record<string, string>, config = bindings) {
  return send('/token', { method: 'POST', body: new URLSearchParams({ resource, ...params }) }, config)
}

function mcp(token: string, config = bindings) {
  return send(
    '/mcp',
    {
      method: 'POST',
      headers: {
        Authorization: 'Bearer ' + token,
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream'
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-11-25',
          capabilities: {},
          clientInfo: { name: 'test', version: '1.0.0' }
        }
      })
    },
    config
  )
}

it('advertises MCP discovery and rejects raw secrets as OAuth tokens', async () => {
  const challenge = await send('/mcp')
  expect(challenge.status).toBe(401)
  expect(challenge.headers.get('WWW-Authenticate')).toContain('/.well-known/oauth-protected-resource/mcp')
  expect(await (await send('/.well-known/oauth-protected-resource/mcp')).json()).toMatchObject({
    resource,
    authorization_servers: [origin],
    scopes_supported: ['tauris']
  })
  expect(await (await send('/.well-known/oauth-authorization-server')).json()).toMatchObject({
    issuer: origin,
    registration_endpoint: origin + '/register',
    authorization_response_iss_parameter_supported: true,
    code_challenge_methods_supported: ['S256']
  })
  for (const key of [bindings.OWNER_SECRET, bindings.SYNC_SECRET]) expect((await mcp(key)).status).toBe(401)
  for (const key of ['', 'short', bindings.SYNC_SECRET]) {
    expect((await send('/mcp', {}, { ...bindings, OWNER_SECRET: key })).status).toBe(503)
  }
})

it('refuses untrusted callbacks, unexpected scopes, foreign resources and missing PKCE', async () => {
  for (const callback of ['https://chatgpt.com.evil.invalid/connector/oauth/123', redirect + '?next=evil']) {
    expect((await register([redirect, callback])).status).toBe(400)
  }
  expect((await register(['https://chatgpt.com/connector/oauth/abc_123-x'])).status).toBe(201)
  const { params } = await start()
  for (const [name, value] of Object.entries({
    resource: origin + '/sync',
    scope: 'tauris admin',
    code_challenge: '',
    code_challenge_method: 'plain'
  })) {
    const invalid = new URLSearchParams(params)
    invalid.set(name, value)
    expect((await send('/authorize?' + invalid)).status).toBe(400)
  }
})

it('requires the owner secret, a bound browser and explicit same-origin consent', async () => {
  const { submit } = await start()
  expect((await submit(bindings.SYNC_SECRET)).status).toBe(403)
  expect((await submit(undefined, 'allow', 'https://evil.invalid')).status).toBe(403)
  expect((await submit(undefined, 'allow', origin, '')).status).toBe(400)
  const denied = await submit('', 'deny')
  expect(denied.headers.get('Location')).toContain('error=access_denied')
  expect((await submit()).status).toBe(400)
})

it('grants scoped access using PKCE, refreshes and invalidates on owner rotation', async () => {
  const { client_id, submit } = await start()
  const allowed = await submit()
  expect(allowed.status).toBe(303)
  const callback = new URL(allowed.headers.get('Location')!)
  expect(callback.origin + callback.pathname).toBe(redirect)
  expect(callback.searchParams.get('state')).toBe('test-state')
  expect(callback.searchParams.get('iss')).toBe(origin)
  const grant = {
    grant_type: 'authorization_code',
    code: callback.searchParams.get('code')!,
    redirect_uri: redirect,
    client_id,
    code_verifier: verifier
  }
  expect((await exchange({ ...grant, code_verifier: 'y'.repeat(64) })).status).toBe(400)
  const tokens = await exchange(grant)
  expect(tokens.status).toBe(200)
  type Tokens = { access_token: string; refresh_token: string }
  const first = await tokens.json<Tokens>()
  expect(await (await mcp(first.access_token)).json()).toMatchObject({
    result: { serverInfo: { name: 'tauris-cloud' } }
  })
  expect(
    (await send('/sync', { method: 'POST', headers: { Authorization: 'Bearer ' + first.access_token } }))
      .status
  ).toBe(401)
  const refresh = { client_id, grant_type: 'refresh_token', refresh_token: first.refresh_token }
  const renewed = await (await exchange(refresh)).json<Tokens>()
  expect((await mcp(renewed.access_token)).status).toBe(200)
  const rotated = { ...bindings, OWNER_SECRET: crypto.randomUUID() }
  expect((await mcp(renewed.access_token, rotated)).status).toBe(401)
  expect((await exchange({ ...refresh, refresh_token: renewed.refresh_token }, rotated)).status).toBe(400)
})

const code = 'tc-0123456789abcdef01234567'
async function issue(seconds = 1200) {
  const { createHmac } = await import('node:crypto')
  const verifier = createHmac('sha256', bindings.OWNER_SECRET).update(code).digest('base64')
  await bindings.DB.prepare('INSERT OR REPLACE INTO pairing VALUES(1,?,unixepoch()+?)')
    .bind(verifier, seconds)
    .run()
}

it('explains recovery and accepts a corrected code on the same form exactly once', async () => {
  const first = await start()
  expect(first.html).toContain('Setup Tauris Cloud.cmd')
  expect(first.html).toContain('Get Tauris Code.cmd')
  expect(first.html).toContain('10 minutes')
  expect(first.html).not.toContain(bindings.OWNER_SECRET)
  await issue(-1)
  expect((await first.submit(code)).status).toBe(403)
  await issue()
  const wrong = await first.submit(code.slice(0, -1) + '8')
  expect(wrong.status).toBe(403)
  expect(await wrong.text()).toContain('Get Tauris Code.cmd')
  expect((await first.submit(code)).status).toBe(303)
  expect((await (await start()).submit(code)).status).toBe(403)
})

it('does not consume a fresh code on a stale form or in the wrong browser', async () => {
  const stale = await start()
  await stale.submit('', 'deny')
  await issue()
  const expired = await stale.submit(code)
  expect(expired.status).toBe(400)
  expect(await expired.text()).toContain('Reconnect from ChatGPT')
  const fresh = await start()
  expect((await fresh.submit(code, 'allow', origin, '')).status).toBe(400)
  expect((await fresh.submit(code)).status).toBe(303)
})

it('allows only one of two concurrent approvals using the same setup code', async () => {
  await issue()
  const forms = await Promise.all([start(), start()])
  const results = await Promise.all(forms.map((form) => form.submit(code)))
  expect(results.map((response) => response.status).sort()).toEqual([303, 403])
})

it('binds the expanded owner consent to the displayed form, preserving all three grants through refresh', async () => {
  const previous = await start()
  const latest = await start()
  const mismatch = previous.html.match(/name="permission" value="([^"]+)"/)?.[1]
  expect(latest.html).toContain('/authorize?tools=2')
  expect(latest.html).toContain('delete sheets')
  expect(latest.html).toContain('require confirmation in Tauris')
  expect(latest.html).toContain('File transfers')
  expect((await latest.submit(undefined, 'allow', origin, undefined, '2', '')).status).toBe(400)
  expect((await latest.submit(undefined, 'allow', origin, undefined, '2', mismatch)).status).toBe(400)
  for (const [level, count] of [
    ['0', 7],
    ['1', 43],
    ['2', 102]
  ] as const) {
    const { client_id, submit } = level === '2' ? latest : level === '1' ? previous : await start()
    const allowed = await submit(undefined, 'allow', origin, undefined, level)
    expect(allowed.status).toBe(303)
    const callback = new URL(allowed.headers.get('Location')!)
    const token = await exchange({
      client_id,
      grant_type: 'authorization_code',
      code: callback.searchParams.get('code')!,
      redirect_uri: redirect,
      code_verifier: verifier
    })
    expect(token.status).toBe(200)
    const first = await token.json<{ access_token: string; refresh_token: string }>()
    const renewed = await exchange({
      client_id,
      grant_type: 'refresh_token',
      refresh_token: first.refresh_token
    })
    expect(renewed.status).toBe(200)
    const second = await renewed.json<{ access_token: string }>()
    for (const { access_token } of [first, second]) {
      const response = await send('/mcp', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Accept: 'application/json, text/event-stream',
          Authorization: 'Bearer ' + access_token
        },
        body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} })
      })
      expect(response.status).toBe(200)
      const names = (await response.json<{ result: { tools: { name: string }[] } }>()).result.tools.map(
        (t) => t.name
      )
      expect(names).toHaveLength(count)
      expect(names.includes('bulk_create_entities')).toBe(level !== '0')
      expect(names.includes('add_project_item')).toBe(level === '2')
      expect(names.includes('delete_sheet')).toBe(level === '2')
    }
  }
})
