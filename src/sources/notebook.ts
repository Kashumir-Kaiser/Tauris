import type { Note } from '../editor/research'
import type { Tag } from '../entities/model'
import type { Passage, SourceAnchor } from './files'
import { call, encodeAnchor } from '../api'

export const notePageSize = 80
type Cursor = { updated_at: string; seq: number }
type Page = { items: Note[]; next_cursor: Cursor | null }
export type NoteBatch = {
  notes: Note[]
  tags: Record<string, Tag[]>
  next: Cursor | null
}

// Keep notes and their tags together. Cancelled reads never replace a newer
// filter or mix references from an earlier project with the current one.
export async function loadNoteBatch(
  scope: { source_id: string; project_id: string; highlights_only: boolean },
  cursor: Cursor | null,
  signal: AbortSignal
): Promise<NoteBatch> {
  const { items, next_cursor } = await call<Page>('list_notes', {
    ...scope,
    notebook_page: true,
    cursor,
    limit: notePageSize
  })
  signal.throwIfAborted()
  const ids = items
    .filter((note) => /@|\$[\p{N}_.:-]*\p{L}/u.test(note.body || note.summary || ''))
    .map((note) => note.id)
  const tags = ids.length
    ? await call<Record<string, Tag[]>>('list_entity_tags_batch', { kind: 'note', ids })
    : {}
  signal.throwIfAborted()
  return { notes: items, next: next_cursor, tags }
}

export type Clip = { anchor: SourceAnchor; quote: string; locator: string }
export function clipFor(passage: Passage, start?: number, end?: number): Clip {
  const { page, locator, text, start_ms, end_ms, speaker } = passage
  const anchor: SourceAnchor = { page, start_ms, end_ms, speaker }
  if (start !== undefined && end !== undefined && start >= 0 && end <= text.length && end > start) {
    const fragment = text.slice(start, end)
    const quote = fragment.trim()
    if (quote) {
      anchor.start = start + fragment.length - fragment.trimStart().length
      anchor.end = anchor.start + quote.length
      anchor.paragraph = passage.paragraphs?.find(
        (p) => p.start <= anchor.start! && anchor.start! < p.end
      )?.number
      return { quote, anchor, locator }
    }
  }
  return { quote: '', anchor, locator }
}

export function selectedClip(content: HTMLElement, passage: Passage): Clip | undefined {
  const selected = window.getSelection()
  if (
    !selected?.rangeCount ||
    selected.isCollapsed ||
    !content.contains(selected.anchorNode) ||
    !content.contains(selected.focusNode)
  )
    return
  // Range boundaries are UTF-16 code units. Counting a prefix also works
  // when a later selection starts inside or crosses an existing highlight.
  const range = selected.getRangeAt(0)
  const prefix = document.createRange()
  prefix.selectNodeContents(content)
  prefix.setEnd(range.startContainer, range.startOffset)
  const start = prefix.toString().length
  return clipFor(passage, start, start + range.toString().length)
}

export function anchorRange(passage: Passage, anchor?: SourceAnchor, quote?: string) {
  if (!anchor || anchor.page !== passage.page || ['missing', 'ambiguous'].includes(anchor.status ?? ''))
    return
  const paragraph = passage.paragraphs?.find((p) => p.number === anchor.paragraph)
  const start = anchor.start ?? paragraph?.start,
    end = anchor.end ?? paragraph?.end
  if (start === undefined || end === undefined || start < 0 || end <= start || end > passage.text.length)
    return
  if (quote && passage.text.slice(start, end) !== quote) return
  return { start, end }
}

// Split overlapping highlights at boundaries so the source is rendered
// verbatim once. Never guess the position of a duplicated quote.
export function highlighted(passage: Passage, notes: Note[], current?: SourceAnchor) {
  type Span = { start: number; end: number; note?: Note; active?: boolean }
  const events = new Map<number, { add: Span[]; remove: Span[] }>()
  function at(index: number) {
    if (!events.has(index)) events.set(index, { add: [], remove: [] })
    return events.get(index)!
  }
  function push(span: Span) {
    at(span.start).add.push(span)
    at(span.end).remove.push(span)
  }
  for (const note of notes) {
    if (!note.quote) continue
    const range = anchorRange(passage, note.source_anchor ?? undefined, note.quote)
    if (range) push({ ...range, note })
  }
  const focused = anchorRange(passage, current)
  if (focused) push({ ...focused, active: true })
  at(passage.text.length)
  const visible = new Set<Span>()
  const result: { text: string; active: boolean; note?: Note }[] = []
  let start = 0,
    note: Note | undefined,
    active = false
  for (const end of Array.from(events.keys()).sort((a, b) => a - b)) {
    if (end > start) result.push({ text: passage.text.slice(start, end), note, active })
    const event = events.get(end)!
    for (const item of event.remove) {
      visible.delete(item)
      if (item.active) active = false
    }
    for (const item of event.add) {
      if (item.active) active = true
      else visible.add(item)
    }
    note = visible.values().next().value?.note
    start = end
  }
  return result
}

export function followUp(projectId: string, sourceId: string, title: string, clip?: Clip, note?: Note) {
  const anchor = note?.source_anchor ?? clip?.anchor
  const locator = anchor ? encodeAnchor(anchor) : note?.locator || clip?.locator
  const description = [note?.locator || clip?.locator, note?.quote || clip?.quote, note?.body]
    .filter(Boolean)
    .join('\n\n')
  window.dispatchEvent(
    new CustomEvent('tauris-deadline', {
      detail: {
        title: ('Follow up · ' + (note?.title || title)).slice(0, 150),
        projectId,
        sourceId,
        noteId: note?.id,
        locator,
        description: description.slice(0, 4000)
      }
    })
  )
}

type Settings = { width: number; page: number; mode: 'notes' | 'draft'; draft?: string }
export function preferences(id: string): Settings {
  let raw: Partial<Settings> = {}
  try {
    raw = JSON.parse(localStorage.getItem('notebook:' + id) ?? '{}') ?? {}
  } catch {}
  return {
    width: Math.max(30, Math.min(70, Number(raw.width) || 54)),
    page: Math.max(1, Number(raw.page) || 1),
    mode: raw.mode === 'draft' ? 'draft' : 'notes',
    draft: raw.draft
  }
}
export function remember(id: string, settings: Settings) {
  try {
    localStorage.setItem('notebook:' + id, JSON.stringify(settings))
  } catch {}
}
