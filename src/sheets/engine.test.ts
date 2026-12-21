import { describe, expect, it } from 'vitest'
import { calculate, functions, isSafeFormula, solve, toExcelFormula } from './engine'
import { compile, compileCell } from './formula-parser'
import type { Cells } from './model'

function sheet(entries: Record<string, string | number>): Cells {
  return Object.fromEntries(Object.entries(entries).map(([id, value]) => [id, { raw: String(value) }]))
}
const values = (entries: Record<string, string | number>) => calculate(sheet(entries))

describe('formula evaluation', () => {
  it('retains only syntax for unchanged cells beyond the shared cache and rechecks mutable input', () => {
    const cells = sheet({ A1: 2, B1: '=A1+17' })
    const syntax = compileCell(cells.B1)
    expect(calculate(cells).B1).toBe(19)
    for (let i = 0; i < 2100; i++) compile('=B1+' + i)
    expect(compileCell(cells.B1)).toBe(syntax)
    expect(calculate({ ...cells, A1: { raw: '3' } }).B1).toBe(20)
    cells.B1.raw = '=A1*2'
    expect(calculate(cells).B1).toBe(4)
    cells.B1.raw = '=B1'
    expect(calculate(cells).B1).toBe('#CYCLE!')
    cells.B1.raw = '=' + '1+'.repeat(300) + '1'
    expect(calculate(cells).B1).toBe('#LIMIT!')
  })
  it('resolves forward references, absolute ranges, percentages, exponents and escaped strings', () => {
    const cells = sheet({
      C1: '=SUM($A1:B$2)*1.5e1%',
      A1: 1,
      A2: 2,
      B1: '=a1+2',
      B2: 4,
      C2: '=(2+3)*2^3-10/2',
      C3: '=IF(C1>=1;"He said ""OK""";1/0)&"!"',
      D1: '10%',
      D2: "'=B1",
      D3: 'TRUE',
      D4: '=A5+5'
    })
    expect(calculate(cells)).toMatchObject({
      C1: 1.5,
      C2: 35,
      C3: 'He said "OK"!',
      D1: 0.1,
      D2: '=B1',
      D3: true,
      D4: 5
    })
    cells.A1.raw = '11'
    expect(calculate(cells).C1).toBe(4.5)
  })
  it('propagates errors and evaluates only selected branches', () => {
    expect(
      values({
        A1: '=A2',
        A2: '=A1+3',
        A3: '=SUM(A1:A2)',
        A4: '=IF(FALSE,A4,99)',
        B1: '=1/0',
        B2: '=B1+1',
        B3: '=IFERROR(B1,"na")',
        B4: '=IF(AND(2<3,NOT(FALSE)),0,1/0)',
        C1: '=SQRT(-1)',
        C2: '="hello"+2',
        C3: '=ZZ1',
        C4: '=X_NOT_REAL(2)',
        C5: '=1+',
        D1: '=SUM(1,"text",2)',
        D2: '=IFERROR(SQRT(-1),42)'
      })
    ).toMatchObject({
      A1: '#CYCLE!',
      A2: '#CYCLE!',
      A3: '#CYCLE!',
      A4: 99,
      B1: '#DIV/0!',
      B2: '#DIV/0!',
      B3: 'na',
      B4: 0,
      C1: '#NUM!',
      C2: '#VALUE!',
      C3: '#REF!',
      C4: '#NAME?',
      C5: '#ERROR!',
      D1: 3,
      D2: 42
    })
  })
  it('supports statistics, conditional aggregation and two-dimensional lookup tables', () => {
    const result = values({
      A1: 'Blue',
      A2: 'Green',
      A3: 'Blue',
      B1: 10,
      B2: 20,
      B3: 30,
      C1: 1,
      C2: 2,
      C3: 3,
      D1: '=SUMIF(A1:A3,"blue",B1:B3)',
      D2: '=COUNTIFS(B1:B3,">10",A1:A3,"Blue")',
      D3: '=SUMIFS(B1:B3,A1:A3,"blue",C1:C3,">=2")',
      D4: '=AVERAGEIF(B1:B3,"<>20")',
      D5: '=STDEV.S(B1:B3)',
      D6: '=VAR.P(B1:B3)',
      D7: '=SUMPRODUCT(B1:B3,C1:C3)',
      E1: '=VLOOKUP("green",A1:C3,2,FALSE)',
      E2: '=HLOOKUP(10,A1:C3,3,FALSE)',
      E3: '=INDEX(A1:C3,MATCH("Green",A1:A3,0),3)',
      E4: '=XLOOKUP(30,B1:B3,A1:A3)',
      E5: '=MATCH("orange",A1:A3,0)',
      E6: '=XLOOKUP(12,B1:B3,A1:A3,"unknown")',
      E7: '=INDEX(A1:B2,3,1)'
    })
    expect(result).toMatchObject({
      D1: 40,
      D2: 1,
      D3: 30,
      D4: 20,
      D5: 10,
      D7: 140,
      E1: 20,
      E2: 30,
      E3: 2,
      E4: 'Blue',
      E5: '#N/A',
      E6: 'unknown',
      E7: '#REF!'
    })
    expect(result.D6).toBeCloseTo(200 / 3)
  })
  it('keeps calendar dates independent from the local timezone', () => {
    expect(
      values({
        A1: '2024-01-31',
        A2: '=EDATE(A1,1)',
        A3: '=DAYS(A2,A1)',
        A4: '=DATE(2023,12,32)',
        A5: '=EOMONTH(A4,1)',
        A6: '=YEAR(A4)+MONTH(A4)',
        A7: '=DAYS("2024-02-31",A1)'
      })
    ).toMatchObject({ A2: '2024-02-29', A3: 29, A4: '2024-01-01', A5: '2024-02-29', A6: 2025, A7: '#VALUE!' })
  })
  it('rounds cash values symmetrically and supports negative digit counts', () => {
    expect(
      values({ A1: '=ROUND(-1.005,2)', A2: '=ROUNDUP(-121,-1)', A3: '=ROUNDDOWN(1271,-2)', A4: '=MOD(-1,3)' })
    ).toEqual({ A1: -1.01, A2: -130, A3: 1200, A4: 2 })
  })
})

