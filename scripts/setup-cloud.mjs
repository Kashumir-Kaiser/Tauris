// Run from Setup Tauris Cloud.cmd. Use the locked CLI for OAuth, migrations,
// bundling and publication. Resource discovery uses the Cloudflare v4 API.
import { spawnSync } from 'node:child_process'
import { createHmac, randomBytes } from 'node:crypto'
import { readFileSync, writeFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { setTimeout as sleep } from 'node:timers/promises'

const root = new URL('../', import.meta.url)
const cloud = new URL('cloud/', root)
const template = new URL('wrangler.example.jsonc', cloud)
const profile = 'tauris-cloud'
const workerVersion = 6
const hex = (n) => randomBytes(n).toString('hex')
const accountID = /^[0-9a-f]{32}$/
const databaseID = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/
const hostLabel = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/

function check(ok, message) {
  if (!ok) throw new Error(message)
}

export function initialState(account) {
  return { account, name: 'tauris-' + hex(8), owner: hex(32), token: hex(32) }
}

export function validate(state) {
  check(
    accountID.test(state.account) &&
      /^tauris-[0-9a-f]{16}$/.test(state.name) &&
      /^[0-9a-f]{64}$/.test(state.owner) &&
      /^[0-9a-f]{64}$/.test(state.token) &&
      state.owner !== state.token &&
      (!state.database || databaseID.test(state.database)) &&
      (!state.kv || accountID.test(state.kv)),
    'Invalid Tauris setup state. Keep setup.bin and restore the original from a trusted backup.'
  )
}

export async function chooseAccount(accounts, saved, ask) {
  check(
    Array.isArray(accounts) && accounts.length && accounts.every((a) => accountID.test(a.id)),
    'No usable Cloudflare account. Check your account memberships.'
  )
  if (saved) {
    check(
      accounts.some((a) => a.id === saved),
      'The original Cloudflare account is unavailable. Sign in with the original owner.'
    )
    return saved
  }
  if (accounts.length === 1) return accounts[0].id
  const index = Number(await ask({ accounts: accounts.map(({ name, id }) => ({ name, id })) })) - 1
  check(Number.isInteger(index) && accounts[index], 'No valid account selected.')
  return accounts[index].id
}

export function makeApi(account, token, request = fetch) {
  check((account === '' || accountID.test(account)) && token, 'Missing Cloudflare login.')
  return async (path, method = 'GET', body, allowMissing = false) => {
    const response = await request(
      'https://api.cloudflare.com/client/v4/accounts' + (account ? '/' + account : '') + path,
      {
        method,
        redirect: 'error',
        signal: AbortSignal.timeout(30000),
        headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
        body: body === undefined ? undefined : JSON.stringify(body)
      }
    )
    const data = await response.json().catch(() => null)
    const code = data?.errors?.[0]?.code
    if (
      allowMissing &&
      response.status === 404 &&
      (code === 10007 || (code === 10090 && path.startsWith('/workers/scripts/')))
    )
      return null
    if (response.status === 401 || code === 10000) throw new Error('Cloudflare authentication failed.')
    check(
      response.ok && data?.success && data.result != null,
      'Cloudflare ' +
        method +
        ' ' +
        path.split('?')[0] +
        ' failed (HTTP ' +
        response.status +
        ', code ' +
        (code ?? 'unknown') +
        '). Check Workers access and account limits.'
    )
    return data.result
  }
}

// A random installation name is persisted before any remote writes. Rediscover
// by exact name if the process died after a create but before its response.
async function resource(api, path, field, name, id, saved) {
  for (let page = 1; ; page++) {
    const rows = await api(path + '?per_page=100&page=' + page)
    check(Array.isArray(rows), 'Unexpected Cloudflare resource list.')
    const match = rows.find((r) => r[field] === name)
    if (match) {
      check(
        !saved || match[id] === saved,
        'Cloudflare resource identity changed. Refusing to switch storage.'
      )
      return match[id]
    }
    if (rows.length < 100) break
  }
  check(!saved, 'A paired Cloudflare resource is missing. Restore it before rerunning setup.')
  const created = await api(path, 'POST', { [field]: name })
  return created[id]
}

export function configuration(state) {
  validate(state)
  const config = JSON.parse(readFileSync(template, 'utf8'))
  config.name = state.name
  config.account_id = state.account
  config.d1_databases[0].database_name = state.name
  config.d1_databases[0].database_id = state.database
  config.kv_namespaces[0].id = state.kv
  config.ratelimits[0].namespace_id = String(parseInt(state.name.slice(-7), 16) + 1)
  config.vars = { TAURIS_INSTALLATION: state.name }
  return config
}

export async function provision(state, { api, save, publish, ready, pair }) {
  validate(state)
  const { name } = state
  const settings = await api('/workers/scripts/' + name + '/settings', 'GET', undefined, true)
  if (settings) {
    const binding = (key) => settings.bindings?.find((b) => b.name === key)
    const db = binding('DB')
    check(
      binding('TAURIS_INSTALLATION')?.text === name &&
        state.kv &&
        state.database &&
        binding('OAUTH_KV')?.namespace_id === state.kv &&
        (db?.id ?? db?.database_id) === state.database,
      'Existing Worker belongs to a different installation or its bindings changed. Stopping safely.'
    )
  } else check(!state.deployed, 'The paired Worker is missing. Check your Cloudflare account.')
  let domain = await api('/workers/subdomain', 'GET', undefined, true)
  if (!domain) {
    check(!state.domain, 'The paired workers.dev domain is missing.')
    domain = await api('/workers/subdomain', 'PUT', { subdomain: name + '-apps' })
  }
  check(
    typeof domain.subdomain === 'string' &&
      hostLabel.test(domain.subdomain) &&
      (!state.domain || domain.subdomain === state.domain),
    'Unexpected or changed workers.dev subdomain.'
  )
  state.domain = domain.subdomain
  save(state)
  state.database = await resource(api, '/d1/database', 'name', name, 'uuid', state.database)
  check(databaseID.test(state.database), 'Invalid Cloudflare D1 response.')
  save(state)
  state.kv = await resource(api, '/storage/kv/namespaces', 'title', name + '-oauth', 'id', state.kv)
  check(accountID.test(state.kv), 'Invalid Cloudflare KV response.')
  save(state)
  const origin = 'https://' + name + '.' + state.domain + '.workers.dev'
  // Older launchers only saved "deployed" after the public readiness check.
  // A first run can therefore already have a fully configured Worker.
  let resume = state.awaitingPair === true
  if (settings && !state.deployed) {
    const names = ['SYNC_SECRET', 'OWNER_SECRET']
    const hasBoth = (bindings) =>
      names.every((key) => bindings.some((b) => b.name === key && b.type === 'secret_text'))
    resume = hasBoth(settings.bindings)
    if (!resume) {
      const secrets = await api('/workers/scripts/' + name + '/secrets')
      check(Array.isArray(secrets), 'Cannot confirm existing Worker secret names.')
      resume = names.every((key) => secrets.some((s) => s.name === key))
      check(
        resume || !secrets.some((s) => names.includes(s.name)),
        'One Worker secret is missing. Check the two secret bindings before retrying.'
      )
    }
  }
  // Upgrade the original Worker in place even after a v1 readiness timeout.
  // A retry of this version can resume immediately. Preserve both secrets.
  if (resume && state.workerVersion === workerVersion) {
    console.log('Resuming pairing with the existing Worker.')
  } else {
    const existing = state.deployed || resume
    if (existing) console.log('Updating the same Worker. Keeping the database, URL and secrets.')
    await publish(
      configuration(state),
      existing ? null : { SYNC_SECRET: state.token, OWNER_SECRET: state.owner }
    )
  }
  state.workerVersion = workerVersion
  state.deployed = true
  state.awaitingPair = true
  save(state)
  console.log('Checking authenticated MCP at ' + origin + '/mcp')
  await ready(origin, state.token)
  await pair({ url: origin, token: state.token })
  const details = await issueCode(state, api)
  delete state.awaitingPair
  save(state)
  return details
}

// Only the verifier goes to D1. A replacement invalidates any unused code,
// leaving the deployment, desktop pairing, and existing OAuth grants intact.
async function issueCode(state, api) {
  const code = 'tc-' + hex(12)
  const verifier = createHmac('sha256', state.owner).update(code).digest('base64')
  const rows = await api('/d1/database/' + state.database + '/query', 'POST', {
    sql: 'INSERT OR REPLACE INTO pairing(singleton,verifier,expires) VALUES(1,?,unixepoch()+1200)',
    params: [verifier]
  })
  check(rows[0]?.success, 'Could not issue the plugin pairing code.')
  return { url: 'https://' + state.name + '.' + state.domain + '.workers.dev/mcp', code }
}

export async function recoverCode(state, login = signIn, apiFor = makeApi) {
  check(state, 'No saved setup found. Use the same Windows login that ran setup.')
  validate(state)
  check(
    state.deployed === true &&
      !state.awaitingPair &&
      databaseID.test(state.database) &&
      typeof state.domain === 'string' &&
      hostLabel.test(state.domain),
    'First sync has not finished. Run Setup Tauris Cloud.cmd to finish pairing.'
  )
  const { accounts, token } = await login()
  const account = await chooseAccount(accounts, state.account)
  return issueCode(state, apiFor(account, token))
}

function networkFailure(error) {
  // Never log raw response bodies, headers or exceptions that could contain credentials.
  const code = error?.name === 'TimeoutError' ? 'ETIMEDOUT' : (error?.cause?.code ?? error?.code)
  if (typeof code !== 'string' || !/^[A-Z][A-Z0-9_]{1,60}$/.test(code)) return 'network request failed'
  if (/^(ENOTFOUND|EAI_AGAIN|ENODATA)$/.test(code)) return 'DNS lookup failed (' + code + ')'
  if (/CERT|TLS|SSL|ISSUER|VERIFY/.test(code)) return 'TLS certificate check failed (' + code + ')'
  return 'connection failed (' + code + ')'
}

async function probeWorker(origin, request) {
  // No credentials on public discovery requests. A redirect must not send the
  // setup process to another server or to an HTML login page.
  const get = (path) => request(origin + path, { redirect: 'manual', signal: AbortSignal.timeout(8000) })
  const response = await get('/mcp')
  if (
    response.status === 503 &&
    response.headers.get('content-type')?.startsWith('text/plain') &&
    Number(response.headers.get('content-length') ?? 9999) < 128
  ) {
    const body = await response.text()
    if (body === 'Configure two distinct Tauris secrets.')
      return 'HTTP 503. Check SYNC_SECRET and OWNER_SECRET in Cloudflare'
  } else await response.body?.cancel()
  if (response.status !== 401) {
    const reason =
      response.status >= 300 && response.status < 400
        ? ' (redirect refused)'
        : response.status === 403
          ? ' (access blocked)'
          : response.status === 404
            ? ' (route not found)'
            : response.status === 503
              ? ' (Worker not ready)'
              : ''
    return '/mcp returned HTTP ' + response.status + reason
  }
  const challenge = response.headers.get('www-authenticate') ?? ''
  const path = '/.well-known/oauth-protected-resource/mcp'
  const advertised = /\bresource_metadata\s*=\s*"([^"]+)"/i.exec(challenge)
  if (advertised || /resource_metadata/i.test(challenge)) {
    return /^Bearer\s/i.test(challenge) && advertised?.[1] === origin + path
      ? null
      : 'HTTP 401 with an unexpected OAuth challenge'
  }
  // Some network filters strip the challenge header. Still require a 401,
  // then verify both public discovery documents on the exact Worker origin.
  if (challenge && !/^Bearer(?:\s|$)/i.test(challenge))
    return 'HTTP 401 with an unexpected authentication scheme'
  const metadata = await get(path)
  if (!metadata.ok) return 'OAuth resource metadata returned HTTP ' + metadata.status
  const resource = await metadata.json().catch(() => null)
  if (
    resource?.resource !== origin + '/mcp' ||
    !Array.isArray(resource.authorization_servers) ||
    !resource.authorization_servers.includes(origin)
  )
    return 'Unexpected OAuth resource metadata'
  const discovery = await get('/.well-known/oauth-authorization-server')
  if (!discovery.ok) return 'OAuth server metadata returned HTTP ' + discovery.status
  const server = await discovery.json().catch(() => null)
  if (
    server?.issuer !== origin ||
    server.authorization_endpoint !== origin + '/authorize' ||
    server.token_endpoint !== origin + '/token'
  )
    return 'Unexpected OAuth authorization server'
  return null
}

