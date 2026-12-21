import { address, position, cellLimit, type Point, type Cell, type Cells, type Sheet } from './model'
import { reuseFormattedValues } from './snapshot'

export type Patch = Record<string, Cell | undefined>
export type Edits = Partial<Pick<Sheet, 'title' | 'deadline_id' | 'deadline_title' | 'cells' | 'widths'>>
export function box(a: Point, b: Point) {
  const top = Math.min(a.row, b.row),
    bottom = Math.max(a.row, b.row),
    left = Math.min(a.col, b.col),
    right = Math.max(a.col, b.col)
  const first = address(top, left),
    last = address(bottom, right)
  return {
    top,
    bottom,
    left,
    right,
    size: (bottom - top + 1) * (right - left + 1),
    range: first === last ? first : first + ':' + last
  }
}
export type Box = ReturnType<typeof box>
export function forRange(b: Box, fn: (key: string, r: number, c: number) => void) {
  if (b.size > cellLimit) throw new Error('Select up to 50,000 cells at a time.')
  for (let r = b.top; r <= b.bottom; r++) {
    for (let c = b.left; c <= b.right; c++) fn(address(r, c), r, c)
  }
}
export function changed(cells: Cells, patch: Patch): Cells {
  const next = { ...cells }
  for (const [k, v] of Object.entries(patch)) {
    if (!v || (!v.raw && !v.bold && !v.italic && !v.image && (!v.format || v.format === 'general')))
      delete next[k]
    else {
      if (v.raw.length > 4096 && Array.from(v.raw).length > 4096)
        throw new Error(k + ' exceeds the 4,096 character limit.')
      next[k] = v
    }
  }
  if (Object.keys(next).length > cellLimit) throw new Error('A sheet can hold 50,000 populated cells.')
  reuseFormattedValues(cells, next, patch)
  return next
}

// Move A1 references, leaving absolute coordinates, quoted strings and names like LOG10() intact.
export function shifted(cell: Cell | undefined, dr: number, dc: number): Cell | undefined {
  if (!cell?.raw.trimStart().startsWith('=') || (!dr && !dc)) return cell
  const raw = cell.raw.replace(
    /"(?:""|[^"])*"|(?<![a-z0-9_.])(\$?)([a-z]{1,2})(\$?)([1-9]\d*)(?![a-z0-9_.]|\s*\()/gi,
    (all, x, col, y, row) => {
      if (all.startsWith('"')) return all
      const p = position(col + row)
      const ref = address(p.row + (y ? 0 : dr), p.col + (x ? 0 : dc))
      return x + ref.replace(/\d+$/, (digits) => y + digits)
    }
  )
  return { ...cell, raw }
}
export function used(cells: Cells) {
  let row = 0,
    col = 0
  for (const k of Object.keys(cells)) {
    const p = position(k)
    row = Math.max(row, p.row)
    col = Math.max(col, p.col)
  }
  return { row, col }
}
export function fill(cells: Cells, b: Box, down: boolean) {
  const patch: Patch = {}
  forRange(b, (key, r, c) => {
    const from = down ? address(b.top, c) : address(r, b.left)
    patch[key] = shifted(cells[from], down ? r - b.top : 0, down ? 0 : c - b.left)
  })
  return patch
}
export function sortSelection(
  cells: Cells,
  values: Record<string, string | number | boolean>,
  b: Box,
  asc: boolean,
  header: boolean
) {
  const start = b.top + Number(header)
  if (b.bottom <= start) throw new Error('Select at least two rows of data.')
  const order = Array.from({ length: b.bottom - start + 1 }, (_, i) => start + i)
  const compare = new Intl.Collator('en', { numeric: true, sensitivity: 'base' })
  order.sort((x, y) => {
    const a = values[address(x, b.left)] ?? '',
      z = values[address(y, b.left)] ?? ''
    if (a === '' || z === '') return Number(a === '') - Number(z === '')
    return (
      (asc ? 1 : -1) *
      (typeof a === 'number' && typeof z === 'number' ? a - z : compare.compare(String(a), String(z)))
    )
  })
  const patch: Patch = {}
  forRange(b, (k, r, c) => {
    if (r >= start) {
      const from = order[r - start]
      patch[k] = shifted(cells[address(from, c)], r - from, 0)
    }
  })
  return patch
}
function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return false
  const left = Object.entries(a)
  return (
    left.length === Object.keys(b).length &&
    left.every(([key, v]) => Object.hasOwn(b, key) && same(v, (b as Record<string, unknown>)[key]))
  )
}
export function reconcile(base: Sheet, mine: Sheet, theirs: Sheet): Sheet {
  function pick<T>(before: T, left: T, right: T, field: string): T {
    if (same(left, before)) return right
    if (same(right, before) || same(left, right)) return left
    throw new Error(
      'Another window edited ' + field + '. Your changes are still here. Save a copy to keep both versions.'
    )
  }
  function combine<T>(
    before: Record<string, T>,
    left: Record<string, T>,
    right: Record<string, T>,
    name: string
  ) {
    const next: Record<string, T> = {}
    for (const k of new Set([...Object.keys(left), ...Object.keys(right)])) {
      const value = pick(before[k], left[k], right[k], name + k)
      if (value !== undefined) next[k] = value
    }
    return next
  }
  const deadline_id = pick(base.deadline_id, mine.deadline_id, theirs.deadline_id, 'the deadline link')
  return {
    ...theirs,
    title: pick(base.title, mine.title, theirs.title, 'the sheet name'),
    deadline_id,
    deadline_title: deadline_id === theirs.deadline_id ? theirs.deadline_title : mine.deadline_title,
    cells: combine(base.cells, mine.cells, theirs.cells, ''),
    widths: combine(base.widths, mine.widths, theirs.widths, 'column ')
  }
}
