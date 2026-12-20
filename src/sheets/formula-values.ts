import { fail, finite, type Scalar } from './formula-parser'
import { finance } from './formula-finance'

export type Range = { values: Scalar[]; width: number; height: number }
export type Argument = Scalar | Range
const epoch = Date.UTC(1899, 11, 30)
const day = 86400000
const iso = /^\d{4}-\d{2}-\d{2}$/
const decimal = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[Ee][+-]?\d+)?%?$/

function parseNumber(text: string): number | undefined {
  if (!decimal.test(text)) return
  return finite(text.endsWith('%') ? Number(text.slice(0, -1)) / 100 : Number(text))
}

export function literal(raw: string): Scalar {
  if (raw.startsWith("'")) return raw.slice(1)
  const s = raw.trim()
  if (/^(?:true|false)$/i.test(s)) return s.toUpperCase() === 'TRUE'
  return parseNumber(s) ?? raw
}

export function scalar(value: Argument): Scalar {
  if (typeof value !== 'object') return value
  if (value.values.length !== 1) fail()
  return value.values[0]
}

function vector(value: Argument): Scalar[] {
  return typeof value === 'object' ? value.values : [value]
}

function matrix(value: Argument): Range {
  return typeof value === 'object' ? value : { values: [value], width: 1, height: 1 }
}

export function number(value: Argument): number {
  const input = scalar(value)
  if (typeof input !== 'string' || input === '') return Number(input)
  if (iso.test(input)) {
    const date = new Date(input + 'T00:00:00Z')
    if (!Number.isFinite(date.getTime()) || date.toISOString().slice(0, 10) !== input) fail()
    return (date.getTime() - epoch) / day
  }
  return parseNumber(input.trim()) ?? fail()
}

export function truth(value: Argument): boolean {
  const input = scalar(value)
  if (typeof input === 'string' && input !== '') {
    if (/^TRUE$/i.test(input)) return true
    if (/^FALSE$/i.test(input)) return false
    fail()
  }
  return Boolean(input)
}

function date(value: Argument) {
  const result = new Date(epoch + Math.floor(number(value)) * day)
  if (!Number.isFinite(result.getTime())) fail('#NUM!')
  return result
}

function calendar(name: string, args: Argument[]) {
  const [a, b, c] = args
  let result: Date
  if (name === 'DATE') {
    const year = Math.trunc(number(a))
    if (year < 0 || year >= 10000) fail('#NUM!')
    result = new Date(Date.UTC(year < 1900 ? year + 1900 : year, number(b) - 1, number(c)))
  } else if (name === 'TODAY') {
    const now = new Date()
    result = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()))
  } else {
    const d = date(a)
    switch (name) {
      case 'DAY':
        return d.getUTCDate()
      case 'MONTH':
        return d.getUTCMonth() + 1
      case 'YEAR':
        return d.getUTCFullYear()
      case 'DAYS':
        return (d.getTime() - date(b).getTime()) / day
    }
    const month = d.getUTCMonth() + Math.trunc(number(b))
    result = new Date(Date.UTC(d.getUTCFullYear(), month + 1, 0))
    if (name === 'EDATE') result.setUTCDate(Math.min(result.getUTCDate(), d.getUTCDate()))
  }
  if (!Number.isFinite(result.getTime()) || result.getUTCFullYear() > 9999 || result.getUTCFullYear() < 0)
    fail('#NUM!')
  return result.toISOString().slice(0, 10)
}

export function text(value: Argument) {
  const v = scalar(value)
  return typeof v === 'boolean' ? (v ? 'TRUE' : 'FALSE') : String(v)
}

function compare(a: Scalar, b: Scalar) {
  if (a === '' && typeof b === 'number') a = 0
  if (b === '' && typeof a === 'number') b = 0
  if (typeof a === 'string') a = a.toUpperCase()
  if (typeof b === 'string') b = b.toUpperCase()
  if (a === b) return 0
  if (typeof a !== typeof b) {
    const rank = (x: Scalar) => (typeof x === 'number' ? 0 : typeof x === 'string' ? 1 : 2)
    return rank(a) - rank(b)
  }
  return a < b ? -1 : 1
}

