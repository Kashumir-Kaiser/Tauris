import { call, notify, type Project } from '../api'
import type { Item, Kind } from '../project'

export const categories = {
  ticker: 'Ticker',
  sector: 'Sector',
  macro_indicator: 'Macro indicator',
  counterparty: 'Counterparty',
  topic: 'Topic'
}
export type Category = keyof typeof categories
export type Entity = {
  id: string
  kind: Category
  name: string
  title: string
  token: string
  symbol: string | null
  exchange: string | null
  aliases: string[]
  revision: number
  updated_at: string
}
export type TrashedEntity = Entity & { trashed_at: number }
export type Tag = Entity & { manual: boolean; automatic: boolean }
export type Reference = Item & {
  origins: string[]
  due_utc?: string
  locators?: string[]
  source_id?: string
  source_locator?: string
  document_id?: string
}
export type Context = {
  entity: Entity
  items: Reference[]
  projects: Project[]
  upcoming?: Reference[]
  past?: Reference[]
  deadline_total: number
  total: number
  next_offset: number | null
}

export function entityToken(e: Entity) {
  return e.token || (e.symbol ? '$' + (e.exchange ? e.exchange + ':' : '') + e.symbol : '@{' + e.name + '}')
}

export async function restoreEntity({ id, revision }: Pick<Entity, 'id' | 'revision'>, changed: () => void) {
  await call('restore_entity', { id, revision })
  changed()
  notify('Entity restored')
}

export function searchEntities(query: string, limit = 8) {
  const input = query.trim()
  return call<Entity[]>('search_entities', {
    query: input.replace(/^[$@]\{?/, '').replace(/\}$/, ''),
    kind: input.startsWith('$') ? 'ticker' : undefined,
    limit
  })
}

export function mentionQuery(textBeforeCursor: string) {
  const match = /(?:^|[\s([{'“"‘])([$@][\p{L}][\p{L}\p{N}_.:-]{0,64}|@\{[^{}\n]{1,64})$/u.exec(
    textBeforeCursor
  )
  return match ? { query: match[1], start: textBeforeCursor.length - match[1].length } : null
}

export function splitMentions(text: string, entities: Entity[]): { text: string; entity?: Entity }[] {
  if (!entities.length || !/[$@]/.test(text)) return [{ text }]
  const lookup = new Map<string, Entity | null>()
  const normalize = (s: string) => s.trim().replace(/\s+/g, ' ').toLowerCase()
  for (const entity of entities) {
    const tokens = [entity.name, ...entity.aliases]
    if (entity.symbol) tokens.push(entity.symbol, entityToken(entity).slice(1))
    for (const input of tokens) {
      const alias = normalize(input)
      for (const key of entity.symbol ? ['@' + alias, '$' + alias] : ['@' + alias]) {
        const prev = lookup.get(key)
        lookup.set(key, prev === undefined || prev?.id === entity.id ? entity : null)
      }
    }
  }
  // Match the server's longest complete alias, keeping unresolved ties plain.
  // A fixed expression avoids compiling names and aliases into a giant regex.
  const parts: { text: string; entity?: Entity }[] = []
  let cursor = 0
  for (const match of text.matchAll(/(?:^|[^\p{L}\p{N}_@$\/\\])([@$])/gu)) {
    const marker = match[1]
    const start = match.index! + match[0].length - 1
    if (start < cursor) continue
    const tail = text.slice(start + 1, start + 501)
    const braced = marker === '@' && tail.startsWith('{')
    let end = 0
    let entity: Entity | null | undefined
    if (braced) {
      const close = tail.indexOf('}')
      if (close < 0) continue
      entity = lookup.get('@' + normalize(tail.slice(1, close)))
      end = start + close + 2
    } else {
      const re = marker === '$' ? /^[\p{L}\p{N}_.:-]+/u : /^[\p{L}\p{N}_.:-][\p{L}\p{N}_.: -]*/u
      const token = (tail.match(re)?.[0] ?? '').split(/[.:](?= )/, 1)[0]
      if (tail[token.length] === '$' || (marker === '$' && !/\p{L}/u.test(token))) continue
      let value = token.replace(/[. :\-]+$/, '')
      while (value) {
        entity = lookup.get(marker + normalize(value))
        if (entity !== undefined || marker === '$') break
        value = value.slice(0, Math.max(0, value.lastIndexOf(' '))).trimEnd()
      }
      end = start + 1 + value.length
    }
    if (!entity) continue
    if (cursor < start) parts.push({ text: text.slice(cursor, start) })
    parts.push({ text: text.slice(start, end), entity })
    cursor = end
  }
  if (cursor < text.length) parts.push({ text: text.slice(cursor) })
  return parts
}

export function getTags(kind: Kind, id: string) {
  return call<Tag[]>('list_entity_tags', { kind, id })
}

export function deadlineGroups(items: Reference[], now = new Date()) {
  const upcoming: Reference[] = [],
    past: Reference[] = []
  for (const item of items) {
    if (item.kind !== 'deadline' || !item.due_local) continue
    const when = new Date(
      item.due_utc || (item.due_local.length === 10 ? item.due_local + 'T23:59:59.999' : item.due_local)
    )
    if (item.status === 'open' && when >= now) upcoming.push(item)
    else past.push(item)
  }
  upcoming.sort((a, b) => a.due_local!.localeCompare(b.due_local!))
  past.sort((a, b) => b.due_local!.localeCompare(a.due_local!))
  return [
    { label: 'Upcoming deadlines', items: upcoming },
    { label: 'Past or completed', items: past }
  ]
}

export const originLabels: Record<string, string> = {
  mention: 'Mention',
  manual: 'Tag',
  inline: 'Inline link',
  link: 'Connection'
}