// Check the expanded catalog on the deployed Worker before writing a pairing.
// A 401 alone also succeeds on an old seven-tool deployment.
export async function verifyCatalog(origin, token, request = fetch, delay = sleep) {
  const desktop = JSON.parse(readFileSync(new URL('src/desktop-tools.json', cloud), 'utf8'))
  const expected = [...desktop.map((t) => t.name), 'list_operations'].sort()
  check(
    expected.length === 102 &&
      new Set(expected).size === 102 &&
      ['add_project_item', 'bulk_add_project_items', 'bulk_link_items', 'bulk_create_entities'].every((t) =>
        expected.includes(t)
      ),
    'This setup folder has a missing or out-of-date catalog. Extract the complete 1.1.3 bundle and retry.'
  )
  check(/^https:\/\/[a-z0-9-]+\.[a-z0-9-]+\.workers\.dev$/.test(origin), 'Unexpected Worker URL.')
  for (let i = 0; i < 12; i++) {
    try {
      const reply = await request(origin + '/sync/catalog', {
        method: 'POST',
        headers: { Authorization: 'Bearer ' + token },
        redirect: 'error',
        signal: AbortSignal.timeout(8000)
      })
      if (reply.ok) {
        const { tools } = await reply.json()
        if (
          Array.isArray(tools) &&
          tools.length === expected.length &&
          tools.sort().every((name, i) => name === expected[i])
        ) {
          console.log(
            'Verified all ' +
              expected.length +
              ' Worker tools, including add_project_item and bulk_add_project_items.'
          )
          return
        }
      }
    } catch {
      // During rollout workers.dev can still route requests to the previous Worker.
    }
    if (i < 11) await delay(2500)
  }
  throw new Error(
    'The deployed Worker could not confirm all ' +
      expected.length +
      ' tools. The installation is saved. Rerun Setup Tauris Cloud.cmd to retry.'
  )
}

