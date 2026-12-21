// Run only from the project root via tauris.sh. All workspace hosts are temporary.
import { spawn, execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { once } from 'node:events'
import { chromium } from 'playwright'
import { auditBrowser } from './browser.mjs'
import { auditAdvisories } from './advisories.mjs'
import { auditLighthouse } from './lighthouse.mjs'
import { publish } from './report.mjs'

const dir = resolve('reports/audit')
const offline = process.argv.includes('--offline')
const shell = process.env.TAURIS_AUDIT_BASH || 'bash'
const version = JSON.parse(readFileSync('package.json', 'utf8')).version
const report = {
  version,
  timestamp: new Date().toISOString(),
  offline,
  environment: process.platform + ' ' + process.arch,
  checks: [],
  metrics: {}
}
const children = new Set()
for (const signal of ['SIGTERM', 'SIGINT'])
  process.once(signal, () => {
    for (const child of children) child.kill()
    process.exit(130)
  })

function start(command, args, env = {}) {
  const child = spawn(command, args, {
    env: { ...process.env, ...env },
    stdio: ['ignore', 'pipe', 'pipe'],
    windowsHide: true
  })
  children.add(child)
  child.on('close', () => children.delete(child))
  return child
}
async function run(command, args, env = {}) {
  const child = start(command, args, env)
  let text = ''
  for (const stream of [child.stdout, child.stderr])
    stream.on('data', (data) => {
      process.stdout.write(data)
      text = (text + data).slice(-250000)
    })
  const [code] = await once(child, 'close')
  if (code !== 0)
    throw Error((code === null ? 'Interrupted' : 'Exit ' + code) + ' · ' + text.trim().slice(-800))
  return text
}

async function check(name, fn) {
  console.log('\n• ' + name)
  try {
    const result = await fn()
    if (result?.checks) {
      report.checks.push(...result.checks)
      Object.assign(report.metrics, result.metrics)
      for (const c of result.checks) console.log('  ' + c.status + ' · ' + c.name + ' · ' + c.detail)
    } else report.checks.push({ name, status: 'pass', detail: result || 'Completed' })
    return true
  } catch (error) {
    console.error(name + ' failed. ' + error.message)
    report.checks.push({ name, status: 'fail', detail: error.message })
    return false
  }
}

async function findBrowser() {
  const candidates = [process.env.CHROMIUM_PATH, process.env.CHROME_PATH]
  if (process.platform === 'win32') {
    for (const folder of [
      process.env.ProgramFiles,
      process.env['ProgramFiles(x86)'],
      process.env.LOCALAPPDATA
    ]) {
      if (folder)
        candidates.push(
          join(folder, 'Google/Chrome/Application/chrome.exe'),
          join(folder, 'Microsoft/Edge/Application/msedge.exe')
        )
    }
  } else if (process.platform === 'darwin') {
    candidates.push(
      '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
      '/Applications/Chromium.app/Contents/MacOS/Chromium'
    )
  }
  const cached = chromium.executablePath()
  candidates.push(cached)
  async function probe(executablePath) {
    const browser = await chromium.launch({ executablePath })
    const version = browser.version()
    await browser.close()
    process.env.CHROMIUM_PATH = executablePath
    report.environment += ' · Chromium ' + version.split('.')[0]
    return report.environment
  }
  for (const path of new Set(candidates)) {
    if (!path || !existsSync(path)) continue
    try {
      return await probe(path)
    } catch (error) {
      console.warn('Browser launch failed at ' + path + '. ' + error.message.split('\n')[0])
    }
  }
  if (offline) throw Error('Set CHROMIUM_PATH to an installed Chromium browser or run the audit online once.')
  await run(process.execPath, ['node_modules/playwright/cli.js', 'install', 'chromium'])
  return probe(cached)
}

async function withHost(fn) {
  const metadata = JSON.parse(
    execFileSync(
      'cargo',
      [
        'metadata',
        '--manifest-path',
        'src-tauri/Cargo.toml',
        '--locked',
        '--no-deps',
        '--format-version',
        '1'
      ],
      { encoding: 'utf8' }
    )
  )
  const binary = join(
    metadata.target_directory,
    'release',
    process.platform === 'win32' ? 'tauris-web.exe' : 'tauris-web'
  )
  const temp = mkdtempSync(join(tmpdir(), 'tauris-audit-'))
  const child = start(binary, [], {
    TAURIS_PORT: '0',
    TAURIS_DATA_DIR: temp,
    TAURIS_DIST: resolve('dist'),
    TAURIS_BACKUP_DIR: '',
    TAURIS_RECOVERY: ''
  })
  child.stderr.pipe(process.stderr, { end: false })
  let timeout
  try {
    const baseURL = await new Promise((resolve, reject) => {
      let stdout = ''
      timeout = setTimeout(() => reject(Error('Local server startup timed out.')), 30000)
      child.once('error', reject)
      child.once('exit', () => reject(Error('Local audit server exited.')))
      child.stdout.on('data', (chunk) => {
        stdout += chunk
        const address = stdout.match(/^Tauris is running on (http:\/\/127\.0\.0\.1:\d+)\r?\n/m)
        if (address) resolve(address[1] + '/')
      })
    })
    clearTimeout(timeout)
    return await fn(baseURL)
  } finally {
    clearTimeout(timeout)
    if (child.pid && child.exitCode === null && child.signalCode === null) {
      const done = once(child, 'exit')
      child.kill()
      await done
    }
    rmSync(temp, { recursive: true, force: true, maxRetries: 4 })
  }
}

mkdirSync(dir, { recursive: true })
// Never link an old accessibility or Lighthouse run from a partial new run.
for (const section of ['accessibility', 'lighthouse']) {
  rmSync(join(dir, section), { recursive: true, force: true })
}
await check('Advisories', () => auditAdvisories({ offline, dir }))
const browser = await check('Chromium', findBrowser)
const build = await check('Production host and UI', async () => {
  await run(shell, ['tauris.sh', 'build'])
})
if (browser && build) {
  const executablePath = process.env.CHROMIUM_PATH
  for (const profile of ['desktop', 'mobile']) {
    await check('Lighthouse ' + profile, () =>
      withHost((baseURL) =>
        auditLighthouse({ baseURL, executablePath, profile, run, dir: join(dir, 'lighthouse') })
      )
    )
  }
  await check('Accessibility and interaction', () =>
    withHost((baseURL) => auditBrowser({ baseURL, executablePath, dir: join(dir, 'accessibility') }))
  )
}
await check('Audit runner tests', async () => {
  await run(process.execPath, [
    'node_modules/prettier/bin/prettier.cjs',
    '--check',
    'scripts/audit/*.mjs',
    'scripts/cache-key.mjs',
    'tests/sheet-latency.test.ts'
  ])
  await run(process.execPath, [
    '--test',
    'scripts/audit/advisories.test.mjs',
    'scripts/audit/report.test.mjs'
  ])
})
await check('Spreadsheet performance', async () => {
  const text = await run(process.execPath, [
    'node_modules/vitest/vitest.mjs',
    'run',
    'tests/sheet-latency.test.ts',
    '--reporter=verbose',
    '--no-color'
  ])
  const match = text.match(/TAURIS_SHEET_METRICS (\[.*\])/)
  if (!match) throw Error('Spreadsheet benchmark did not produce metrics.')
  for (const sample of JSON.parse(match[1]))
    for (const [field, value] of Object.entries(sample)) {
      if (field.endsWith('Ms')) report.metrics['sheet' + sample.cells + ' ' + field] = value
    }
})
await check('Local workspace performance', async () => {
  const text = await run(shell, ['tauris.sh', 'test', 'perf'], { TAURIS_PERF_QUICK: '0' })
  let n = 0
  for (const match of text.matchAll(/^(.+?)\s+p50\s+[\d.]+ ms, p95\s+([\d.]+) ms/gm)) {
    report.metrics[match[1].trim() + ' p95Ms'] = Number(match[2])
    n++
  }
  if (!n) throw Error('No latency results were recorded.')
  return n + ' latency checks'
})
await check('Quality, unit, recovery, MCP and end-to-end tests', async () => {
  const text = await run(shell, browser ? ['tauris.sh', 'test'] : ['tauris.sh', 'test', 'quick'])
  const rust = [...text.matchAll(/test result: ok\. (\d+) passed/g)].reduce((sum, m) => sum + Number(m[1]), 0)
  return (
    (browser ? 'Full portable suite' : 'Quick suite only') +
    ' · ' +
    rust +
    ' Rust tests · ' +
    (text.match(/Tests\s+(\d+) passed/)?.[1] || '—') +
    ' frontend tests' +
    (browser ? ' · ' + (text.match(/(\d+) passed \([\d.]+[ms]/)?.[1] || '—') + ' browser tests' : '')
  )
})
const success = publish(dir, report)
console.log('\n' + (success ? 'Passed' : 'Needs attention') + ' · ' + join(dir, 'index.html'))
for (const check of report.checks.filter((c) => c.status !== 'pass'))
  console.log(check.status + ' · ' + check.name + ' · ' + check.detail)
if (!success) process.exitCode = 1
