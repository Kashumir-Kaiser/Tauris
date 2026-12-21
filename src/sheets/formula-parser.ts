import { colNames, cellLimit, position as coordinates, type Cell } from './model'

// Only this grammar can reach the evaluator. No JS expressions, dynamic names,
// external sheets or workbook paths are part of the language.
export type Scalar = number | boolean | string
export type Expression =
  | { kind: 'literal'; value: Scalar }
  | { kind: 'ref'; id: string }
  | { kind: 'range'; start: string; end: string }
  | { kind: 'unary'; op: string; value: Expression }
  | { kind: 'binary'; op: string; left: Expression; right: Expression }
  | { kind: 'call'; name: string; args: Expression[] }

export class Fault extends Error {}

export function fail(code = '#VALUE!'): never {
  throw new Fault(code)
}

export function finite(n: number): number {
  if (!Number.isFinite(n)) fail('#NUM!')
  return n
}

export function position(id: string): [number, number] {
  try {
    const { col, row } = coordinates(id)
    return [col, row + 1]
  } catch {
    fail('#REF!')
  }
}

export function rectangle(start: string, end: string) {
  const [x1, y1] = position(start)
  const [x2, y2] = position(end)
  const width = Math.abs(x2 - x1) + 1
  const height = Math.abs(y2 - y1) + 1
  const size = width * height
  if (size > cellLimit) fail('#LIMIT!')
  const left = Math.min(x1, x2),
    top = Math.min(y1, y2)
  return {
    width,
    height,
    size,
    cell: (i: number) => colNames[left + (i % width)] + (top + Math.floor(i / width))
  }
}

const precedence = new Map<string, number>([
  ['=', 1],
  ['<>', 1],
  ['<', 1],
  ['<=', 1],
  ['>', 1],
  ['>=', 1],
  ['&', 2],
  ['+', 3],
  ['-', 3],
  ['*', 4],
  ['/', 4],
  ['^', 5]
])

const reference = /^\$?[A-Z]+\$?\d+$/

function parse(source: string): Expression {
  if (source.length > 8192) fail('#LIMIT!')
  const pattern =
    /\s*(\d+\.?\d*(?:[Ee][+-]?\d+)?|\.\d+(?:[Ee][+-]?\d+)?|"(?:""|[^"])*"|[a-zA-Z_$][a-zA-Z_$.0-9]*|<>|<=|>=|[-+*/^%&=<>(),;:])/y
  let index = 0
  let count = 0
  function next(): string {
    if (++count > 512) fail('#LIMIT!')
    if (index >= source.length) return ''
    pattern.lastIndex = index
    const match = pattern.exec(source)
    if (!match) fail('#ERROR!')
    index = pattern.lastIndex
    return match[1].startsWith('"') ? match[1] : match[1].toUpperCase()
  }
  let token = next()
  function accept(value: string): boolean {
    if (token !== value) return false
    token = next()
    return true
  }
  function ref(input: string): string {
    if (!reference.test(input)) fail('#REF!')
    const id = input.replaceAll('$', '')
    position(id)
    return id
  }
  function primary(depth: number): Expression {
    const current = token
    if (accept('(')) {
      const inside = expression(1, depth + 1)
      if (!accept(')')) fail('#ERROR!')
      return inside
    }
    if (accept('+') || accept('-')) return { kind: 'unary', op: current, value: expression(6, depth + 1) }
    token = next()
    if (current.startsWith('"')) return { kind: 'literal', value: current.slice(1, -1).replaceAll('""', '"') }
    if (/^[.0-9]/.test(current)) return { kind: 'literal', value: finite(Number(current)) }
    if (!/^[A-Z_$]/.test(current)) fail('#ERROR!')
    if (accept('(')) {
      const args: Expression[] = []
      if (!accept(')')) {
        do {
          if (args.length >= 255) fail('#LIMIT!')
          args.push(
            [',', ';', ')'].includes(token) ? { kind: 'literal', value: '' } : expression(1, depth + 1)
          )
        } while (accept(',') || accept(';'))
        if (!accept(')')) fail('#ERROR!')
      }
      return { kind: 'call', name: current, args }
    }
    if (current === 'TRUE' || current === 'FALSE') return { kind: 'literal', value: current === 'TRUE' }
    if (!reference.test(current)) fail('#NAME?')
    const start = ref(current)
    if (!accept(':')) return { kind: 'ref', id: start }
    const end = ref(token)
    token = next()
    rectangle(start, end)
    return { kind: 'range', start, end }
  }
  function expression(min: number, depth: number): Expression {
    if (depth > 64) fail('#LIMIT!')
    let left = primary(depth)
    for (;;) {
      if (accept('%')) {
        left = { kind: 'unary', op: '%', value: left }
        continue
      }
      const op = token
      const level = precedence.get(op)
      if (!level || level < min) return left
      token = next()
      left = { kind: 'binary', op, left, right: expression(level + 1, depth + 1) }
    }
  }
  const result = expression(1, 0)
  if (token) fail('#ERROR!')
  return result
}

// Reuse parsed syntax across edits and goal-seek samples, never previous values.
const cache = new Map<string, Expression>()
// A fixed FIFO avoids repeatedly scanning deleted Map entries on large imports.
const order: string[] = []
let oldest = 0
export function compile(raw: string): Expression {
  const source = raw.trim()
  if (!source.startsWith('=')) fail('#ERROR!')
  const hit = cache.get(source)
  if (hit) return hit
  const parsed = parse(source.slice(1))
  if (order.length < 2048) order.push(source)
  else {
    cache.delete(order[oldest])
    order[oldest] = source
    oldest = (oldest + 1) % order.length
  }
  cache.set(source, parsed)
  return parsed
}

// A data edit retains the other cell objects even if their syntax has fallen
// out of the shared FIFO. Keep one short expression per live cell and verify
// its text because callers of calculate() may also mutate a cell in place.
const syntax = new WeakMap<Cell, { raw: string; expression: Expression }>()
export function compileCell(cell: Cell): Expression {
  const raw = cell.raw
  if (raw.length > 128) return compile(raw)
  const hit = syntax.get(cell)
  if (hit?.raw === raw) return hit.expression
  const expression = compile(raw)
  syntax.set(cell, { raw, expression })
  return expression
}
