import { describe, expect, it } from 'vitest'
import { address, position, type Sheet } from './model'
import { box, changed, fill, reconcile, shifted, sortSelection } from './operations'
import { calculate } from './engine'

const sheet: Sheet = {
  id: 's',
  title: 'Working forecast',
  deadline_title: null,
  deadline_id: null,
  revision: 1,
  updated_at: '',
  widths: { 0: 140 },
  cells: {
    A1: { raw: 'Income', bold: true },
    B1: { raw: 'Year' },
    A2: { raw: '3' },
    A3: { raw: '2' },
    B2: { raw: '=A2*$A$3', format: 'currency' }
  }
}

describe('sheet edits', () => {
  it('keeps quoted text and absolute addresses fixed during fill and copy', () => {
    expect(shifted({ raw: '=IF(A2>$B3,LOG10(C$1),"A2")' }, 3, 1)?.raw).toBe('=IF(B5>$B6,LOG10(D$1),"A2")')
    const b = box(position('B2'), position('B3'))
    const after = changed(sheet.cells, fill(sheet.cells, b, true))
    expect(after.B3).toEqual({ raw: '=A3*$A$3', format: 'currency' })
    expect(calculate(after).B3).toBe(4)
    expect(sheet.cells.B3).toBeUndefined()
    expect(() => shifted({ raw: '=A1' }, -1, 0)).toThrow()
    expect(address(9999, 99)).toBe('CV10000')
  })
  it('sorts just the selected rows and moves formula references with their row', () => {
    const b = box(position('B3'), position('A1'))
    const after = changed(sheet.cells, sortSelection(sheet.cells, calculate(sheet.cells), b, true, true))
    expect(after.A1).toEqual(sheet.cells.A1)
    expect(after.A2.raw).toBe('2')
    expect(after.B3.raw).toBe('=A3*$A$3')
    expect(after.B2).toBeUndefined()
  })
  it('merges independent edits even if serialized cell fields came back in a different order', () => {
    const mine = { ...sheet, cells: changed(sheet.cells, { B2: { raw: '=A2+2' } }) }
    const theirs = {
      ...sheet,
      title: 'New title',
      revision: 2,
      cells: changed(sheet.cells, { A3: undefined, B2: { format: 'currency', raw: '=A2*$A$3' } })
    }
    const merged = reconcile(sheet, mine, theirs)
    expect(merged.title).toBe('New title')
    expect(merged.revision).toBe(2)
    expect(merged.cells.B2.raw).toBe('=A2+2')
    expect(merged.cells.A3).toBeUndefined()
    expect(() =>
      reconcile(sheet, mine, { ...theirs, cells: changed(theirs.cells, { B2: undefined }) })
    ).toThrow(/B2/)
    expect(() => reconcile(sheet, { ...mine, title: 'Local title' }, theirs)).toThrow(/name/)
  })
})
