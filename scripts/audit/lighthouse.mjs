import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { ReportGenerator } from 'lighthouse/report/generator/report-generator.js'

function median(values) {
  if (!values.every(Number.isFinite) || values.length !== 3) throw Error('Incomplete Lighthouse measurements')
  return [...values].sort((a, b) => a - b)[1]
}

export function evaluate(profile, samples) {
  const target = profile === 'desktop' ? 95 : 90
  const checks = [],
    metrics = {}
  function gate(label, value, ok, target, unit = '') {
    metrics[profile + label] = value
    checks.push({
      name: profile + ' · ' + label,
      status: ok ? 'pass' : 'fail',
      detail: value + unit + ' (target ' + target + ')'
    })
  }
  const category = (id) => Math.round(100 * median(samples.map((s) => s.categories[id].score)))
  const performance = category('performance')
  gate('Performance', performance, performance >= target, '≥ ' + target)
  for (const id of ['accessibility', 'best-practices']) {
    const score = category(id)
    gate(id, score, score === 100, '100')
  }
  // Keep the real score. Indexing a personal notebook is deliberately blocked.
  metrics[profile + 'SEO'] = category('seo')
  const failures = new Set()
  for (const s of samples) {
    for (const { id, weight } of s.categories.seo.auditRefs) {
      if (!weight || id === 'is-crawlable') continue
      const a = s.audits[id]
      if (a.scoreDisplayMode !== 'notApplicable' && a.score !== 1) failures.add(id)
    }
    if (s.audits['is-crawlable']?.score !== 0) failures.add('Missing indexing restriction')
  }
  checks.push({
    name: profile + ' · SEO',
    status: failures.size ? 'fail' : 'pass',
    detail:
      'Raw score ' +
      metrics[profile + 'SEO'] +
      '. ' +
      ([...failures].join(', ') || 'All applicable checks passed. Indexing intentionally disabled.')
  })
  for (const [name, id, max, unit] of [
    ['LCP', 'largest-contentful-paint', 2500, ' ms'],
    ['TBT', 'total-blocking-time', 200, ' ms'],
    ['CLS', 'cumulative-layout-shift', 0, '']
  ]) {
    const value = median(samples.map((s) => s.audits[id].numericValue))
    gate(name, Number(value.toFixed(name === 'CLS' ? 8 : 3)), value <= max, '≤ ' + max + unit, unit)
  }
  const warnings = [...new Set(samples.flatMap((s) => s.runWarnings || []))]
  if (warnings.length)
    checks.push({ name: profile + ' · test conditions', status: 'warn', detail: warnings.join(' ') })
  return { checks, metrics }
}

export async function auditLighthouse({ baseURL, executablePath, dir, profile, run }) {
  await mkdir(dir, { recursive: true })
  const samples = []
  for (let i = 1; i <= 3; i++) {
    const prefix = join(dir, profile + '-' + i)
    console.log('Lighthouse ' + profile + ' ' + i + '/3')
    const flags = [
      '--headless',
      '--disable-dev-shm-usage',
      '--disable-background-networking',
      '--disable-extensions'
    ]
    if (process.env.TAURIS_AUDIT_NO_SANDBOX === '1') flags.push('--no-sandbox')
    await run(
      process.execPath,
      [
        'scripts/audit/node_modules/lighthouse/cli/index.js',
        baseURL,
        '--quiet',
        '--no-enable-error-reporting',
        '--only-categories=performance,accessibility,best-practices,seo',
        '--chrome-flags=' + flags.join(' '),
        '--output=json',
        '--output-path=' + prefix + '.json',
        ...(profile === 'desktop' ? ['--preset=desktop'] : [])
      ],
      { CHROME_PATH: executablePath }
    )
    const result = JSON.parse(await readFile(prefix + '.json', 'utf8'))
    if (result.runtimeError) throw Error(result.runtimeError.message)
    await writeFile(prefix + '.html', ReportGenerator.generateReportHtml(result))
    samples.push(result)
  }
  return evaluate(profile, samples)
}
