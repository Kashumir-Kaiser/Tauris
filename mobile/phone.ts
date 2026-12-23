import type { JSONContent } from '@tiptap/core'
import type { Cell } from '../src/sheets/model'

export type Deadline = Pick<
  import('../src/api').Deadline,
  | 'id'
  | 'title'
  | 'description'
  | 'priority'
  | 'project'
  | 'due_utc'
  | 'due_local'
  | 'timezone'
  | 'document_id'
>
export type Kind = 'deadline' | 'document' | 'sheet'
export type Tab = 'deadlines' | 'documents' | 'sheets'
export type FileInfo = {
  id: string
  title: string
  updated_at: string
  revision: number
  deadline_id: string | null
  hash: string
}
export type Document = Pick<FileInfo, 'id' | 'title' | 'revision' | 'deadline_id'> & {
  content: JSONContent[]
}
export type Sheet = Pick<Document, 'id' | 'title' | 'revision' | 'deadline_id'> & {
  widths: Record<string, number>
  cells: Record<string, Cell & { value?: number | string | boolean }>
}
export type Manifest = {
  v: 1
  workspace_id: string
  workspace_epoch: string
  deadlines: string
  documents: FileInfo[]
  sheets: FileInfo[]
  images: string[]
}
export type Status = {
  paired: boolean
  syncing: boolean
  lastSync: number
  error?: string
  manifest?: Manifest
}
type Operations = {
  status: Status
  deadlines: Deadline[]
  document: Document
  sheet: Sheet
  pair: null
  refresh: null
  forget: null
  preferences: string | null
}
type Bridge = { postMessage(msg: string): void; onmessage: ((event: MessageEvent<string>) => void) | null }
declare global {
  interface Window {
    Tauris?: Bridge
  }
}
const pending = new Map<number, (v: { result?: unknown; error?: string }) => void>()
let sequence = 0

// The Android host owns the credentials and offline store. The WebView can
// request only typed resources. All workspace content stays in memory here.
export function connect(onchange: (s: Status) => void) {
  if (window.Tauris)
    window.Tauris.onmessage = ({ data }) => {
      const message = JSON.parse(data)
      if (message.status) onchange(message.status)
      else pending.get(message.id)?.(message)
    }
}
export function call<K extends keyof Operations>(op: K, arg?: string): Promise<Operations[K]> {
  return new Promise((resolve, reject) => {
    if (!window.Tauris) return reject(new Error('Open the Tauris Android app to read your offline copy.'))
    const id = ++sequence
    const timeout = setTimeout(
      () => pending.get(id)?.({ error: 'Tauris is taking longer than usual. Try again.' }),
      30000
    )
    pending.set(id, ({ result, error }) => {
      clearTimeout(timeout)
      pending.delete(id)
      if (error) reject(new Error(error))
      else resolve(result as Operations[K])
    })
    window.Tauris.postMessage(JSON.stringify({ id, op, arg }))
  })
}
export type Theme = 'system' | 'light' | 'dark'
export type Settings = {
  theme: Theme
  text: number
  zoom: number
  positions: Record<string, [number, number]>
}
export function defaults(): Settings {
  return { theme: 'system', text: 18, zoom: 100, positions: {} }
}
export function imageURL(id: string) {
  return /^[0-9a-f]{64}$/.test(id) ? 'https://appassets.androidplatform.net/images/' + id : ''
}
export function show(kind: Kind, id: string, cell?: string) {
  location.hash = kind + '/' + encodeURIComponent(id) + (cell ? '/' + encodeURIComponent(cell) : '')
}
export function back() {
  if (history.length > 1) history.back()
  else location.hash = 'deadlines'
}
export function dateKey(d: Date) {
  return [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, '0'),
    String(d.getDate()).padStart(2, '0')
  ].join('-')
}
export function dayOf(d: Deadline) {
  // All-day dates stay on their intended day even while travelling.
  return d.due_utc ? dateKey(new Date(d.due_utc)) : d.due_local.slice(0, 10)
}
export const clock = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' })
export function due(d: Deadline) {
  return d.due_utc ? clock.format(new Date(d.due_utc)) : 'All day'
}
export function late(d: Deadline, now: Date) {
  return d.due_utc ? Date.parse(d.due_utc) < +now : dayOf(d) < dateKey(now)
}
export function remaining(d: Deadline, now: Date) {
  const days = Math.round((Date.parse(dayOf(d)) - Date.parse(dateKey(now))) / 86400000)
  if (d.due_utc) {
    const diff = Date.parse(d.due_utc) - +now
    const minutes = Math.ceil(Math.abs(diff) / 60000)
    if (minutes <= 1) return 'Due now'
    if (minutes < 1440) {
      const hours = Math.floor(minutes / 60),
        rest = minutes % 60
      const amount = hours ? hours + 'h' + (rest ? ' ' + rest + 'm' : '') : rest + 'm'
      return diff < 0 ? amount + ' overdue' : 'In ' + amount
    }
  }
  if (!days) return 'Due today'
  const unit = Math.abs(days) === 1 ? 'day' : 'days'
  return days < 0 ? -days + ' ' + unit + ' overdue' : 'In ' + days + ' ' + unit
}
