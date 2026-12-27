import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHmac, randomUUID } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import {
  chooseAccount,
  initialState,
  makeApi,
  provision,
  publish,
  signIn,
  waitForWorker
} from './setup-cloud.mjs'

const account = 'a'.repeat(32)
const kv = 'c'.repeat(32)
const database = randomUUID()
const ok = (result) => Response.json({ success: true, result })
const missing = () => Response.json({ success: false, errors: [{ code: 10007 }] }, { status: 404 })

test('browser sign-in only when needed, account selection pins the original membership', async () => {
  let signedIn = false
  const accounts = [
    { name: 'Personal', id: account },
    { name: 'Other', id: 'b'.repeat(32) }
  ]
  const run = (argv, options) => {
    if (argv[1] === 'create') {
      assert.equal(argv[2], 'tauris-cloud')
      assert.ok(argv.includes('d1:write'))
      assert.equal(signedIn, false)
      signedIn = true
      return
    }
    assert.deepEqual(argv, ['auth', 'token', '--json'])
    assert.ok(options.capture)
    if (!signedIn) throw new Error('logged out')
    return JSON.stringify({ type: 'oauth', token: 'fixture' })
  }
  const request = async (url, opts) => {
    assert.equal(url, 'https://api.cloudflare.com/client/v4/accounts?per_page=50&page=1')
    assert.equal(opts.headers.Authorization, 'Bearer fixture')
    return ok(accounts)
  }
  for (let i = 0; i < 2; i++) assert.deepEqual((await signIn(run, request)).accounts, accounts)
  assert.equal(await chooseAccount(accounts, undefined, async () => '1'), account)
  assert.equal(await chooseAccount(accounts.reverse(), account), account)
  await assert.rejects(chooseAccount(accounts, kv), /unavailable/)
  assert.equal(await chooseAccount([{ id: account }]), account)
})

function fixture() {
  const state = initialState(account)
  const data = {
    saved: structuredClone(state),
    db: [],
    kv: [],
    domain: null,
    worker: null,
    calls: [],
    writes: 0
  }
  const request = async (url, opts) => {
    assert.equal(opts.redirect, 'error')
    assert.equal(opts.headers.Authorization, 'Bearer mock')
    assert.ok(url.startsWith('https://api.cloudflare.com/client/v4/accounts/' + account + '/'))
    const path = new URL(url).pathname.split(account)[1]
    const body = opts.body && JSON.parse(opts.body)
    if (path === '/workers/scripts/' + state.name + '/settings')
      return data.worker ? ok(data.worker) : missing()
    if (path === '/workers/subdomain') {
      if (opts.method === 'PUT') {
        assert.equal(data.domain, null)
        data.domain = body
      }
      return data.domain ? ok(data.domain) : missing()
    }
    if (path === '/d1/database' || path === '/storage/kv/namespaces') {
      const d1 = path === '/d1/database'
      const list = d1 ? data.db : data.kv
      if (opts.method === 'POST') {
        data.writes++
        list.push({ ...body, ...(d1 ? { uuid: database } : { id: kv }) })
        if (data.interrupt === path) throw Error('lost response')
        return ok(list[0])
      }
      return ok(list)
    }
    assert.equal(path, '/d1/database/' + database + '/query')
    assert.equal(opts.method, 'POST')
    assert.match(body.sql, /unixepoch\(\)\+1200/)
    data.verifier = body.params[0]
    return ok([{ success: true }])
  }
  const hooks = {
    api: makeApi(account, 'mock', request),
    save: (s) => {
      data.saved = structuredClone(s)
    },
    ready: async (origin) => {
      data.ready = origin
    },
    pair: async (details) => {
      assert.equal(data.ready, details.url)
      assert.equal(details.token, state.token)
      data.paired = details.url
    },
    publish: (config, secrets) => {
      assert.equal(config.account_id, account)
      assert.equal(config.d1_databases[0].database_id, database)
      assert.equal(config.kv_namespaces[0].id, kv)
      assert.equal(config.name, state.name)
      assert.ok(!JSON.stringify(config).includes(state.owner))
      assert.ok(!JSON.stringify(config).includes(state.token))
      data.calls.push(secrets)
      data.worker = {
        bindings: [
          { name: 'TAURIS_INSTALLATION', text: config.name },
          { name: 'DB', id: database },
          { name: 'OAUTH_KV', namespace_id: kv }
        ]
      }
    }
  }
  return { data, hooks, state }
}

