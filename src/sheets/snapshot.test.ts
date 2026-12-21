import { expect, it } from 'vitest'
import { calculate } from './engine'
import { changed } from './operations'
import { snapshotValues } from './snapshot'
import type { Cells } from './model'

it('shares grid, save and export values only for the same immutable snapshot', () => {
  const cells: Cells = { A1: { raw: '12' }, B1: { raw: '=A1*2' } }
  const saved = snapshotValues(cells)
  expect(snapshotValues(cells)).toBe(saved)
  const edited = changed(cells, { A1: { raw: '4' } })
  const next = snapshotValues(edited)
  expect(next.B1).toBe(8)
  expect(next).not.toBe(saved)
  expect(snapshotValues(cells)).toBe(saved)
  expect(saved.B1).toBe(24)
  // Even a mixed style and data patch must invalidate the old snapshot.
  const mixed = changed(edited, { A1: { raw: '4', bold: true }, B1: { raw: '=A1+1' } })
  expect(snapshotValues(mixed).B1).toBe(5)
  expect(snapshotValues(edited)).toBe(next)
})

it('reuses results for styles, retaining exact keys for formatted blanks and undo', () => {
  const cells: Cells = { A1: { raw: '10' }, B1: { raw: '=A1+C1' } }
  const original = snapshotValues(cells)
  const styled = changed(cells, { B1: { ...cells.B1, format: 'currency' } })
  expect(snapshotValues(styled)).toBe(original)
  const blanks = changed(styled, { C1: { raw: '', bold: true } })
  expect(snapshotValues(blanks)).toEqual(calculate(blanks))
  expect(snapshotValues(blanks)).toEqual({ A1: 10, B1: 10, C1: '' })
  expect(snapshotValues(styled)).not.toHaveProperty('C1')
  const undone = changed(blanks, { C1: undefined })
  expect(snapshotValues(undone)).toEqual(original)
  expect(snapshotValues(blanks)).toHaveProperty('C1')
  const removed = changed(undone, { A1: undefined })
  expect(snapshotValues(removed)).toEqual({ B1: 0 })
})
