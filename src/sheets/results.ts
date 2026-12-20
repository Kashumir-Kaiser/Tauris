import { call } from '../api'
import { calculate } from './engine'
import type { Sheet } from './model'

// A result belongs only to the saved revision that produced it.
const running = new Map<string, Promise<void>>()
export function cacheSheet(id: string) {
  const pending = running.get(id)
  if (pending) return pending
  const task = compute(id).finally(() => running.delete(id))
  running.set(id, task)
  return task
}
async function compute(id: string) {
  const sheet = await call<Sheet>('get_sheet', { id })
  await call('cache_sheet_values', { id, revision: sheet.revision, values: calculate(sheet.cells) })
}