describe('finance', () => {
  it('balances loan principal and interest and recovers the original terms', () => {
    const loan = values({
      A1: 200000,
      A2: '6%',
      A3: 360,
      B1: '=PMT(A2/12,A3,A1)',
      B2: '=IPMT(A2/12,1,A3,A1)',
      B3: '=PPMT(A2/12,1,A3,A1)',
      B4: '=RATE(A3,B1,A1)*12',
      B5: '=NPER(A2/12,B1,A1)',
      B6: '=PV(A2/12,A3,B1)',
      B7: '=FV(A2/12,A3,B1,A1)',
      B8: '=CUMPRINC(A2/12,A3,A1,1,A3,0)',
      B9: '=CUMIPMT(A2/12,A3,A1,1,A3,0)',
      B10: '=PMT(0,12,1200)'
    })
    expect(loan.B1).toBeCloseTo(-1199.10105, 4)
    expect(loan.B2).toBeCloseTo(-1000)
    expect(loan.B3).toBeCloseTo(-199.10105, 4)
    expect(loan.B4).toBeCloseTo(0.06, 8)
    expect(loan.B5).toBeCloseTo(360)
    expect(loan.B6).toBeCloseTo(200000)
    expect(loan.B7).toBeCloseTo(0)
    expect(loan.B8).toBeCloseTo(-200000)
    expect(loan.B9).toBeCloseTo(-231676.38, 2)
    expect(loan.B10).toBe(-100)
  })
  it('distinguishes dated and periodic cash flows and the initial outlay', () => {
    const flow = values({
      A1: -10000,
      A2: 2750,
      A3: 4250,
      A4: 3250,
      A5: 2750,
      B1: '2008-01-01',
      B2: '2008-03-01',
      B3: '2008-10-30',
      B4: '2009-02-15',
      B5: '2009-04-01',
      C1: '=XNPV(9%,A1:A5,B1:B5)',
      C2: '=XIRR(A1:A5,B1:B5)',
      C3: '=XNPV(C2,A1:A5,B1:B5)',
      C4: '=IRR(A1:A5)',
      C5: '=A1+NPV(C4,A2:A5)',
      C6: '=NPV(10%,110,121)',
      D1: -100,
      D2: 100,
      D3: -10,
      D4: 20,
      D5: '=MIRR(D1:D4,10%,12%)'
    })
    expect(flow.C1).toBeCloseTo(2086.6476, 3)
    expect(flow.C2).toBeCloseTo(0.373362535, 8)
    expect(flow.C3).toBeCloseTo(0, 6)
    expect(flow.C4).toBeGreaterThan(0)
    expect(flow.C5).toBeCloseTo(0, 6)
    expect(flow.C6).toBeCloseTo(200)
    expect(flow.D5).toBeCloseTo(((100 * 1.12 ** 2 + 20) / (100 + 10 / 1.1 ** 2)) ** (1 / 3) - 1, 9)
  })
  it('checks depreciation, compounding and invalid cash-flow scenarios', () => {
    const result = values({
      A1: '=SLN(30000,7500,10)',
      A2: '=DDB(2400,300,10,1)',
      A3: '=SYD(30000,7500,10,1)',
      A4: '=DB(1000000,100000,6,1,7)',
      A5: '=NOMINAL(EFFECT(12%,12),12)',
      B1: 1,
      B2: 2,
      B3: '=IRR(B1:B2)',
      B4: '=XIRR(B1:B2,B1:B1)',
      B5: '=IPMT(5%,13,12,2000)',
      B6: '=PMT(5%,0,1000)',
      B7: '=RATE(12,100,300)'
    })
    expect(result).toMatchObject({
      A1: 2250,
      A2: 480,
      B3: '#NUM!',
      B4: '#NUM!',
      B5: '#NUM!',
      B6: '#DIV/0!',
      B7: '#NUM!'
    })
    expect(result.A3).toBeCloseTo(4090.909)
    expect(result.A4).toBeCloseTo(186083.333)
    expect(result.A5).toBeCloseTo(0.12)
  })
})

