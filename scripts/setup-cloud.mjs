// Run from Setup Tauris Cloud.cmd. Use the locked CLI for OAuth, migrations,
// bundling and publication. Resource discovery uses the Cloudflare v4 API.
import { spawnSync } from 'node:child_process'
import { createHmac, randomBytes } from 'node:crypto'
import { readFileSync, writeFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { setTimeout as sleep } from 'node:timers/promises'
import { createInterface } from 'node:readline/promises'

const root = new URL('../', import.meta.url)
const cloud = new URL('cloud/', root)
const template = new URL('wrangler.example.jsonc', cloud)
const profile = 'tauris-cloud'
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
  accounts.forEach((a, i) => console.log(i + 1, JSON.stringify(a.name), a.id))
  const index = Number(await ask('Multiple Cloudflare accounts. Enter the account number to use: ')) - 1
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
  // Never undo a secret rotation on a routine rerun.
  await publish(
    configuration(state),
    state.deployed ? null : { SYNC_SECRET: state.token, OWNER_SECRET: state.owner }
  )
  const origin = 'https://' + name + '.' + state.domain + '.workers.dev'
  await ready(origin)
  state.deployed = true
  save(state)
  await pair({ url: origin, token: state.token })
  const code = 'tc-' + hex(12)
  const verifier = createHmac('sha256', state.owner).update(code).digest('base64')
  const rows = await api('/d1/database/' + state.database + '/query', 'POST', {
    sql: 'INSERT OR REPLACE INTO pairing(singleton,verifier,expires) VALUES(1,?,unixepoch()+1200)',
    params: [verifier]
  })
  check(rows[0]?.success, 'Could not issue the plugin pairing code.')
  return { url: origin + '/mcp', code }
}

export async function waitForWorker(origin, request = fetch, delay = sleep) {
  for (let i = 0; i < 30; i++) {
    try {
      const response = await request(origin + '/mcp', {
        redirect: 'error',
        signal: AbortSignal.timeout(5000)
      })
      if (response.status === 401 && response.headers.get('www-authenticate')?.includes('resource_metadata'))
        return
      if (response.ok) throw new Error('Expected authentication')
    } catch {
      /* DNS and TLS may still be propagating. Never send credentials here. */
    }
    await delay(3000)
  }
  throw new Error('The Worker did not advertise authenticated MCP. Check workers.dev and rerun setup.')
}

function execute(file, args, label, { cwd = root, env = process.env, input, capture = false } = {}) {
  const p = spawnSync(file, args, {
    cwd,
    env,
    input,
    encoding: 'utf8',
    windowsHide: true,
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
  if (prior) validate(prior)
  desktop('Prepare')
  console.log('Checking your Tauris Cloudflare login...')
  const { accounts, token } = await signIn()
  const account = await chooseAccount(accounts, prior?.account, async (prompt) => {
    const reader = createInterface({ input: process.stdin, output: process.stdout })
    try {
      return await reader.question(prompt)
    } finally {
      reader.close()
    }
  })
  const state = prior ?? initialState(account)
  if (!prior) stateFile(state)
  console.log('Setting up Tauris resources in Cloudflare account ' + account + ' ...')
  const { url, code } = await provision(state, {
    api: makeApi(account, token),
    save: stateFile,
    publish,
    ready: waitForWorker,
    pair: (details) => desktop('Pair', details)
  })
  console.log('\nTauris Cloud is ready. In ChatGPT Plugins choose + > Add custom MCP server.')
  console.log('Name: Tauris Cloud     Authentication: OAuth (automatic registration)')
  console.log('Server URL: ' + url)
  console.log('One-time code for the Tauris consent page only (20 minutes): ' + code)
  console.log('Never paste the code into chat. Rerun setup for another code.')
  powershell(['-Command', "Start-Process 'https://chatgpt.com/plugins' -ErrorAction SilentlyContinue"])
}

if (import.meta.main ?? (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url))
  main().catch((err) => {
    console.error('Setup stopped. ' + err.message)
    process.exitCode = 1
  })
