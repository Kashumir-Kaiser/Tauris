import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { auditAdvisories } from './advisories.mjs'

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'Tauris audit '))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const dir = join(root, 'reports')
  writeFileSync(join(root, 'package-lock.json'), '{}')
  mkdirSync(join(root, 'src-tauri'))
  writeFileSync(
    join(root, 'src-tauri', 'Cargo.lock'),
    `version = 4
[[package]]
name = "private-project"
version = "0.0.1"
[[package]]
name = "example"
version = "1.0.0+patch"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "private-package"
version = "1.0.0"
source = "registry+https://internal.example.com"
`.replaceAll('\n', '\r\n')
  )
  const npm = async () => ({
    auditReportVersion: 2,
    metadata: { vulnerabilities: { total: 0 } },
    vulnerabilities: {}
  })
  const osv = async () => ({ results: [{}] })
  const run = (adapters = {}, offline = false) =>
    auditAdvisories({ dir, offline }, { root, npm, osv, ...adapters })
  return { root, dir, run }
}

test('OSV gets only public crate versions and classifies maintenance by advisory metadata', async (t) => {
  const { run } = fixture(t)
  const { checks, metrics } = await run({
    osv: async (endpoint, payload) => {
      if (endpoint === 'querybatch') {
        assert.deepEqual(payload, {
          queries: [{ package: { ecosystem: 'crates.io', name: 'example' }, version: '1.0.0+patch' }]
        })
        return { results: [{ vulns: [{ id: 'maintenance' }, { id: 'removed' }] }] }
      }
      if (endpoint === 'vulns/removed') return { id: 'removed', withdrawn: '2026-01-01' }
      return {
        id: 'maintenance',
        affected: [{ package: { name: 'example' }, database_specific: { informational: 'unmaintained' } }]
      }
    }
  })
  assert.equal(checks.at(-1).status, 'warn')
  assert.equal(metrics.rustAffected, 1)
  assert.equal(metrics.rustBlocking, 0)
})

test('reports every lockfile and preserves blocking findings in offline and degraded audits', async (t) => {
  const { root, dir, run } = fixture(t)
  const toolDir = join(root, 'scripts', 'audit')
  mkdirSync(toolDir, { recursive: true })
  writeFileSync(join(toolDir, 'package-lock.json'), '{}')
  const { checks, metrics } = await run({
    npm: async (cwd, prod) => ({
      auditReportVersion: 2,
      metadata: { vulnerabilities: { total: 1 } },
      vulnerabilities: {
        sample: { severity: cwd === toolDir ? 'low' : prod ? 'critical' : 'high', via: ['sample'] }
      }
    }),
    osv: async (endpoint, data) => {
      if (endpoint === 'querybatch')
        return {
          results: [data.queries[0].page_token ? { vulns: [{ id: 'alert' }] } : { next_page_token: 'more' }]
        }
      return {
        id: 'alert',
        summary: 'unmaintained does not imply safe',
        affected: [{ package: { name: 'example' } }]
      }
    }
  })
  assert.deepEqual(
    checks.map((c) => c.status),
    ['fail', 'fail', 'warn', 'fail']
  )
  assert.equal(metrics.rustBlocking, 1)
  const cache = join(dir, '.advisory-cache', 'rust.json')
  const cached = JSON.parse(readFileSync(cache))
  cached.checkedAt = new Date(Date.now() - 8 * 86_400_000).toISOString()
  writeFileSync(cache, JSON.stringify(cached))
  let requests = 0
  const outage = async () => {
    requests++
    throw new Error('private diagnostic')
  }
  const offline = await run({ npm: outage, osv: outage }, true)
  assert.equal(requests, 0)
  assert.deepEqual(
    offline.checks.map((c) => c.status),
    ['fail', 'fail', 'warn', 'fail']
  )
  assert.match(offline.checks.at(-1).detail, /stale cache 192h old/)
  const fallback = await run({ npm: outage, osv: outage })
  assert.equal(requests, 4)
  assert.match(fallback.checks.at(-1).detail, /refresh failed/)
  assert.equal(fallback.checks.at(-1).status, 'fail')
  assert.doesNotMatch(readFileSync(join(dir, 'advisories.json'), 'utf8'), /private diagnostic/)
})

test('changed locks, corrupt caches, incomplete responses and outages never produce a clean check', async (t) => {
  const { run, dir, root } = fixture(t)
  const empty = await run({ npm: async () => ({ error: {} }), osv: async () => ({ results: [] }) })
  assert.deepEqual(
    empty.checks.map((c) => c.status),
    ['fail', 'fail', 'fail']
  )
  const valid = await run()
  assert.ok(valid.checks.every((c) => c.status === 'pass'))
  writeFileSync(join(root, 'package-lock.json'), '{"changed":true}')
  writeFileSync(join(dir, '.advisory-cache', 'rust.json'), '{')
  const offline = await run({}, true)
  assert.ok(offline.checks.every((c) => c.status === 'warn' && /no matching cache/.test(c.detail)))
  assert.deepEqual(offline.metrics, {})
})
