import Tag from '@lucide/svelte/icons/tag'
import { call, fail, notify } from '../api'
import { navigate, type Kind, type Item, type Edge } from '../project'
import { BookOpen, CalendarDays, FileText, MessageSquareText, NotebookText, Table2 } from '../icons'

export const kinds: Kind[] = ['document', 'sheet', 'deadline', 'source', 'note', 'issue', 'entity']
export const names: Record<Kind, string> = {
  document: 'Document',
  sheet: 'Sheet',
  deadline: 'Deadline',
  source: 'Source',
  note: 'Note',
  issue: 'Issue',
  entity: 'Entity'
}
export const plural = (kind: Kind) => (kind === 'entity' ? 'Entities' : names[kind] + 's')
export const icons = {
  document: FileText,
  sheet: Table2,
  deadline: CalendarDays,
  source: BookOpen,
  note: NotebookText,
  issue: MessageSquareText,
  entity: Tag
}
export const colors: Record<Kind, string> = {
  document: 'var(--accent)',
  sheet: 'var(--violet)',
  deadline: 'var(--warning)',
  source: 'var(--success)',
  note: 'var(--muted)',
  issue: 'var(--danger)',
  entity: 'var(--accent)'
}
export const keyOf = (item: Pick<Item, 'kind' | 'id'>) => item.kind + ':' + item.id
export const fromKey = (e: Edge) => e.from_kind + ':' + e.from_id
export const toKey = (e: Edge) => e.to_kind + ':' + e.to_id
const date = new Intl.DateTimeFormat('en', { month: 'short', day: 'numeric', year: 'numeric' })
export function dateLabel(value?: string | null) {
  if (!value) return ''
  const d = new Date(value.length === 10 ? value + 'T12:00:00' : value)
  return Number.isFinite(+d) ? date.format(d) : ''
}
export function detail(item: Item) {
  const status = item.status?.replaceAll('_', ' ')
  if (item.kind === 'deadline')
    return ['Due ' + dateLabel(item.due_local?.slice(0, 10)), item.due_local?.slice(11, 16), status]
      .filter(Boolean)
      .join(' · ')
  if (item.kind === 'issue') return [names[item.kind], status].filter(Boolean).join(' · ')
  return [names[item.kind], item.format?.toUpperCase(), item.group].filter(Boolean).join(' · ')
}
export function open(item: Item, projectId?: string, locator?: string) {
  navigate(item.kind, item.id, locator || item.locator || undefined, projectId)
}
export type Placement = Pick<Item, 'pinned' | 'label' | 'group' | 'x' | 'y'>
export type Place = (item: Item, patch: Placement) => Promise<boolean>
export async function savePlacement(projectId: string, item: Item, patch: Placement, changed: () => void) {
  try {
    await call('save_position', { project_id: projectId, kind: item.kind, id: item.id, ...patch })
    changed()
    if (patch.pinned !== undefined) notify(patch.pinned ? 'Pinned to project' : 'Unpinned from project')
    return true
  } catch (e) {
    fail(e)
    return false
  }
}