export async function waitForWorker(origin, request = fetch, delay = sleep, report = console.log) {
  const started = Date.now()
  let last
  for (let attempt = 1; attempt <= 40; attempt++) {
    const reason = await probeWorker(origin, request).catch(networkFailure)
    if (reason === null) return
    if (Date.now() - started >= 180000 || attempt === 40) {
      throw new Error(
        'Could not verify authenticated MCP at ' +
          origin +
          '/mcp. ' +
          reason +
          '. Your deployment is saved. Check ' +
          origin +
          '/.well-known/oauth-protected-resource/mcp in a browser. If unreachable, try another network and rerun setup.'
      )
    }
    if (attempt === 1 || attempt % 6 === 0 || reason !== last)
      report('Waiting for workers.dev (' + attempt + '/40). ' + reason + '. Retrying...')
    last = reason
    await delay(4500)
  }
}

function execute(
  file,
  args,
  label,
  { cwd = root, env = process.env, input, capture = false, visible = false } = {}
) {
  const p = spawnSync(file, args, {
    cwd,
    env,
    input,
    encoding: 'utf8',
    windowsHide: !visible,
    stdio: [
      input === undefined ? 'inherit' : 'pipe',
      capture ? 'pipe' : 'inherit',
      capture ? 'pipe' : 'inherit'
    ]
  })
  // Never include argv, stdin, credentials or captured Wrangler output in errors.
  check(p.status === 0, label + ' failed. Check the messages above and run setup again.')
  return p.stdout?.trim()
}

