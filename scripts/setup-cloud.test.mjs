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
  recoverCode,
  showCode,
  signIn,
  verifyCatalog,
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
      assert.ok(argv.includes('workers_scripts:write'))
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
    if (path === '/workers/scripts/' + state.name + '/secrets') return ok(data.secrets)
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
    ready: async (origin, token) => {
      assert.equal(token, state.token)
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
      assert.deepEqual(config.durable_objects.bindings, [{ name: 'RELAY', class_name: 'WorkspaceRelay' }])
      assert.ok(config.migrations.some((m) => m.new_sqlite_classes?.includes('WorkspaceRelay')))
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

test('v4 upgrades in place even after an interrupted pairing, with no new URL, D1 or secrets', async () => {
  const { data, hooks, state } = fixture()
  const first = await provision(state, hooks)
  const previous = { ...data.saved, workerVersion: 4, awaitingPair: true }
  const next = await provision(previous, hooks)
  assert.equal(data.saved.workerVersion, 5)
  assert.equal(data.saved.awaitingPair, undefined)
  assert.equal(next.url, first.url)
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
    assert.equal(data.calls.length, 1)
    assert.equal(data.saved.awaitingPair, undefined)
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

test('upgrades an interrupted v1 deployment once, keeping URL, IDs and both secrets', async () => {
  for (const listed of [false, true]) {
    const { data, hooks, state } = fixture()
    await provision(state, hooks)
    const { deployed, workerVersion, ...old } = data.saved
    const names = ['SYNC_SECRET', 'OWNER_SECRET']
    if (listed) data.secrets = names.map((name) => ({ name }))
    else data.worker.bindings.push(...names.map((name) => ({ name, type: 'secret_text' })))
    data.paired = undefined
    data.verifier = undefined
    await assert.rejects(
      provision(old, {
        ...hooks,
        ready: async () => {
          throw Error('ENOTFOUND')
        }
      }),
      /ENOTFOUND/
    )
    assert.equal(data.saved.awaitingPair, true)
    assert.equal(data.verifier, undefined)
    assert.equal(data.paired, undefined)
    await provision(data.saved, hooks)
    assert.equal(data.paired, data.ready)
    assert.equal(data.paired, 'https://' + old.name + '.' + old.domain + '.workers.dev')
    assert.equal(data.writes, 2)
    assert.equal(data.calls.length, 2)
    assert.equal(data.calls[1], null)
  }
})

test('does not replace a partially configured secret pair', async () => {
  const { data, hooks, state } = fixture()
  await provision(state, hooks)
  delete data.saved.deployed
  data.secrets = [{ name: 'OWNER_SECRET' }]
  await assert.rejects(provision(data.saved, hooks), /secret is missing/)
  assert.equal(data.calls.length, 1)
})

const origin = 'https://worker.example'
const path = '/.well-known/oauth-protected-resource/mcp'
const skipDelay = async () => {}
const challenge = (url = origin + path) =>
  new Response(null, {
    status: 401,
    headers: { 'WWW-Authenticate': 'Bearer realm="OAuth", resource_metadata="' + url + '", scope="tauris"' }
  })

test('retries DNS, TLS and HTTP failures without credentials and reports only safe diagnostics', async () => {
  const notices = []
  let tries = 0
  const request = async (url, options) => {
    assert.equal(url, origin + '/mcp')
    assert.equal(options.redirect, 'manual')
    assert.equal(options.headers, undefined)
    tries++
    if (tries < 3)
      throw Error('private exception', { cause: { code: tries === 1 ? 'ENOTFOUND' : 'CERT_HAS_EXPIRED' } })
    if (tries === 3) return new Response('private response', { status: 503 })
    if (tries === 4)
      return new Response('Configure two distinct Tauris secrets.', {
        status: 503,
        headers: { 'Content-Length': '38' }
      })
    return challenge()
  }
  await waitForWorker(origin, request, skipDelay, (s) => notices.push(s))
  assert.equal(tries, 5)
  assert.match(notices.join(' '), /DNS.*TLS.*HTTP 503.*SYNC_SECRET/)
  assert.doesNotMatch(notices.join(' '), /private/)
})

test('requires a real 401 and pinned discovery when challenge headers are stripped', async () => {
  const requested = []
  await waitForWorker(
    origin,
    async (url, options) => {
      assert.equal(options.redirect, 'manual')
      requested.push(url)
      if (url === origin + '/mcp') return new Response(null, { status: 401 })
      if (url === origin + path)
        return Response.json({ resource: origin + '/mcp', authorization_servers: [origin] })
      return Response.json({
        issuer: origin,
        authorization_endpoint: origin + '/authorize',
        token_endpoint: origin + '/token'
      })
    },
    skipDelay,
    () => {}
  )
  assert.deepEqual(requested, [
    origin + '/mcp',
    origin + path,
    origin + '/.well-known/oauth-authorization-server'
  ])
})

test('rejects login redirects, anonymous success, incorrect discovery, and persistent DNS failures', async () => {
  const scenarios = [
    [async () => Response.redirect('https://other.example'), /redirect refused/],
    [async () => new Response('HTML login page'), /HTTP 200/],
    [async () => challenge('https://other.example' + path), /unexpected OAuth challenge/],
    [
      async (url) =>
        url === origin + '/mcp'
          ? new Response(null, { status: 401 })
          : Response.json({ resource: 'https://other.example/mcp' }),
      /Unexpected OAuth resource/
    ],
    [
      async () => {
        throw Error('hidden', { cause: { code: 'EAI_AGAIN' } })
      },
      /DNS lookup failed \(EAI_AGAIN\)/
    ]
  ]
  for (const [request, reason] of scenarios)
    await assert.rejects(
      waitForWorker(origin, request, skipDelay, () => {}),
      reason
    )
})

test('code recovery replaces only the verifier for the original deployment', async () => {
  const { data, hooks, state } = fixture()
  const first = await provision(state, hooks)
  const saved = structuredClone(data.saved)
  const login = async () => ({ accounts: [{ id: account }], token: 'mock' })
  const calls = []
  const fresh = await recoverCode(saved, login, (id, token) => {
    assert.equal(id, account)
    assert.equal(token, 'mock')
    return (...args) => {
      calls.push(args)
      return hooks.api(...args)
    }
  })
  assert.equal(fresh.url, first.url)
  assert.notEqual(fresh.code, first.code)
  assert.equal(data.verifier, createHmac('sha256', saved.owner).update(fresh.code).digest('base64'))
  assert.equal(calls.length, 1)
  assert.deepEqual(calls[0].slice(0, 2), ['/d1/database/' + database + '/query', 'POST'])
  for (const secret of [saved.token, saved.owner, fresh.code])
    assert.ok(!JSON.stringify(calls).includes(secret))
  assert.deepEqual(saved, data.saved)
  await assert.rejects(recoverCode(undefined), /No saved setup/)
  for (const patch of [
    { deployed: false },
    { awaitingPair: true },
    { database: null },
    { domain: 'unsafe.example' }
  ])
    await assert.rejects(
      recoverCode({ ...saved, ...patch }, () => assert.fail()),
      /First sync/
    )
  await assert.rejects(
    recoverCode(
      saved,
      async () => ({ accounts: [{ id: kv }] }),
      () => assert.fail()
    ),
    /unavailable/
  )
})

test('the code appears before any browser or clipboard action, even when those fail', () => {
  const details = { code: 'tc-' + '9'.repeat(24), url: 'https://test.example.workers.dev/mcp' }
  for (const recovery of [true, false]) {
    const lines = []
    const inputs = []
    const choices = [2, 1]
    let browser = false
    const run = (file, args, options) => {
      assert.ok(lines.includes(details.code))
      assert.ok(!args.join(' ').includes(details.code))
      if (file.endsWith('choice.exe')) return { status: choices.shift() }
      assert.ok(file.endsWith('clip.exe'))
      inputs.push(options.input)
      return { status: inputs.length === 1 ? 0 : 1 }
    }
    showCode(
      details,
      recovery,
      (s) => lines.push(s),
      run,
      true,
      () => {
        browser = lines.includes(details.code)
        throw Error('No browser available')
      }
    )
    assert.equal(browser, !recovery)
    assert.deepEqual(inputs, [details.url, details.code])
    assert.match(lines.join(' '), /Clipboard unavailable/)
    assert.equal(lines.filter((s) => s.includes(details.code)).length, 1)
  }
})

test('upgrades refresh the existing plugin first and only reconnect old grants', () => {
  const lines = []
  showCode(
    { url: origin + '/mcp', code: 'mock-code', existing: true },
    false,
    (s) => lines.push(s),
    assert.fail,
    false,
    () => {}
  )
  assert.match(
    lines.join(' '),
    /existing Tauris Cloud.*Refresh.*bulk_create_entities.*seven tools.*disconnect.*Allow access.*Refresh.*create_entity.*save_research_note/
  )
  assert.doesNotMatch(lines.join(' '), /add a custom MCP server/)
})

test('ready requires the exact catalog, retries stale deployments and never follows redirects', async () => {
  const origin = 'https://tauris-a.example.workers.dev'
  const expected = JSON.parse(readFileSync('cloud/src/desktop-tools.json', 'utf8')).map((t) => t.name)
  expected.push('list_operations')
  assert.equal(expected.length, 43)
  const responses = [
    new Response(null, { status: 404 }),
    Response.json({ tools: expected.slice(0, 7) }),
    Response.json({ tools: expected.toReversed() })
  ]
  const secret = 'fake-sync-token'
  const request = async (url, options) => {
    assert.equal(url, origin + '/sync/catalog')
    assert.equal(options.redirect, 'error')
    assert.equal(options.headers.Authorization, 'Bearer ' + secret)
    assert.equal(options.method, 'POST')
    assert.equal(options.body, undefined)
    return responses.shift()
  }
  await verifyCatalog(origin, secret, request, async () => {})
  assert.equal(responses.length, 0)
  const bad = expected.map((n) => (n === 'bulk_create_entities' ? 'create_entity' : n))
  await assert.rejects(
    verifyCatalog(
      origin,
      secret,
      async () => Response.json({ tools: bad }),
      async () => {}
    ),
    /confirm all 43 tools/
  )
  await assert.rejects(
    verifyCatalog('https://example.org', secret, assert.fail, async () => {}),
    /Unexpected Worker/
  )
})