test('fresh setup provisions once and reuses the encrypted state without rotating secrets', async () => {
  const { data, hooks, state } = fixture()
  const first = await provision(state, hooks)
  assert.equal(first.url, data.paired + '/mcp')
  assert.equal(data.paired, 'https://' + state.name + '.' + state.name + '-apps.workers.dev')
  assert.equal(data.verifier, createHmac('sha256', state.owner).update(first.code).digest('base64'))
  assert.match(first.code, /^tc-[a-f0-9]{24}$/)
  const second = await provision(data.saved, hooks)
  assert.equal(first.url, second.url)
  assert.notEqual(first.code, second.code)
  assert.equal(data.writes, 2)
  assert.deepEqual(data.calls, [{ SYNC_SECRET: state.token, OWNER_SECRET: state.owner }, null])
})

test('resumes after a lost create response or interrupted deployment', async () => {
  for (const endpoint of ['/d1/database', '/storage/kv/namespaces']) {
    const { data, hooks, state } = fixture()
    data.domain = { subdomain: 'existing' }
    data.interrupt = endpoint
    await assert.rejects(provision(state, hooks), /lost response/)
    data.interrupt = null
    await assert.rejects(
      provision(data.saved, {
        ...hooks,
        ready: async () => {
          throw Error('DNS')
        }
      }),
      /DNS/
    )
    assert.equal(data.paired, undefined)
    await provision(data.saved, hooks)
    assert.equal(data.writes, 2)
    assert.equal(data.domain.subdomain, 'existing')
    assert.equal(data.calls[0].SYNC_SECRET, data.calls[1].SYNC_SECRET)
  }
})

test('refuses changed bindings, missing resources and access failures', async () => {
  const { data, hooks, state } = fixture()
  data.worker = { bindings: [] }
  await assert.rejects(provision(state, hooks), /different installation/)
  assert.equal(data.writes, 0)
  data.worker = null
  await provision(state, hooks)
  data.domain = { subdomain: 'changed' }
  await assert.rejects(provision(data.saved, hooks), /changed workers.dev/)
  data.domain = { subdomain: state.domain }
  data.db = []
  await assert.rejects(provision(data.saved, hooks), /missing/)
  assert.equal(data.writes, 2)
  const api = makeApi(account, 'sensitive', async () =>
    Response.json({ errors: [{ code: 10007 }] }, { status: 403 })
  )
  await assert.rejects(api('/workers/subdomain', 'GET', undefined, true), /403/)
})

test('deployment uses a temporary secret-free configuration and piped secrets, cleaning up on errors', () => {
  const s = initialState(account)
  const secrets = { OWNER_SECRET: s.owner, SYNC_SECRET: s.token }
  let path
  const calls = []
  const run = (args, options) => {
    calls.push(args[0])
    path = new URL('../cloud/' + args[args.indexOf('--config') + 1], import.meta.url)
    const file = readFileSync(path, 'utf8')
    for (const value of Object.values(secrets)) assert.ok(!(file + args.join(' ')).includes(value))
    if (args[0] === 'secret') {
      assert.deepEqual(JSON.parse(options.input), secrets)
      throw Error('interrupted')
    }
  }
  assert.throws(() => publish({ name: s.name }, secrets, run), /interrupted/)
  assert.deepEqual(calls, ['d1', 'deploy', 'secret'])
  assert.ok(!existsSync(path))
})

test('waits for OAuth discovery and refuses unprotected or redirected URLs', async () => {
  let tries = 0
  const request = async (url, options) => {
    assert.equal(options.redirect, 'error')
    assert.equal(options.headers, undefined)
    if (++tries === 1) throw Error('DNS')
    return new Response(null, {
      status: 401,
      headers: { 'WWW-Authenticate': 'Bearer resource_metadata="https://worker.example/"' }
    })
  }
  await waitForWorker('https://worker.example', request, async () => {})
  assert.equal(tries, 2)
  await assert.rejects(
    waitForWorker(
      'https://wrong.example',
      async () => new Response(),
      async () => {}
    ),
    /authenticated MCP/
  )
})
