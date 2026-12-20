import type { Kind, Item, Edge } from '../project'
import type { Segment } from './anchors'

export type Reference = { kind: Kind; id: string; label: string; locator?: string }
export type Target = 'document' | 'sheet'
export type Status = 'open' | 'in_review' | 'resolved'
export const statuses: Record<Status, string> = { open: 'Open', in_review: 'In review', resolved: 'Resolved' }
export type Anchor = { file_revision: number; segments?: Segment[]; range?: string }
export type Issue = {
  id: string
  kind: Target
  file_id: string
  file_title: string
  file_revision: number
  current_revision: number
  body: string
  actor: string
  revision: number
  status: Status
  created_at: string
  updated_at: string
  segments: Segment[]
  range: string | null
  stale: boolean
  reply_count: number
  links: Reference[]
}
export type Reply = { id: string; actor: string; created_at: string; body: string }
type Snapshot = {
  title?: string
  range?: string
  revision?: number
  image?: { name: string }
  data?: (string | number | boolean)[][]
  formulas?: string[][]
}
type Context = {
  blocks?: { block_id: string; type: string; text: string; figure?: Snapshot; missing?: boolean }[]
  range?: string
  cells?: Record<string, { value?: unknown; raw?: string; image?: { name: string } }>
}
export type Thread = Issue & {
  replies: Reply[]
  original?: Context
  current?: Context
  connections?: { items: Item[]; links: Edge[] }
}
export function location(anchor: { range?: string | null; segments?: Segment[] }, kind: Target) {
  if (anchor.range) return anchor.range
  if (!anchor.segments?.length) return kind === 'document' ? 'Whole document' : 'Whole sheet'
  const quote = anchor.segments
    .map((s) => s.quote?.replaceAll('\uFFFC', '◇'))
    .filter(Boolean)
    .join(' … ')
  return quote
    ? '“' + quote + '”'
    : anchor.segments.length > 1
      ? anchor.segments.length + ' blocks'
      : 'Selected block'
}
export function summary(context?: Context) {
  if (!context) return ''
  if (context.blocks)
    return context.blocks
      .map((b) => {
        if (b.missing) return 'Selection missing'
        const f = b.figure
        if (!f) return b.text || b.type
        const label = [f.title, f.range, f.revision ? 'Revision ' + f.revision : null, f.image?.name]
          .filter(Boolean)
          .join(' · ')
        const rows =
          f.data?.map((row, i) =>
            row
              .map((v, j) => {
                const formula = f.formulas?.[i]?.[j]
                return formula?.startsWith('=') ? formula + ' → ' + v : String(v)
              })
              .join('  |  ')
          ) ?? []
        return [label, ...rows].join('\n')
      })
      .join('\n')
      .slice(0, 1500)
  if (context.cells)
    return (
      Object.entries(context.cells)
        .slice(0, 30)
        .map(
          ([key, value]) =>
            key +
            '   ' +
            [
              value?.raw,
              value?.image?.name,
              value?.raw?.startsWith('=') && value?.value != null ? '→ ' + String(value.value) : ''
            ]
              .filter(Boolean)
              .join(' ')
        )
        .join('\n')
        .slice(0, 1500) || 'Blank cells'
    )
  return ''
}
