import { calculate } from './engine'
import type { Cells } from './model'
import type { Patch } from './operations'

// Workspace edits replace the cell map, even while a previous save is in
// flight. A revision number alone cannot distinguish these local snapshots.
// Keep calculate() uncached for callers that build mutable workbooks.
type Results = ReturnType<typeof calculate>
const cache = new WeakMap<Cells, Results>()

export function snapshotValues(cells: Cells): Results {
  let values = cache.get(cells)
  if (!values) {
    values = calculate(cells)
    cache.set(cells, values)
  }
  return values
}

// Formatting, attaching a picture, and undoing either may create or remove a
// blank address. Preserve exactly the set of keys accepted by the MCP cache.
export function reuseFormattedValues(before: Cells, after: Cells, patch: Patch) {
  const values = cache.get(before)
  if (!values) return
  let updated = values
  for (const key of Object.keys(patch)) {
    if ((before[key]?.raw ?? '') !== (after[key]?.raw ?? '')) return
    if (!!before[key] === !!after[key]) continue
    if (updated === values) updated = { ...values }
    if (after[key]) updated[key] = ''
    else delete updated[key]
  }
  cache.set(after, updated)
}
