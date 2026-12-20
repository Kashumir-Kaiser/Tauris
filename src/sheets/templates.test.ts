import { describe, expect, it } from 'vitest'
import { calculate, solve } from './engine'
import { position } from './model'
import { templates } from './templates'

const sheet = (title: string) => templates.find((t) => t.title === title)!.create().cells

describe('finance starter sheets', () => {
  it.each(templates)('$title creates a fresh, fully calculated example', ({ create }) => {
    const { cells, widths } = create()
    const values = calculate(cells)
    for (const [id, cell] of Object.entries(cells)) {
      const width = widths[position(id).col]
      expect(width).toBeGreaterThanOrEqual(56)
      expect(width).toBeLessThanOrEqual(480)
      if (cell.raw.startsWith('=')) {
        expect(Number.isFinite(values[id]), id + ' ' + cell.raw + ' returned ' + values[id]).toBe(true)
      }
    }
    expect(cells.A1.bold).toBe(true)
    cells.A1.raw = 'Edited'
    widths[0] = 70
    const fresh = create()
    expect(fresh.cells.A1.raw).not.toEqual('Edited')
    expect(fresh.widths[0]).not.toBe(70)
  })

  it('amortizes principal and reconciles interest with total repayment', () => {
    const cells = sheet('Loan calculator')
    const loan = calculate(cells)
    expect(loan.B7).toBeCloseTo(103.27971565, 6)
    expect(loan.C12).toBeCloseTo(6)
    expect(loan.D24).toBeCloseTo(1200)
    expect(loan.C24).toBeCloseTo(39.35658778, 6)
    expect(loan.B8).toBeCloseTo(Number(loan.C24))
    expect(loan.E23).toBe(0)

    cells.B4.raw = '0'
    cells.B5.raw = '6'
    const shorter = calculate(cells)
    expect(shorter.B7).toBeCloseTo(200)
    expect(shorter.E17).toBe(0)
    expect(shorter.D18).toBe(0)
    expect(shorter.C24).toBe(0)
  })

  it('solves the Find X example written in the loan sheet', () => {
    const cells = templates[0].create().cells
    const { input, result } = solve(cells, cells.E3.raw, Number(cells.E4.raw), cells.E5.raw)
    expect(input).toBeCloseTo(1161.89320668, 2)
    expect(result).toBeCloseTo(100, 4)
    cells.B3.raw = String(input)
    expect(calculate(cells).B7).toBeCloseTo(100, 4)
  })

  it('carries cash forward, keeping equipment separate from operating expenses', () => {
    const cells = sheet('Cash flow')
    const flow = calculate(cells)
    expect(flow.C7).toBe(770)
    expect(flow.D7).toBe(1070)
    expect(flow.D9).toBeCloseTo(945)
    expect(flow.D17).toBeCloseTo(308.75)
    expect(flow.D20).toBeCloseTo(1128.75)
    expect(flow.F20).toBeCloseTo(1854.334375)
    cells.B3.raw = '0'
    expect(calculate(cells).F20).toBeCloseTo(1645)
  })

  it('discounts future cash flows only and uses the initial outlay in IRR', () => {
    const cells = sheet('Investment analysis')
    const values = calculate(cells)
    expect(values.B11).toBeCloseTo(109.890374, 5)
    expect(values.B12).toBeCloseTo(0.12655533, 6)
    expect(values.B13).toBeCloseTo(0.35)
    expect(values.B14).toBe(350)
    expect(values.B15).toBeCloseTo(1.10989037, 6)
    cells.B3.raw = '0'
    expect(calculate(cells).B11).toBe(350)
  })

  it('reports overspending as negative variance and calculates actual savings', () => {
    const cells = sheet('Budget vs actual')
    const budget = calculate(cells)
    expect(budget.D5).toBe(-15)
    expect(budget.B11).toBe(1300)
    expect(budget.C11).toBe(1265)
    expect(budget.D11).toBe(35)
    expect(budget.C15).toBe(360)
    expect(budget.C16).toBeCloseTo(360 / 1625)
    cells.B5.raw = '0'
    expect(calculate(cells).E5).toBe('N/A')
  })

  it('rounds required sales up to whole units and flags nonpositive margins', () => {
    const cells = sheet('Break-even analysis')
    const results = calculate(cells)
    expect(results.B11).toBe(23)
    expect(results.B12).toBe(41)
    expect(results.E15).toBe(-30)
    expect(results.E16).toBe(135)
    cells.B3.raw = cells.B4.raw
    expect(calculate(cells).B11).toBe('Unreachable')
  })
})
