// Only the explicit audit command contacts registries. Each report covers a
// particular lockfile, so a subsequent offline run can't clear a new finding.
import { execFile } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { Agent, request } from 'node:https'
import { dirname, join } from 'node:path'
import { promisify } from 'node:util'

const run = promisify(execFile)
const day = 86_400_000
const cratesIndex = 'registry+https://github.com/rust-lang/crates.io-index'
const npmLevels = ['info', 'low', 'moderate', 'high', 'critical']

async function npmAudit(cwd, production) {
  const args = [
    'audit',
    '--json',
    '--package-lock-only',
    '--ignore-scripts',
    '--fetch-retries=1',
    '--fetch-retry-mintimeout=1000',
    '--fetch-timeout=15000',
    production ? '--omit=dev' : '--include=dev'
  ]
  const windows = process.platform === 'win32'
  const command = windows ? process.env.ComSpec || 'cmd.exe' : 'npm'
  const options = { cwd, windowsHide: true, timeout: 45_000, maxBuffer: 8 * 1024 * 1024 }
  try {
    const { stdout } = await run(command, windows ? ['/d', '/c', 'npm.cmd', ...args] : args, options)
    return JSON.parse(stdout)
  } catch (error) {
    // npm uses status 1 for both findings and failed audits. Only accept a
    // complete audit response, and never write npm stderr or registry tokens.
    if (error.code === 1 && error.stdout) return JSON.parse(error.stdout)
    throw new Error('npm audit unavailable')
  }
}

function npmFindings(result) {
  if (result?.error || result?.auditReportVersion !== 2 || !result.vulnerabilities)
    throw new Error('Incomplete npm audit')
  const findings = Object.entries(result.vulnerabilities).map(([name, v]) => ({
    name,
    severity: v.severity,
    range: v.range,
    via: v.via.map((source) => (typeof source === 'string' ? source : source.url))
  }))
  if (
    result.metadata?.vulnerabilities?.total !== findings.length ||
    findings.some((f) => !npmLevels.includes(f.severity))
  )
    throw new Error('Incomplete npm counts')
  return findings
}

// Cargo-generated lockfiles put one package per table. Ignore local, git and
// alternate-registry entries. Send only public crates.io names and versions.
function crates(lock) {
  const queries = []
  for (const block of lock.split(/^\[\[package\]\]$/m).slice(1)) {
    if (block.match(/^source = "([^"]+)"$/m)?.[1] !== cratesIndex) continue
    const name = block.match(/^name = "([a-zA-Z0-9_-]+)"$/m)?.[1]
    const version = block.match(/^version = "([a-zA-Z0-9.+_-]+)"$/m)?.[1]
    if (!name || !version) throw new Error('Incomplete Cargo.lock entry')
    queries.push({ package: { ecosystem: 'crates.io', name }, version })
  }
  if (!queries.length || queries.length !== lock.split(cratesIndex).length - 1)
    throw new Error('Could not account for every registry package')
  return queries
}

function osv(agent, endpoint, data) {
  const opts = {
    agent,
    signal: AbortSignal.timeout(20_000),
    method: data ? 'POST' : 'GET',
    headers: { 'content-type': 'application/json' }
  }
  return new Promise((resolve, reject) => {
    const req = request('https://api.osv.dev/v1/' + endpoint, opts, (response) => {
      let body = ''
      response.setEncoding('utf8')
      response.on('error', reject)
      response.on('data', (chunk) => {
        body += chunk
      })
      response.on('end', () => {
        if (response.statusCode !== 200) return reject(new Error('OSV unavailable'))
        try {
          resolve(JSON.parse(body))
        } catch (error) {
          reject(error)
        }
      })
    })
    req.on('error', reject)
    req.end(data ? JSON.stringify(data) : undefined)
  })
}

async function rustFindings(lock, query) {
  const queue = crates(lock)
  const matches = new Map()
  while (queue.length) {
    const queries = queue.splice(0, 200)
    const { results } = await query('querybatch', { queries })
    if (results?.length !== queries.length) throw new Error('Incomplete OSV response')
    results.forEach(({ vulns = [], next_page_token }, i) => {
      const q = queries[i]
      for (const { id } of vulns) {
        if (!id) throw new Error('Incomplete OSV advisory')
        if (!matches.has(id)) matches.set(id, [])
        matches.get(id).push({ name: q.package.name, version: q.version })
      }
      if (next_page_token) {
        if (next_page_token === q.page_token) throw new Error('OSV pagination did not advance')
        queue.push({ ...q, page_token: next_page_token })
      }
    })
  }
  const findings = []
  for (const [id, packages] of matches) {
    const detail = await query('vulns/' + encodeURIComponent(id))
    if (detail.id !== id) throw new Error('Unexpected OSV advisory')
    if (detail.withdrawn) continue
    for (const pkg of packages) {
      const affected = detail.affected.filter((a) => a.package?.name === pkg.name)
      // Do not downgrade security issues or unsoundness based on title text.
      const maintenance =
        affected.length > 0 && affected.every((a) => a.database_specific?.informational === 'unmaintained')
      findings.push({
        ...pkg,
        id,
        summary: detail.summary,
        severity: maintenance ? 'maintenance' : 'security'
      })
    }
  }
  return findings
}

