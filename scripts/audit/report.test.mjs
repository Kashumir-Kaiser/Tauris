import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, mkdtempSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { publish, compare } from './report.mjs'
import { evaluate } from './lighthouse.mjs'

test('report escapes diagnostics and only promotes an online successful baseline', () => {
  const dir = mkdtempSync(join(tmpdir(), 'tauris-report-'))
  const base = {
    environment: 'local',
    version: '0.3.1',
    timestamp: 'today',
    metrics: { readyMs: 100 },
    checks: [{ name: '<probe>', status: 'pass', detail: '<script>alert(0)</script>' }]
  }
  assert.ok(publish(dir, base))
  assert.ok(!readFileSync(join(dir, 'index.html'), 'utf8').includes('<script>'))
  const next = {
    ...base,
    timestamp: 'next',
    metrics: { readyMs: 180 },
    checks: [{ name: 'broken', status: 'fail', detail: 'missing' }]
  }
  assert.equal(publish(dir, next), false)
  assert.ok(compare(next, base)[0].regression)
  assert.deepEqual(compare({ ...next, environment: 'other' }, base), [])
  publish(dir, { ...base, timestamp: 'offline', offline: true })
  assert.equal(JSON.parse(readFileSync(join(dir, 'baseline.json'), 'utf8')).timestamp, 'today')
})
test('a slow outlier cannot skew the median and only the intentional noindex is exempt', () => {
  const fixture = () => ({
    categories: {
      performance: { score: 1 },
      accessibility: { score: 1 },
      'best-practices': { score: 1 },
      seo: {
        score: 0.7,
        auditRefs: [
          { id: 'is-crawlable', weight: 2 },
          { id: 'meta-description', weight: 1 }
        ]
      }
    },
    audits: {
      'is-crawlable': { score: 0 },
      'meta-description': { score: 1 },
      'largest-contentful-paint': { numericValue: 1200 },
      'total-blocking-time': { numericValue: 150 },
      'cumulative-layout-shift': { numericValue: 0 }
    }
  })
  const runs = [fixture(), fixture(), fixture()]
  runs[1].categories.performance.score = 0.1
  assert.ok(evaluate('desktop', runs).checks.every((c) => c.status === 'pass'))
  runs[0].audits['meta-description'].score = 0
  assert.ok(evaluate('desktop', runs).checks.some((c) => c.name.includes('SEO') && c.status === 'fail'))
})