export function binary(op: string, a: Scalar, b: Scalar): Scalar {
  switch (op) {
    case '=':
      return compare(a, b) === 0
    case '<>':
      return compare(a, b) !== 0
    case '>':
      return compare(a, b) > 0
    case '<':
      return compare(a, b) < 0
    case '<=':
      return compare(a, b) <= 0
    case '>=':
      return compare(a, b) >= 0
    case '&':
      return text(a) + text(b)
  }
  const l = number(a),
    r = number(b)
  switch (op) {
    case '+':
      return l + r
    case '-':
      return l - r
    case '*':
      return l * r
    case '/':
      return r === 0 ? fail('#DIV/0!') : l / r
    case '^':
      return l === 0 && r < 0 ? fail('#DIV/0!') : l ** r
    default:
      fail('#ERROR!')
  }
}

function aggregateIf(name: string, args: Argument[]) {
  const many = name.endsWith('IFS'),
    summing = name === 'SUMIFS'
  const values = vector(many ? args[0] : (args[2] ?? args[0]))
  const tests = many ? args.slice(summing ? 1 : 0) : args.slice(0, 2)
  if (tests.length % 2) fail()
  const rules = []
  for (let i = 0; i < tests.length; i += 2) {
    const range = vector(tests[i])
    if (range.length !== values.length) fail()
    const criterion = scalar(tests[i + 1])
    const match = /^(<>|>=|<=|=|>|<)?(.*)$/s.exec(String(criterion))!
    rules.push({ range, op: match[1] ?? '=', test: literal(match[2]) })
  }
  let count = 0,
    numeric = 0,
    total = 0
  for (const [i, value] of values.entries()) {
    if (rules.every(({ range, op, test }) => binary(op, range[i], test))) {
      count++
      if (typeof value === 'number') {
        total += value
        numeric++
      }
    }
  }
  if (name.startsWith('COUNT')) return count
  if (name === 'AVERAGEIF') return numeric ? total / numeric : fail('#DIV/0!')
  return total
}

function lookup(name: string, args: Argument[]) {
  const [a, b, c, d] = args
  if (name === 'INDEX') {
    const table = matrix(a)
    const horizontal = table.height === 1 && c === undefined
    const row = horizontal ? 1 : Math.trunc(number(b))
    const col = Math.trunc(number(horizontal ? b : (c ?? 1)))
    if (row < 1 || row > table.height || col < 1 || col > table.width) fail('#REF!')
    return table.values[(row - 1) * table.width + col - 1]
  }
  const table = matrix(b)
  const key = scalar(a)
  const vertical = name === 'VLOOKUP'
  const tabular = vertical || name === 'HLOOKUP'
  if (!tabular && table.width !== 1 && table.height !== 1) fail()
  const size = tabular ? (vertical ? table.height : table.width) : table.values.length
  const mode = name === 'MATCH' ? number(c ?? 1) : name === 'XLOOKUP' ? 0 : Number(truth(d ?? true))
  if (![-1, 0, 1].includes(mode)) fail()
  let found = -1
  for (let i = 0; i < size; i++) {
    const current = table.values[vertical ? i * table.width : i]
    const sign = compare(current, key)
    if (!sign) {
      found = i
      break
    }
    if (mode && sign * mode < 0) found = i
  }
  if (found < 0) return name === 'XLOOKUP' && d !== undefined ? scalar(d) : fail('#N/A')
  if (name === 'MATCH') return found + 1
  if (name === 'XLOOKUP') {
    const values = vector(c)
    if (values.length !== size) fail()
    return values[found]
  }
  const column = Math.trunc(number(c)) - 1
  if (column < 0 || column >= (vertical ? table.width : table.height)) fail('#REF!')
  return table.values[vertical ? found * table.width + column : column * table.width + found]
}

function aggregate(name: string, args: Argument[]): number {
  if (name === 'SUMPRODUCT') {
    const groups = args.map(vector)
    if (groups.some((g) => g.length !== groups[0].length)) fail()
    let sum = 0
    for (let i = 0; i < groups[0].length; i++) {
      let product = 1
      for (const group of groups) {
        const value = group[i]
        product *= typeof value === 'number' ? value : 0
      }
      sum += product
    }
    return sum
  }
  const ranked = name === 'LARGE' || name === 'SMALL'
  const entries = ranked ? vector(args[0]) : args.flatMap(vector)
  if (name === 'COUNTA') return entries.filter((v) => v !== '').length
  if (name === 'COUNTBLANK') return entries.filter((v) => v === '').length
  const values = entries.filter((v): v is number => typeof v === 'number')
  const size = values.length
  switch (name) {
    case 'COUNT':
      return size
    case 'SUM':
      return values.reduce((a, b) => a + b, 0)
    case 'AVERAGE':
      return size ? values.reduce((a, b) => a + b, 0) / size : fail('#DIV/0!')
    case 'PRODUCT':
      return size ? values.reduce((a, b) => a * b, 1) : 0
    case 'MIN':
      return size ? values.reduce((a, b) => Math.min(a, b)) : 0
    case 'MAX':
      return size ? values.reduce((a, b) => Math.max(a, b)) : 0
    case 'MEDIAN':
    case 'LARGE':
    case 'SMALL': {
      if (!size) fail('#NUM!')
      values.sort((a, b) => a - b)
      if (name === 'MEDIAN') return (values[Math.floor((size - 1) / 2)] + values[Math.floor(size / 2)]) / 2
      const k = Math.trunc(number(args[1]))
      return values[name === 'LARGE' ? size - k : k - 1] ?? fail('#NUM!')
    }
  }
  const divisor = size - (name.endsWith('.S') ? 1 : 0)
  if (divisor <= 0) fail('#DIV/0!')
  const mean = values.reduce((a, b) => a + b, 0) / size
  const variance = values.reduce((sum, n) => sum + (n - mean) ** 2, 0) / divisor
  return name.startsWith('VAR') ? variance : Math.sqrt(variance)
}

