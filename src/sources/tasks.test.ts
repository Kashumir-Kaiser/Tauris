import { afterEach, expect, test, vi } from 'vitest'
import { call } from '../api'
import { startSources, triggerSources } from './tasks'

vi.mock('../api', () => ({ call: vi.fn(async () => []), fail: vi.fn() }))

let stop: () => void
function launch() {
  vi.useFakeTimers()
  const events = new EventTarget()
  const idle = vi.fn((callback: () => void) => setTimeout(callback, 100))
  vi.stubGlobal('navigator', {})
  vi.stubGlobal(
    'window',
    Object.assign(events, {
      setTimeout,
      clearTimeout,
      requestIdleCallback: idle,
      cancelIdleCallback: clearTimeout
    })
  )
  stop = startSources()
  events.dispatchEvent(new Event('pageshow'))
  triggerSources(true)
  return idle
}
afterEach(() => {
  stop()
  vi.unstubAllGlobals()
  vi.clearAllMocks()
  vi.useRealTimers()
})

test('defers startup queue checks until idle and coalesces refreshes', async () => {
  const idle = launch()
  await vi.advanceTimersByTimeAsync(1000)
  expect(idle).not.toHaveBeenCalled()
  expect(call).not.toHaveBeenCalled()
  await vi.runAllTimersAsync()
  expect(idle).toHaveBeenCalledTimes(1)
  expect(call).toHaveBeenCalledTimes(1)
  expect(call).toHaveBeenCalledWith('list_sources', { status: 'pending', limit: 1 })
})
test('explicit imports run immediately and supersede the idle check', async () => {
  launch()
  triggerSources()
  expect(call).toHaveBeenCalledTimes(1)
  await vi.runAllTimersAsync()
  expect(call).toHaveBeenCalledTimes(1)
})
test('teardown cancels outstanding idle work', async () => {
  launch()
  await vi.advanceTimersByTimeAsync(1200)
  stop()
  await vi.runAllTimersAsync()
  expect(call).not.toHaveBeenCalled()
})
