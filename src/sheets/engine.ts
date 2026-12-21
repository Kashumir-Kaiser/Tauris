import { cellLimit, type Cells } from './model'
import { signature } from './formula-catalog'
import { findRoot } from './formula-finance'
import {
  compile,
  compileCell,
  fail,
  Fault,
  finite,
  position,
  rectangle,
  type Expression,
  type Scalar
} from './formula-parser'
import { binary, literal, number, run, scalar, truth, type Argument, type Range } from './formula-values'

export { functions } from './formula-catalog'

function checked(name: string, count: number) {
  const fn = signature(name)
  if (!fn) fail('#NAME?')
  if (count < fn.min || count > fn.max) fail()
  return fn
}

// Check the whole tree for imports/exports, including branches IF would skip.
export function isSafeFormula(raw: string): boolean {
  try {
    const stack = [compile(raw)]
    while (stack.length) {
      const node = stack.pop()!
      switch (node.kind) {
        case 'call':
          checked(node.name, node.args.length)
          stack.push(...node.args)
          break
        case 'binary':
          stack.push(node.left, node.right)
          break
        case 'unary':
          stack.push(node.value)
          break
      }
    }
    return true
  } catch {
    return false
  }
}

export function toExcelFormula(raw: string): string | undefined {
  if (!isSafeFormula(raw)) return
  return raw
    .trim()
    .slice(1)
    .replace(/"(?:""|[^"])*"|;/g, (token) => (token === ';' ? ',' : token))
}

function fault(error: unknown): Fault {
  return error instanceof Fault ? error : new Fault('#ERROR!')
}

function budget(max: number) {
  return (cost: number) => {
    max -= cost
    if (max < 0) fail('#LIMIT!')
  }
}

type Memo = Map<string, Scalar | Fault>

// Resume a deep dependency chain in batches rather than overflowing the JS
// stack. Only actually visited references participate (including lazy IFs).
class Pending {
  constructor(readonly path: string[]) {}
}

// Each pass resolves only the requested cells. Formula syntax is reusable,
// but all values and ranges belong to a single snapshot of the workbook.
function evaluator(
  cells: Cells,
  charge: (cost: number) => void,
  variable?: string,
  input?: number,
  constant?: Memo
) {
  const memo: Memo = new Map()
  const ranges = new Map<string, Range>()
  const active = new Set<string>()
  const suspended = new Set<string>()
  const expressions = new Map<string, Scalar>()
  // A counter marks all callers of the variable, including cached subexpressions.
  let changing = 0
  let cachedItems = 0
  function read(id: string): Scalar {
    if (id === variable) {
      changing++
      return input!
    }
    if (active.has(id) || suspended.has(id)) fail('#CYCLE!')
    const saved = memo.get(id)
    if (saved !== undefined && constant) changing++
    const cached = saved ?? constant?.get(id)
    if (cached instanceof Fault) throw cached
    if (cached !== undefined) return cached
    const cell = cells[id]
    const raw = cell?.raw
    if (!raw) return ''
    if (active.size >= 64) throw new Pending([...active, id])
    const before = changing
    active.add(id)
    let value: Scalar | Fault
    try {
      if (raw.trimStart().startsWith('=')) {
        value = expressions.get(raw) ?? scalar(visit(compileCell(cell), 0))
        // Identical same-sheet formulas share the same absolute dependencies.
        if (!variable && typeof value !== 'string') expressions.set(raw, value)
      } else value = literal(raw)
    } catch (error) {
      if (error instanceof Pending) throw error
      value = fault(error)
    } finally {
      active.delete(id)
    }
    const cache = constant && before === changing ? constant : memo
    cache.set(id, value)
    if (value instanceof Fault) throw value
    return value
  }
  function visit(node: Expression, depth: number): Argument {
    if (depth > 160) fail('#LIMIT!')
    charge(1)
    const next = (child: Expression) => visit(child, depth + 1)
    let result: Argument
    switch (node.kind) {
      case 'literal':
        result = node.value
        break
      case 'ref':
        result = read(node.id)
        break
      case 'range': {
        const key = node.start + ':' + node.end
        const saved = ranges.get(key)
        if (saved) {
          charge(saved.values.length)
          return saved
        }
        const rect = rectangle(node.start, node.end)
        charge(rect.size)
        const values: Scalar[] = []
        for (let i = 0; i < rect.size; i++) values.push(read(rect.cell(i)))
        const range = { values, width: rect.width, height: rect.height }
        // In Find X, cached ranges must never hide a dependency on the input.
        if (!variable && cachedItems + rect.size <= 100000) {
          ranges.set(key, range)
          cachedItems += rect.size
        }
        return range
      }
      case 'unary': {
        const n = number(next(node.value))
        result = node.op === '-' ? -n : node.op === '%' ? n / 100 : n
        break
      }
      case 'binary':
        result = binary(node.op, scalar(next(node.left)), scalar(next(node.right)))
        break
      case 'call': {
        const args = node.args
        const { name, category } = checked(node.name, args.length)
        if (name === 'IF') {
          return truth(next(args[0])) ? next(args[1]) : args[2] ? next(args[2]) : false
        }
        if (name === 'IFERROR') {
          try {
            return next(args[0])
          } catch (error) {
            if (!(error instanceof Fault) || ['#CYCLE!', '#LIMIT!'].includes(error.message)) throw error
            return next(args[1])
          }
        }
        result = run(name, category, args.map(next), charge)
        break
      }
    }
    if (typeof result === 'number') return finite(result)
    if (typeof result === 'string') {
      if (result.length > 32767) fail('#LIMIT!')
      charge(Math.ceil(result.length / 32))
    }
    return result
  }
  return (id: string): Scalar => {
    const resume: string[] = []
    let current = id
    while (true) {
      try {
        const value = read(current)
        if (!resume.length) return value
      } catch (error) {
        if (error instanceof Pending) {
          for (const key of error.path) {
            suspended.add(key)
            resume.push(key)
          }
        } else if (!resume.length) throw error
        // A suspended parent reads the cached fault and may handle it via IFERROR.
      }
      current = resume.pop()!
      suspended.delete(current)
    }
  }
}

