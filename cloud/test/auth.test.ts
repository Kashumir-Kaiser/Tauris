import { createExecutionContext, waitOnExecutionContext } from 'cloudflare:test'
import { env } from 'cloudflare:workers'
import { expect, it } from 'vitest'
import app from '../src/index'

const bindings = env
const origin = 'https://tauris.example'
const resource = origin + '/mcp'
const redirect = 'https://chatgpt.com/connector_platform_oauth_redirect'
const verifier = 'x'.repeat(64)

async function send(path: string, init?: RequestInit<IncomingRequestCfProperties>, config = bindings) {
  const ctx = createExecutionContext()
  const result = await app.fetch(
    new Request<unknown, IncomingRequestCfProperties>(origin + path, init),
    config,
    ctx
  )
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
  const cookie = page.headers.get('Set-Cookie')?.split(';')[0]
  if (!handle || !cookie) throw new Error('Missing consent binding')
  const submit = (secret = bindings.OWNER_SECRET, decision = 'allow', source = origin, binding = cookie) =>
    send('/authorize', {
      method: 'POST',
      headers: { Origin: source, Cookie: binding },
      body: new URLSearchParams({ decision, secret, handle })
    })
  return { client_id, submit, params }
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

it('honors a launcher code once and rejects expired and wrong codes', async () => {
  const code = 'tc-0123456789abcdef01234567'
  const { createHmac } = await import('node:crypto')
  const verifier = createHmac('sha256', bindings.OWNER_SECRET).update(code).digest('base64')
  const issue = async (seconds: number) =>
    bindings.DB.prepare('INSERT OR REPLACE INTO pairing VALUES(1,?,unixepoch()+?)')
      .bind(verifier, seconds)
      .run()
  const first = await start()
  await issue(-1)
  expect((await first.submit(code)).status).toBe(403)
  await issue(1200)
  expect((await first.submit(code.slice(0, -1) + '8')).status).toBe(403)
  expect((await first.submit(code)).status).toBe(303)
  expect((await (await start()).submit(code)).status).toBe(403)
})