const psFlags = ['-NoLogo', '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass']
function powershell(args, options) {
  return execute(
    join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe'),
    [...psFlags, ...args],
    'Windows setup',
    options
  )
}
function selectAccount(details) {
  return powershell(['-STA', '-File', 'scripts/cloud-connect.ps1'], {
    input: JSON.stringify(details) + '\n',
    capture: true,
    visible: true
  })
}

// The original launcher is the only surface needed for pairing. Always print
// before browser/clipboard actions so neither can prevent delivery of the code.
export function showCode(
  { url, code, existing = false },
  recovery,
  write = console.log,
  run = spawnSync,
  interactive = process.stdin.isTTY && process.stdout.isTTY,
  openPlugins = () =>
    powershell(['-Command', "Start-Process 'https://chatgpt.com/plugins' -ErrorAction SilentlyContinue"])
) {
  write('\nTauris Cloud   |   Server URL')
  write(url)
  write('\nONE-TIME CODE   |   Valid for 20 minutes')
  write(code)
  write('')
  if (existing && !recovery) {
    write('In ChatGPT Plugins, open your existing Tauris Cloud connection.')
    write('Disconnect and reconnect that same server to approve the expanded permissions.')
    write('Keep the same URL. Press C here to copy the one-time code above.')
  } else if (!recovery) {
    write('In ChatGPT Plugins, add a custom MCP server with the URL above and OAuth.')
    write('Use automatic registration. Leave client credentials blank.')
  } else {
    write('This replaces the old code. If the page has been open for 10 minutes,')
    write('start Connect again in ChatGPT to open a fresh authorization page.')
  }
  write('If prompted, check the hostname and paste the code into the Tauris setup code box.')
  write('Click Allow access. Never send this code in chat or screenshots.')
  if (existing && !recovery) {
    write('After reconnecting, select Refresh and check for add_project_item and')
    write('bulk_add_project_items in the tool list. Start a new chat.')
  }
  if (!recovery) {
    try {
      openPlugins()
    } catch {
      write('Open https://chatgpt.com/plugins in your browser.')
    }
  }
  if (!interactive) return
  const system = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32')
  for (;;) {
    const result = run(
      join(system, 'choice.exe'),
      ['/C', 'CUS', '/N', '/M', 'Press C to copy the code, U to copy the URL or S to skip.'],
      { stdio: 'inherit' }
    )
    if (result.status !== 1 && result.status !== 2) break
    const copyCode = result.status === 1
    const copied = run(join(system, 'clip.exe'), [], {
      input: copyCode ? code : url,
      stdio: ['pipe', 'ignore', 'ignore'],
      windowsHide: true
    })
    if (copied.status !== 0) {
      write('Clipboard unavailable. Select the text above and press Ctrl+C.')
      break
    }
    write(copyCode ? 'Code copied. Paste it into the Tauris consent page.' : 'URL copied.')
    if (copyCode) break
  }
}