export function calculate(cells: Cells): Record<string, Scalar> {
  const values: Record<string, Scalar> = {}
  const read = evaluator(cells, budget(2_000_000))
  const ids = Object.keys(cells)
  for (const id of ids) {
    try {
      position(id)
      if (ids.length > cellLimit) fail('#LIMIT!')
      values[id] = read(id)
    } catch (error) {
      values[id] = fault(error).message
    }
  }
  return values
}

function address(raw: string) {
  const id = raw.trim().toUpperCase().replaceAll('$', '')
  try {
    position(id)
  } catch {
    throw new Error('Use a cell address between A1 and CV10000.')
  }
  return id
}

export function numericInput(raw: string): number | undefined {
  try {
    const input = literal(raw)
    if (typeof input === 'number') return input
  } catch {
    return
  }
}

export function solve(
  cells: Cells,
  target: string,
  goal: number,
  variable: string
): { input: number; result: number } {
  target = address(target)
  variable = address(variable)
  if (!Number.isFinite(goal)) throw new Error('Enter a finite numeric goal.')
  if (target === variable) throw new Error('Choose different cells for the target and input.')
  if (!cells[target]?.raw.trimStart().startsWith('=')) throw new Error('Select a formula as the target.')
  const raw = cells[variable]?.raw ?? ''
  const start = raw.trim() ? numericInput(raw) : 0
  if (cells[variable]?.image || typeof start !== 'number')
    throw new Error('Choose a numeric or empty input cell, without a formula.')
  const charge = budget(8_000_000)
  const stable: Memo = new Map()
  const valueAt = (x: number) => {
    try {
      const result = evaluator(cells, charge, variable, x, stable)(target)
      if (typeof result !== 'number') throw new Error('The target formula must return a number.')
      if (stable.has(target)) throw new Error('The target formula does not depend on that input cell.')
      return result
    } catch (error) {
      if (!(error instanceof Fault)) throw error
      if (error.message === '#NUM!' || error.message === '#DIV/0!') return NaN
      throw new Error('Check the target formula. It returned ' + error.message)
    }
  }
  const tolerance = 1e-9 * Math.max(1, Math.abs(goal))
  const input = findRoot((x) => valueAt(x) - goal, start, tolerance)
  if (input === undefined) throw new Error('No solution found. Try a different starting value or goal.')
  return { input, result: valueAt(input) }
}
