import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const escape = (value) =>
  String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
const number = (value) =>
  value.toLocaleString('en-US', { maximumFractionDigits: value > 0 && value < 0.001 ? 8 : 3 })

function detail(text) {
  // Keep links inside the generated report and escape all diagnostic text.
  return escape(text).replace(/accessibility\/[a-z0-9-]+\.json$/, (file) => `<a href="${file}">Details</a>`)
}

// Compare like-for-like hosts. Raw clocks jitter much more than bundle sizes.
export function compare(current, previous) {
  if (!previous || previous.environment !== current.environment) return []
  const result = []
  for (const [name, value] of Object.entries(current.metrics)) {
    const base = previous.metrics[name]
    if (!Number.isFinite(base) || !Number.isFinite(value) || value === base) continue
    let regression = false
    if (name.endsWith('Bytes')) regression = value > base * 1.1 + 16384
    else if (/Ms$|LCP$|TBT$/.test(name)) regression = value > base * 1.25 + 5
    else if (/Performance$|accessibility$|best-practices$/.test(name)) regression = value < base - 3
    else if (name.endsWith('Blocking')) regression = value > base
    else if (name.endsWith('CLS')) regression = value > base
    result.push({ name, previous: base, current: value, regression })
  }
  return result
}

function html(report, deltas, links) {
  const fail = report.checks.filter((c) => c.status === 'fail').length
  const warn = report.checks.filter((c) => c.status === 'warn').length
  const rank = { fail: 0, warn: 1, pass: 2 }
  const ordered = report.checks.slice().sort((a, b) => rank[a.status] - rank[b.status])
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="robots" content="noindex,nofollow">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>Tauris · Local audit</title>
<style>
:root{color-scheme:light dark;--ok:#186343;--warn:#854900;--fail:#a52828;--line:#cdd9d1}
@media(prefers-color-scheme:dark){:root{--ok:#90d9b9;--warn:#f3c67e;--fail:#ffa99f;--line:#46544c}}
body{max-width:980px;margin:36px auto;padding:0 18px;font:15px/1.55 system-ui,sans-serif}
h1,h2{letter-spacing:-.035em}h1{margin:0}h2{font-size:20px;margin:28px 0 8px}p{margin:6px 0}
small{font-size:13px}table{width:100%;border-collapse:collapse;text-align:left;font-size:14px}
th,td{padding:8px;border-bottom:1px solid var(--line);vertical-align:top;overflow-wrap:anywhere}
td:first-child{font-weight:600}a,.pass{color:var(--ok)}.warn{color:var(--warn)}.fail{color:var(--fail)}
nav{display:flex;flex-wrap:wrap;gap:8px 18px;margin:20px 0}.metrics td:not(:first-child){text-align:right;font-variant-numeric:tabular-nums}
</style></head><body><main><small>Tauris ${escape(report.version)} · ${escape(report.timestamp)} · ${report.offline ? 'offline' : 'online advisory checks'}</small>
<h1>Local audit</h1><p>${report.checks.length - fail - warn} passed · ${fail} failed · ${warn} warnings</p>
<p>${escape(report.environment)} · Median of three Lighthouse runs per device on the local web host.</p>
<nav>${links.map(([path, title]) => `<a href="${escape(path)}">${escape(title)}</a>`).join('')}</nav>
<h2>Findings</h2><table><thead><tr><th>Result</th><th>Check</th><th>Details</th></tr></thead><tbody>
${ordered.map((c) => `<tr><td class="${c.status}">${c.status}</td><td>${escape(c.name)}</td><td>${detail(c.detail)}</td></tr>`).join('')}
</tbody></table><h2>Measurements</h2><p>${report.baseline ? 'Compared with ' + escape(report.baseline) : 'No prior successful run for this environment.'}</p>
<table class="metrics"><thead><tr><th>Metric</th><th>Current</th><th>Previous</th></tr></thead><tbody>
${Object.entries(report.metrics)
  .map(([k, v]) => {
    const diff = deltas.find((row) => row.name === k)
    return `<tr class="${diff?.regression ? 'warn' : ''}"><th scope="row">${escape(k)}</th><td>${number(v)}</td><td>${diff ? number(diff.previous) : report.baseline ? '—' : 'n/a'}</td></tr>`
  })
  .join('')}
</tbody></table></main></body></html>`
}

export function publish(dir, report) {
  const path = join(dir, 'baseline.json')
  const prior = existsSync(path) ? JSON.parse(readFileSync(path, 'utf8')) : undefined
  const deltas = compare(report, prior)
  report.baseline = prior?.environment === report.environment ? prior?.timestamp : null
  for (const row of deltas.filter((d) => d.regression)) {
    report.checks.push({
      name: 'Regression · ' + row.name,
      status: 'warn',
      detail: number(row.previous) + ' → ' + number(row.current)
    })
  }
  const save = (file, data) => {
    const tmp = join(dir, file + '.tmp')
    writeFileSync(tmp, typeof data === 'string' ? data : JSON.stringify(data, null, 2) + '\n')
    renameSync(tmp, join(dir, file))
  }
  const links = [
    ['results.json', 'Results'],
    ['regressions.json', 'Changes'],
    ['advisories.json', 'Dependencies'],
    ['accessibility/', 'Accessibility']
  ]
  for (const profile of ['desktop', 'mobile'])
    for (let i = 1; i <= 3; i++) links.push(['lighthouse/' + profile + '-' + i + '.html', profile + ' ' + i])
  const success = report.checks.every((c) => c.status !== 'fail')
  save('regressions.json', { baseline: report.baseline, measurements: deltas })
  save('results.json', report)
  save(
    'index.html',
    html(
      report,
      deltas,
      links.filter(([f]) => existsSync(join(dir, f)))
    )
  )
  if (success && !report.offline && !report.checks.some((c) => c.detail.includes('refresh failed')))
    save('baseline.json', report)
  return success
}