function readCache(path, hash, key) {
  if (!existsSync(path)) return
  try {
    const cached = JSON.parse(readFileSync(path, 'utf8'))
    const elapsed = Date.now() - Date.parse(cached.checkedAt)
    const levels = key === 'rust' ? ['security', 'maintenance'] : npmLevels
    if (
      cached.hash === hash &&
      elapsed >= 0 &&
      Array.isArray(cached.findings) &&
      cached.findings.every((f) => typeof f?.name === 'string' && levels.includes(f.severity))
    )
      return cached
  } catch {
    // An interrupted cache write cannot establish that a dependency is clean.
  }
}

function publish(path, report) {
  const temp = path + '.' + process.pid + '.tmp'
  writeFileSync(temp, JSON.stringify(report, null, 2) + '\n')
  renameSync(temp, path)
}

export async function auditAdvisories({ offline = false, dir }, adapters = {}) {
  const cache = join(dir, '.advisory-cache')
  mkdirSync(cache, { recursive: true })
  const root = adapters.root || process.cwd()
  const lock = join(root, 'package-lock.json')
  const tools = join(root, 'scripts', 'audit', 'package-lock.json')
  const scopes = [
    ['npmProduction', 'npm production', lock],
    ['npmFull', 'npm including development', lock],
    ...(existsSync(tools) ? [['npmAuditTools', 'npm audit tools', tools]] : []),
    ['rust', 'Rust dependencies', join(root, 'src-tauri', 'Cargo.lock')]
  ]
  const reports = {}
  const checks = []
  const metrics = {}
  const agent = offline ? null : new Agent({ proxyEnv: process.env, keepAlive: true })
  try {
    for (const [key, name, path] of scopes) {
      const file = join(cache, key + '.json')
      const bytes = readFileSync(path, 'utf8').replaceAll('\r\n', '\n')
      const hash = createHash('sha256').update(bytes).digest('hex')
      let report,
        source = 'online'
      if (!offline) {
        try {
          const findings =
            key === 'rust'
              ? await rustFindings(bytes, adapters.osv ?? osv.bind(null, agent))
              : npmFindings(await (adapters.npm ?? npmAudit)(dirname(path), key === 'npmProduction'))
          report = { hash, checkedAt: new Date().toISOString(), findings }
        } catch {
          source = 'refresh failed'
        }
        if (report) publish(file, report)
      } else source = 'offline'

      report ??= readCache(file, hash, key)
      if (!report) {
        reports[key] = { source, hash, unavailable: true }
        checks.push({
          name,
          status: offline ? 'warn' : 'fail',
          detail: source + ', no matching cache available'
        })
        continue
      }
      const { findings, checkedAt } = report
      const age = (Date.now() - Date.parse(checkedAt)) / day
      const stale = age >= 7
      const origin =
        source === 'online' ? '' : `${source}, ${stale ? 'stale ' : ''}cache ${Math.floor(age * 24)}h old. `
      const blocking = findings.filter((f) => ['security', 'high', 'critical'].includes(f.severity))
      const status = blocking.length ? 'fail' : findings.length || origin ? 'warn' : 'pass'
      const counts =
        key === 'rust'
          ? `${blocking.length} security, ${findings.length - blocking.length} maintenance`
          : `${findings.length} affected packages, ${blocking.length} high or critical`
      const listed = (blocking.length ? blocking : findings).map((f) => (f.id ? f.name + ' ' + f.id : f.name))
      const detail = origin + counts + (listed.length ? ' · ' + listed.join(', ') : '')
      checks.push({ name, status, detail })
      reports[key] = { source, ...report, stale }
      metrics[key + 'Affected'] = findings.length
      metrics[key + 'Blocking'] = blocking.length
    }
  } finally {
    agent?.destroy()
  }
  publish(join(dir, 'advisories.json'), reports)
  return { checks, metrics }
}