function desktop(phase, credentials) {
  powershell(
    ['-File', 'scripts/cloud-desktop.ps1', '-Phase', phase],
    credentials ? { input: JSON.stringify(credentials) + '\n' } : {}
  )
}

// Pass secrets through anonymous pipes, never the process command line.
// DPAPI binds the resumable setup record to this Windows login.
function stateFile(state) {
  const result = powershell(['-File', 'scripts/cloud-state.ps1', state ? 'Save' : 'Load'], {
    input: state ? JSON.stringify(state) + '\n' : '',
    capture: true
  })
  if (!state && result) {
    try {
      return JSON.parse(result)
    } catch {
      throw new Error('Cannot read encrypted Tauris state.')
    }
  }
}

function cli(args, options = {}) {
  const env = { ...process.env }
  for (const key of Object.keys(env)) if (/^(CLOUDFLARE_|CF_|WRANGLER_)/i.test(key)) delete env[key]
  Object.assign(env, {
    WRANGLER_HIDE_BANNER: 'true',
    WRANGLER_SEND_METRICS: 'false',
    WRANGLER_LOG_SANITIZE: 'true',
    CLOUDFLARE_LOAD_DEV_VARS_FROM_DOT_ENV: 'false',
    NO_COLOR: '1'
  })
  if (args[0] === 'deploy' || args[0] === 'secret') env.CI = 'true'
  if (args[1] !== 'create') args = [...args, '--profile', profile]
  return execute(
    process.execPath,
    ['node_modules/wrangler/bin/wrangler.js', ...args],
    'Wrangler ' + args[0],
    { cwd: cloud, env, ...options }
  )
}

