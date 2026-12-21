import { call, notify, type Project } from './api'
export type Kind = 'document' | 'deadline' | 'sheet' | 'note' | 'source' | 'issue' | 'entity'
export type Item = {
  kind: Kind
  id: string
  title: string
  updated_at: string
  project_id?: string | null
  deadline_id?: string | null
  revision?: number
  status?: string
  due_local?: string
  format?: string
  x?: number | null
  y?: number | null
  inherited?: boolean
  pinned?: boolean
  group?: string
  label?: string
  locator?: string
  snippet?: string
}
export type Edge = {
  from_kind: Kind
  from_id: string
  to_kind: Kind
  to_id: string
  label: string
  manual: boolean
  locator?: string
}
export type ProjectData = {
  project: Project
  items: Item[]
  links: Edge[]
  total: number
  next_offset: number | null
}
export type Target = { kind: Kind; id: string; locator?: string; projectId?: string }
export function navigate(kind: Kind | string, id: string, locator?: string, projectId?: string) {
  window.dispatchEvent(new CustomEvent('tauris-navigate', { detail: { kind, id, locator, projectId } }))
}
export function connections(kind: Kind | string, id: string, projectId?: string) {
  window.dispatchEvent(new CustomEvent('tauris-connect', { detail: { kind, id, projectId } }))
}
export async function focusItem(kind: Kind | 'project', id: string) {
  await call('set_focus', { kind, id })
  notify('Focused for ChatGPT')
}