export function run(name: string, category: string, args: Argument[], charge: (n: number) => void): Scalar {
  const [a, b] = args
  switch (category) {
    case 'Finance':
      return finance(
        name,
        args.map((arg) => vector(arg).map(number)),
        charge
      )
    case 'Lookup':
      return lookup(name, args)
    case 'Dates':
      return calendar(name, args)
  }
  switch (name) {
    case 'TRUE':
      return true
    case 'FALSE':
      return false
    case 'NOT':
      return !truth(a)
    case 'AND':
      return args.flatMap(vector).every(truth)
    case 'OR':
      return args.flatMap(vector).some(truth)
    case 'ISBLANK':
      return scalar(a) === ''
    case 'ISNUMBER':
      return typeof scalar(a) === 'number'
    case 'ISTEXT':
      return typeof scalar(a) === 'string'
    case 'CONCAT': {
      let result = ''
      for (const value of args.flatMap(vector)) {
        result += text(value)
        if (result.length > 32767) fail('#LIMIT!')
      }
      return result
    }
    case 'UPPER':
      return text(a).toUpperCase()
    case 'LOWER':
      return text(a).toLowerCase()
    case 'TRIM':
      return text(a).trim().replace(/ +/g, ' ')
    case 'LEN':
      return text(a).length
    case 'LEFT':
    case 'RIGHT':
    case 'REPT': {
      const n = Math.trunc(number(b ?? 1))
      if (n < 0) fail()
      const input = text(a)
      if (name === 'REPT') {
        if (input.length * n > 32767) fail('#LIMIT!')
        return input ? input.repeat(n) : ''
      }
      return name === 'LEFT' ? input.slice(0, n) : input.slice(Math.max(0, input.length - n))
    }
    case 'SUMIF':
    case 'SUMIFS':
    case 'AVERAGEIF':
    case 'COUNTIF':
    case 'COUNTIFS':
      return aggregateIf(name, args)
    case 'PI':
      return Math.PI
    case 'PRODUCT':
    case 'SUMPRODUCT':
    case 'SUM':
      return aggregate(name, args)
  }
  if (category === 'Statistics') return aggregate(name, args)
  const x = number(a),
    y = number(b ?? 0)
  switch (name) {
    case 'ABS':
      return Math.abs(x)
    case 'SIGN':
      return Math.sign(x)
    case 'INT':
      return Math.floor(x)
    case 'SQRT':
      return Math.sqrt(x)
    case 'POWER':
      return binary('^', x, y)
    case 'EXP':
      return Math.exp(x)
    case 'LN':
      return Math.log(x)
    case 'LOG':
      return Math.log(x) / Math.log(b === undefined ? 10 : y)
    case 'LOG10':
      return Math.log10(x)
    case 'SIN':
      return Math.sin(x)
    case 'COS':
      return Math.cos(x)
    case 'TAN':
      return Math.tan(x)
    case 'MOD':
      return y === 0 ? fail('#DIV/0!') : x - y * Math.floor(x / y)
    case 'ROUND':
    case 'ROUNDUP':
    case 'TRUNC':
    case 'ROUNDDOWN': {
      const power = 10 ** Math.trunc(y)
      const scaled = Math.abs(x) * power
      const rounded =
        name === 'ROUND'
          ? Math.round(scaled + Number.EPSILON * scaled)
          : name === 'ROUNDUP'
            ? Math.ceil(scaled)
            : Math.floor(scaled)
      return (Math.sign(x) * rounded) / power
    }
    default:
      fail('#NAME?')
  }
}
