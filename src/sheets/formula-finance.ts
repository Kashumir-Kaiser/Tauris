import {
  PMT,
  PV,
  FV,
  NPER,
  IPMT,
  PPMT,
  ISPMT,
  CUMIPMT,
  CUMPRINC,
  EFFECT,
  NOMINAL,
  PDURATION,
  RRI,
  SLN,
  SYD,
  DB,
  DDB
} from '@formulajs/formulajs'
import { fail, finite } from './formula-parser'

type Sample = { x: number; y: number }

// Try the secant method near the user's estimate first. Flat slopes, bad
// guesses and discontinuities fall back to a bounded search for a bracket.
// Accept only a small residual, never just a tiny change in the candidate.
export function findRoot(
  evaluate: (x: number) => number,
  start: number,
  tolerance: number
): number | undefined {
  function sample(x: number): Sample | undefined {
    if (!Number.isFinite(x)) return
    const y = evaluate(x)
    if (Number.isFinite(y)) return { x, y }
  }
  const center = sample(start)
  if (center && Math.abs(center.y) <= tolerance) return center.x
  const scale = Math.max(1, Math.abs(start))
  let a = center,
    b = sample(start + scale * 1e-5)
  for (let i = 0; i < 32 && a && b; i++) {
    if (b.y === 0 || (Math.abs(b.y) <= tolerance && Math.abs(b.x - a.x) <= 1e-8 * Math.max(1, Math.abs(b.x))))
      return b.x
    if (a.y === b.y) break
    const next = b.x - (b.y * (b.x - a.x)) / (b.y - a.y)
    a = b
    b = sample(next)
  }
  function bisect(low: Sample, high: Sample) {
    for (let step = 0; step < 84; step++) {
      const mid = sample((low.x + high.x) / 2)
      if (!mid || mid.x === low.x || mid.x === high.x) break
      if (Math.abs(mid.y) <= tolerance) return mid.x
      if (Math.sign(mid.y) === Math.sign(low.y)) low = mid
      else high = mid
    }
  }
  const edges = [center, center]
  for (let i = 0; i < 60; i++) {
    const step = scale * 2 ** (i - 9)
    for (const side of [0, 1]) {
      const point = sample(start + (side === 0 ? step : -step))
      if (!point) continue
      // A tiny value far from the initial guess may be an asymptote (1/x).
      if (point.y === 0) return point.x
      const old = edges[side]
      edges[side] = point
      if (old && Math.sign(old.y) !== Math.sign(point.y)) {
        const found = bisect(old, point)
        if (found !== undefined) return found
      }
    }
  }
}

const supported = {
  PMT,
  PV,
  FV,
  NPER,
  IPMT,
  PPMT,
  ISPMT,
  CUMIPMT,
  CUMPRINC,
  EFFECT,
  NOMINAL,
  PDURATION,
  RRI,
  SLN,
  SYD,
  DB,
  DDB
}

function numericDomain(ok: boolean) {
  if (!ok) fail('#NUM!')
}
function scalar(group: number[]): number {
  if (group.length !== 1) fail()
  return group[0]
}
function periods(n: number) {
  numericDomain(Number.isSafeInteger(n) && n > 0 && n <= 50_000)
}

export function finance(name: string, groups: number[][], charge: (n: number) => void): number {
  if (name === 'NPV') {
    const rate = scalar(groups[0])
    numericDomain(rate > -1)
    return groups
      .slice(1)
      .flat()
      .reduce((acc, value, i) => acc + value / (1 + rate) ** (i + 1), 0)
  }
  if (name === 'FVSCHEDULE') {
    return groups[1].reduce((value, rate) => value * (1 + rate), scalar(groups[0]))
  }
  if (name === 'MIRR') {
    const flows = groups[0],
      debt = scalar(groups[1]),
      reinvest = scalar(groups[2])
    numericDomain(debt > -1 && reinvest > -1)
    let inflows = 0,
      outflows = 0
    for (const [i, amount] of flows.entries()) {
      if (amount < 0) outflows -= amount / (1 + debt) ** i
      else inflows += amount * (1 + reinvest) ** (flows.length - i - 1)
    }
    numericDomain(inflows > 0 && outflows > 0)
    return (inflows / outflows) ** (1 / (flows.length - 1)) - 1
  }
  if (name === 'IRR' || name === 'XIRR' || name === 'XNPV') {
    const offset = name === 'XNPV' ? 1 : 0
    const flows = groups[offset]
    const dates = name === 'IRR' ? null : groups[offset + 1]
    if (dates && dates.length !== flows.length) fail('#NUM!')
    const years = flows.map((_, i) => (dates ? (dates[i] - dates[0]) / 365 : i))
    numericDomain(years.every((t) => t >= 0))
    // XIRR in FormulaJS has an uncapped Newton loop. Solve in log(1+rate)
    // space instead, so trials never cross the singularity at -100%.
    const discounted = (logRate: number) => {
      charge(flows.length)
      let total = 0
      for (let i = 0; i < flows.length; i++) total += flows[i] * Math.exp(-logRate * years[i])
      return total
    }
    if (name === 'XNPV') {
      const rate = scalar(groups[0])
      numericDomain(rate > -1)
      return discounted(Math.log1p(rate))
    }
    numericDomain(flows.some((n) => n < 0) && flows.some((n) => n > 0) && years.some((t) => t > 0))
    const guess = groups[dates ? 2 : 1]
    const initial = guess ? scalar(guess) : 0.1
    numericDomain(initial > -1)
    const root = findRoot(discounted, Math.log1p(initial), 1e-9)
    if (root === undefined || Math.expm1(root) <= -1) fail('#NUM!')
    return Math.expm1(root)
  }
  const values = groups.map(scalar)
  if (name === 'RATE') {
    const [n, pmt, pv, fv = 0, type = 0, guess = 0.1] = values
    numericDomain(n > 0 && guess > -1 && (type === 0 || type === 1))
    numericDomain(Math.min(pmt, pv, fv) < 0 && Math.max(pmt, pv, fv) > 0)
    const root = findRoot(
      (r) => {
        charge(1)
        if (r <= -1) return NaN
        const logFactor = -n * Math.log1p(r)
        const annuity = r === 0 ? n : -Math.expm1(logFactor) / r
        return pv + pmt * (1 + r * type) * annuity + fv * Math.exp(logFactor)
      },
      guess,
      1e-9
    )
    if (root === undefined) fail('#NUM!')
    return root
  }
  if (name === 'CUMIPMT' || name === 'CUMPRINC') {
    const [, n, , first, last] = values
    periods(first)
    periods(last)
    numericDomain(first <= last && last <= n)
    charge(last - first + 1)
  }
  if (name === 'DB' || name === 'DDB' || name === 'SYD') {
    periods(values[3])
    charge(values[3])
  }
  if (name === 'IPMT' || name === 'PPMT') numericDomain(values[1] >= 1 && values[1] <= values[2])
  if (name === 'PMT' && values[1] === 0) fail('#DIV/0!')
  if (!Object.hasOwn(supported, name)) fail('#NAME?')
  const result = Reflect.apply(supported[name as keyof typeof supported], undefined, values)
  if (result instanceof Error) fail(result.message)
  return finite(result)
}
