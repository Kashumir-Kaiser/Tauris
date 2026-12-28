import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export type Project = { id: string; name: string; color: string; item_count?: number }
export type SourceAnchor = {
  page: number
  start?: number
  end?: number
  paragraph?: number
  start_ms?: number
  end_ms?: number
  speaker?: string
  status?: 'exact' | 'moved' | 'ambiguous' | 'missing'
}
const anchorFields = ['page', 'start', 'end', 'paragraph', 'start_ms', 'end_ms'] as const
export function encodeAnchor(anchor: SourceAnchor) {
  const params = new URLSearchParams()
  for (const key of anchorFields) {
    const n = anchor[key]
    if (n != null && Number.isSafeInteger(n) && n >= 0) params.set(key, String(n))
  }
  return params.toString()
}
export function decodeAnchor(locator?: string): SourceAnchor | undefined {
  if (!locator || locator.length > 256) return
  const legacy =
    /^(?:(?:page|slide|chapter|section|image)\s+)?([1-9]\d{0,8})(?:\s*·\s*¶([1-9]\d{0,8}))?$/i.exec(
      locator.trim()
    )
  if (legacy) return { page: Number(legacy[1]), paragraph: legacy[2] ? Number(legacy[2]) : undefined }
  const anchor: SourceAnchor = { page: 0 }
  const params = new URLSearchParams(locator)
  for (const [key, value] of params) {
    const field = anchorFields.find((item) => key === item)
    if (!field || !/^\d{1,15}$/.test(value) || params.getAll(key).length > 1) return
    anchor[field] = Number(value)
  }
  if (
    anchor.page < 1 ||
    anchor.paragraph === 0 ||
    (anchor.start ?? 0) > (anchor.end ?? Infinity) ||
    (anchor.start_ms ?? 0) > (anchor.end_ms ?? Infinity)
  )
    return
  return anchor
}
export type Reminder = { before_minutes: number } | { at: string }
export type Deadline = {
  id: string
  title: string
  description: string
  project: string
  color: string
  due_local: string
  due_utc: string | null
  timezone: string
  updated_at: string
  revision: number
  document_id: string
  word_target: number
  word_count: number
  reminders: Reminder[]
  status: 'open' | 'completed' | 'archived' | 'trashed'
  priority: 'normal' | 'high' | 'low'
}
export type Session = { id: string; deadline_id: string; title: string; start: string; end: string }
export type Theme = 'light' | 'dark' | 'system'
export type Settings = {
  assistant: boolean
  last_call: number
  cloud_status: {
    configured: boolean
    tools: boolean
    enabled: boolean
    last_sync: number | null
    error: string | null
  }
  theme: Theme | null
  path: string
  backup_error?: string
}
export type Change = {
  project_id?: string
  document_id?: string
  id?: string
  page?: number
  image?: number
  sheet_id?: string
  actor?: string
  action: string
  deadline_id?: string
  title?: string
  body?: string
}
export const native = isTauri()
let current: { workspace_id: string; workspace_epoch: string } | undefined
export function workspaceIdentity() {
  return current
}
let stale = false
export function lockWorkspace() {
  if (stale) return
  stale = true
  window.dispatchEvent(new Event('tauris-workspace-changed'))
}
const staleMessage = 'Workspace changed. Reload Tauris before saving.'

export async function call<T = any>(action: string, args: Record<string, unknown> = {}): Promise<T> {
  if (stale && !['hide_window', 'quit_app', 'show_when_ready'].includes(action)) throw new Error(staleMessage)
  const payload = {
    operation_id: crypto.randomUUID(),
    ...args,
    ...(current ? { workspace_epoch: current.workspace_epoch } : {})
  }
  try {
    const result = await request<T>(action, payload)
    if (action === 'get_bootstrap') {
      const { workspace_id, workspace_epoch } = result as { workspace_id: string; workspace_epoch: string }
      if (current && (workspace_epoch !== current.workspace_epoch || workspace_id !== current.workspace_id))
        throw new Error(staleMessage)
      if (workspace_id && workspace_epoch != null) current = { workspace_id, workspace_epoch }
    }
    return result
  } catch (e) {
    if (String(e).includes(staleMessage)) lockWorkspace()
    throw e
  }
}

async function request<T>(action: string, payload: Record<string, unknown>): Promise<T> {
  if (native) {
    try {
      return await invoke<T>('request', { action, args: payload })
    } catch (e) {
      throw new Error(String(e))
    }
  }
  const response = await fetch('/api', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Tauris': '1' },
    body: JSON.stringify({ action, args: payload })
  })
  if (!response.ok) throw new Error('Tauris could not reach the local workspace (' + response.status + ').')
  const { error, result } = await response.json()
  if (error) throw new Error(error)
  return result as T
}

export function watch(onchange: (change: Change) => void) {
  if (native) {
    const unlisten = listen<Change>('changed', (event) => onchange(event.payload))
    return () => {
      void unlisten.then((stop) => stop())
    }
  }
  const stream = new EventSource('/changes')
  stream.onmessage = (e) => onchange(JSON.parse(e.data))
  stream.onopen = () => onchange({ action: 'refresh' })
  return () => stream.close()
}

export type Toast = { message: string; error: boolean; undo?: () => void }
export function notify(message: string, error = false, undo?: () => void) {
  window.dispatchEvent(new CustomEvent<Toast>('tauris-toast', { detail: { message, error, undo } }))
}
export function fail(e: unknown) {
  notify(e instanceof Error ? e.message : String(e), true)
}

export function dateKey(date: Date) {
  const pad = (n: number) => String(n).padStart(2, '0')
  return [date.getFullYear(), pad(date.getMonth() + 1), pad(date.getDate())].join('-')
}
export const dayOf = (day: string) => new Date(day.slice(0, 10) + 'T12:00:00')
export function addDays(d: Date, n: number) {
  const result = new Date(d)
  result.setDate(d.getDate() + n)
  return result
}
export function when(d: Deadline, today: string) {
  const date = d.due_local.slice(0, 10),
    t = dayOf(today)
  let label =
    date === today
      ? 'Today'
      : date === dateKey(addDays(t, 1))
        ? 'Tomorrow'
        : date === dateKey(addDays(t, -1))
          ? 'Yesterday'
          : dayOf(date).toLocaleDateString('en-US', {
              month: 'short',
              day: 'numeric',
              year: date.slice(0, 4) !== today.slice(0, 4) ? 'numeric' : undefined
            })
  if (d.due_utc)
    label +=
      ' · ' +
      new Date(d.due_utc).toLocaleTimeString('en-US', {
        timeZone: d.timezone,
        hour: 'numeric',
        minute: '2-digit',
        timeZoneName: d.timezone !== Intl.DateTimeFormat().resolvedOptions().timeZone ? 'short' : undefined
      })
  return label
}
