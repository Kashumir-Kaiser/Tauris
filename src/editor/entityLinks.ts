import { call } from '../api'
import { entityVersion } from '../entities/changes'

// Resolve the visible atoms together on mount, paste, or a lifecycle change.
// The view can switch between plain text and a link without transacting on
// the document, disturbing selection, or putting anything on the undo stack.
export function entityLinks() {
  type Render = (active: boolean) => void
  const pending = new Map<string, Render[]>()

  async function resolve() {
    const batch = new Map(pending)
    pending.clear()
    const keys = Array.from(batch.keys())
    for (let i = 0; i < keys.length; i += 500) {
      const ids = keys.slice(i, i + 500)
      // Leave the labels readable but inert if the lookup failed.
      const hidden = new Set(await call<string[]>('unavailable_entity_ids', { ids }).catch(() => ids))
      for (const id of ids) batch.get(id)?.forEach((show) => show(!hidden.has(id)))
    }
  }

  return function observe(id: string, render: Render) {
    let revision = 0
    const stop = entityVersion.subscribe(() => {
      const request = ++revision
      if (!pending.size) queueMicrotask(resolve)
      const callbacks = pending.get(id) ?? []
      callbacks.push((active) => {
        if (request === revision) render(active)
      })
      pending.set(id, callbacks)
    })
    return () => {
      revision++
      stop()
    }
  }
}
