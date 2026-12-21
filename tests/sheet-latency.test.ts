import { it, expect } from 'vitest'
import type { Cells } from '../src/sheets/model'
import { changed } from '../src/sheets/operations'
import { snapshotValues } from '../src/sheets/snapshot'

// Keep timings outside the default unit suite. Benchmarks include arithmetic,
// references and aggregates from an editable five-column financial model.
it('measures cold calculations, data edits, formatting and result reuse', () => {
  const results = []
  for (const rows of [100, 1000, 10000]) {
    const initial: number[] = [],
      edit: number[] = [],
      style: number[] = [],
      reuse: number[] = []
    const percentile = (times: number[], p = 0.95) =>
      Number(times.sort((a, b) => a - b)[Math.ceil(times.length * p) - 1].toFixed(3))
    for (let trial = -1; trial < 20; trial++) {
      // Fresh cell identities model an opened workbook. Only edits share cells.
      const original: Cells = {}
      for (let r = 1; r <= rows; r++) {
        original['A' + r] = { raw: String(r) }
        original['B' + r] = { raw: '=A' + r + '*2' }
        original['C' + r] = { raw: '=B' + r + '-A' + r }
        original['D' + r] = { raw: '=C' + r + '/4' }
        original['E' + r] = { raw: '=SUM(C' + r + ':D' + r + ')' }
      }
      const t0 = performance.now()
      const computed = snapshotValues(original)
      const t1 = performance.now()
      const amended = changed(original, { A1: { raw: String(100 + trial) } })
      const edited = snapshotValues(amended)
      const t2 = performance.now()
      const styled = changed(amended, { E1: { ...amended.E1, format: 'currency' } })
      const formatted = snapshotValues(styled)
      const t3 = performance.now()
      const saved = snapshotValues(styled)
      const t4 = performance.now()
      expect(computed['E' + rows]).toBe(rows * 1.25)
      expect(edited.E1).toBe((100 + trial) * 1.25)
      expect(saved).toBe(formatted)
      expect(saved).toBe(edited)
      if (trial < 0) continue
      initial.push(t1 - t0)
      edit.push(t2 - t1)
      style.push(t3 - t2)
      reuse.push(t4 - t3)
    }
    results.push({
      cells: rows * 5,
      formulas: rows * 4,
      calculateP50Ms: percentile(initial, 0.5),
      calculateP95Ms: percentile(initial),
      editP95Ms: percentile(edit),
      styleP95Ms: percentile(style),
      reuseP95Ms: percentile(reuse)
    })
  }
  console.log('TAURIS_SHEET_METRICS ' + JSON.stringify(results))
}, 240000)