export function publish(config, secrets, run = cli) {
  const file = '.tauris-' + config.name + '.jsonc'
  const path = new URL(file, cloud)
  writeFileSync(path, JSON.stringify(config))
  try {
    run(['d1', 'migrations', 'apply', 'DB', '--remote', '--force', '--config', file])
    run(['deploy', '--config', file, '--no-autoconfig'])
    if (secrets) run(['secret', 'bulk', '--config', file], { input: JSON.stringify(secrets) + '\n' })
  } finally {
    rmSync(path, { force: true })
  }
}

export async function signIn(run = cli, request = fetch) {
  // whoami ignores named profiles. Use the same OAuth profile as deployment
  // and ask Cloudflare for exactly the accounts it can see.
  for (let attempt = 0; attempt < 2; attempt++) {
    if (attempt)
      run([
        'auth',
        'create',
        profile,
        '--scopes',
        'account:read',
        'user:read',
        'workers:write',
        'workers_kv:write',
        'workers_scripts:write',
        'workers_routes:write',
        'd1:write'
      ])
    let auth
    try {
      auth = JSON.parse(run(['auth', 'token', '--json'], { capture: true }))
    } catch {
      continue
    }
    check(auth.type === 'oauth' && auth.token, 'Cloudflare browser sign-in required.')
    const list = makeApi('', auth.token, request)
    const accounts = []
    try {
      for (let page = 1; ; page++) {
        const rows = await list('?per_page=50&page=' + page)
        check(Array.isArray(rows), 'Unexpected Cloudflare account list.')
        accounts.push(...rows)
        if (rows.length < 50) break
      }
      return { accounts, token: auth.token }
    } catch (error) {
      if (error.message !== 'Cloudflare authentication failed.' || attempt) throw error
    }
  }
  throw new Error('Sign in to Cloudflare in your browser, then rerun setup.')
}

async function main() {
  check(process.platform === 'win32', 'Launch Setup Tauris Cloud.cmd on Windows.')
  const prior = stateFile()
  if (process.argv[2] === '--code-only') {
    showCode(await recoverCode(prior), true)
    return
  }
  check(process.argv.length === 2, 'Unknown Tauris setup option.')
  if (prior) validate(prior)
  desktop('Prepare')
  console.log('Checking your Tauris Cloudflare login...')
  const { accounts, token } = await signIn()
  const account = await chooseAccount(accounts, prior?.account, selectAccount)
  const state = prior ?? initialState(account)
  const existing = !!prior?.deployed
  if (!prior) stateFile(state)
  console.log('Setting up Tauris resources in Cloudflare account ' + account + ' ...')
  const { url, code } = await provision(state, {
    api: makeApi(account, token),
    save: stateFile,
    publish,
    ready: async (origin, secret) => {
      await waitForWorker(origin)
      await verifyCatalog(origin, secret)
    },
    pair: (details) => desktop('Pair', details)
  })
  console.log('Tauris Cloud is ready. Your code is in THIS window.')
  showCode({ url, code, existing }, false)
}

if (import.meta.main ?? (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url))
  main().catch((err) => {
    console.error('Setup stopped. ' + err.message)
    process.exitCode = 1
  })