describe('goal seek', () => {
  it('uses only trial values and recalculates shared dependencies and ranges', () => {
    const cells = sheet({ A1: 2, A2: '=A1*2', A3: '=A2+A1', A4: '=SUM(A1:A3)^2' })
    const solution = solve(cells, 'a4', 324, '$A$1')
    expect(solution.input).toBeCloseTo(3, 7)
    expect(solution.result).toBeCloseTo(324, 6)
    expect(cells.A1.raw).toBe('2')
    expect(calculate(cells).A4).toBe(144)
    expect(solve(sheet({ B1: '=A1^2' }), 'B1', 25, 'A1').input).toBeCloseTo(5, 6)
  })
  it('rejects invalid choices, discontinuities and impossible goals', () => {
    const cells = sheet({ A1: 1, A2: '=A1^2+1', A3: '=1/A1', A4: '=IF(A1>0,1,-1)', A5: '=12' })
    expect(() => solve(cells, 'A1', 0, 'B1')).toThrow(/formula/i)
    expect(() => solve(cells, 'A3', 0, 'A2')).toThrow(/input/i)
    expect(() => solve(cells, 'A2', 0, 'A1')).toThrow(/solution/i)
    expect(() => solve(cells, 'A3', 0, 'A1')).toThrow(/solution/i)
    expect(() => solve(cells, 'A4', 0, 'A1')).toThrow(/solution/i)
    expect(() => solve(cells, 'A5', 12, 'A1')).toThrow(/depend/i)
    expect(() => solve(cells, 'A2', Infinity, 'A1')).toThrow(/finite/i)
    expect(() => solve(cells, 'A2', 10, 'CW1')).toThrow(/address/i)
  })
})

describe('bounded parsing and export', () => {
  it('evaluates long forward chains and still detects cycles between batches', () => {
    const cells: Cells = {}
    for (let i = 1; i < 10000; i++) cells['A' + i] = { raw: '=A' + (i + 1) + '+1' }
    cells.A10000 = { raw: '1' }
    expect(calculate(cells).A1).toBe(10000)
    cells.A10000 = { raw: '=A1' }
    expect(calculate(cells).A1).toBe('#CYCLE!')
  })
  it('only exports validated expressions and keeps quoted delimiters intact', () => {
    expect(toExcelFormula('=IF(A1>0;"A;B";"")')).toBe('IF(A1>0,"A;B","")')
    for (const raw of [
      '=window.alert(1)',
      '=IF(TRUE,1,WEBSERVICE("x"))',
      '=A1!B2',
      '=A1[0]',
      '=constructor(1)',
      '=1+1;2',
      '=INDIRECT("A1")',
      '=SUM($AA$10001)'
    ]) {
      expect(isSafeFormula(raw)).toBe(false)
      expect(toExcelFormula(raw)).toBeUndefined()
    }
    expect(functions.filter((fn) => fn.category === 'Finance').length).toBeGreaterThanOrEqual(24)
    expect(new Set(functions.map((fn) => fn.name)).size).toBe(functions.length)
  })
  it('caps nesting, ranges, text expansion and iteration-based functions', () => {
    expect(
      values({
        A1: '=SUM(A1:CV10000)',
        A2: '=REPT("a",1e50)',
        A3: '=DDB(100,0,1e20,1e20)',
        A4: '=CUMIPMT(5%,1e20,100,1,1e20,0)',
        A5: '=' + '('.repeat(500) + '1' + ')'.repeat(500),
        CV10000: '=2^8'
      })
    ).toEqual({ A1: '#LIMIT!', A2: '#LIMIT!', A3: '#NUM!', A4: '#NUM!', A5: '#LIMIT!', CV10000: 256 })
  })
})
