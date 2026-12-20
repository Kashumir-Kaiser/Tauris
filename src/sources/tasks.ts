import { call, fail } from '../api'
import type { Source } from './files'

let active = false,
  running = false,
  requested = false
async function drain() {
  const attempted = new Set<string>()
  while (active) {
    const [source] = await call<Source[]>('list_sources', { status: 'pending', limit: 1 })
    if (!source || attempted.has(source.id)) return
    attempted.add(source.id)
    const { indexSource } = await import('./indexing')
    await indexSource(source)
  }
}

async function processSources() {
  if (!active || running) return
  running = true
  try {
    do {
      requested = false
      if (navigator.locks) await navigator.locks.request('tauris-index-sources', drain)
      else await drain()
    } while (requested && active)
  } catch (e) {
    fail(e)
  } finally {
    running = false
  }
}

// Opening the app can emit pageshow and an SSE refresh back-to-back. Wait
// until initial navigation has settled and run one queue check in idle time.
let cancelScheduled: (() => void) | undefined
function scheduleCheck() {
  if (!active || cancelScheduled || running) return
  const timer = window.setTimeout(() => {
    if (typeof window.requestIdleCallback === 'function') {
      const idle = window.requestIdleCallback(() => triggerSources(), { timeout: 2000 })
      cancelScheduled = () => window.cancelIdleCallback(idle)
    } else triggerSources()
  }, 1200)
  cancelScheduled = () => window.clearTimeout(timer)
}

export function triggerSources(background = false) {
  if (background) return scheduleCheck()
  cancelScheduled?.()
  cancelScheduled = undefined
  requested = true
  void processSources()
}

export function startSources() {
  active = true
  scheduleCheck()
  window.addEventListener('pageshow', scheduleCheck)
  return () => {
    active = false
    cancelScheduled?.()
    cancelScheduled = undefined
    window.removeEventListener('pageshow', scheduleCheck)
  }
}

type ImageRequest = { id: string; page: number; image?: number }
const rendering = new Set<string>()
export async function renderSourceImage(request: ImageRequest) {
  const { id, page, image = 1 } = request
  const key = id + ':' + page + ':' + image
  if (rendering.has(key)) return
  rendering.add(key)
  try {
    const [{ base64 }, { jpeg, picture }, source] = await Promise.all([
      import('./files'),
      import('./media'),
      call<Source>('read_source', { id, page, limit: 1 })
    ])
    const blob = await jpeg(await picture(source, page, image))
    await call('save_source_image', { id, page, image, data: await base64(blob) })
  } catch (e) {
    const error = e instanceof Error ? e.message : String(e)
    await call('save_source_image', { id, page, image, error: error.slice(0, 450) }).catch(fail)
  } finally {
    rendering.delete(key)
  }
}
