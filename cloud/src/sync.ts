import { z } from 'zod'
import type { Bindings } from './index'

const limit = 2 * 1024 * 1024
export const priority = z.enum(['low', 'normal', 'high'])
export const status = z.enum(['open', 'completed', 'archived'])
export const reminders = z
  .array(
    z.union([z.strictObject({ before_minutes: z.int().nonnegative() }), z.strictObject({ at: z.string() })])
  )
  .max(64)

// Keep this list paired with the local SELECT. Reject any additional properties
// even on authenticated requests so future local fields cannot silently leak.
const deadline = z.strictObject({
  id: z.uuid(),
  title: z.string(),
  project: z.string(),
  due_local: z.string(),
  timezone: z.string(),
  status,
  priority,
  reminders,
  revision: z.int().positive(),
  document_revision: z.int().nonnegative()
})
const poll = z.strictObject({
  workspace_id: z.uuid(),
  deadlines: z.array(deadline).max(5000).optional(),
  entities: z
    .array(
      z.strictObject({
        id: z.uuid(),
        kind: z.enum(['topic', 'sector', 'ticker', 'counterparty', 'macro_indicator']),
        name: z.string(),
        symbol: z.string().nullable(),
        exchange: z.string().nullable(),
        aliases: z.array(z.string()),
        inferred: z.boolean().optional(),
        updated_at: z.iso.datetime({ offset: true }).optional(),
        revision: z.int().positive()
      })
    )
    .max(5000)
    .nullish(),
  receipts: z
    .array(
      z.strictObject({
        operation_id: z.uuid(),
        status: z.enum(['applied', 'conflict']),
        id: z.uuid().optional()
      })
    )
    .max(10)
})

// SQLite lower() only folds ASCII. Mirror the desktop's entity_aliases keys
// once at sync/queue time, including unqualified and qualified tickers.
export function entityTerm(text: string) {
  return text
    .replace(/\p{White_Space}+/gu, ' ')
    .trim()
    .toLowerCase()
}
export function indexedEntity<
  T extends { name: string; aliases: string[]; symbol: string | null; exchange: string | null }
>(row: T) {
  const keys = [row.name, ...row.aliases]
  if (row.symbol) {
    keys.push(row.symbol)
    if (row.exchange) keys.push(row.exchange + ':' + row.symbol)
  }
  return { ...row, _keys: keys.map(entityTerm) }
}

export async function digest(value: string) {
  return crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))
}

export async function desktopAuthorized(request: Request, secret: string) {
  const token = request.headers.get('authorization') ?? ''
  return crypto.subtle.timingSafeEqual(await digest(token), await digest('Bearer ' + secret))
}

export async function sync(request: Request, { DB, SYNC_SECRET }: Bindings) {
  if (request.method !== 'POST') return new Response(null, { status: 405 })
  if (!(await desktopAuthorized(request, SYNC_SECRET))) {
    return new Response(null, { status: 401 })
  }
  const full = request.headers.get('X-Tauris-Tools') === '1'
  const bulk = full && request.headers.get('X-Tauris-Bulk') === '1'
  const workspace = bulk && request.headers.get('X-Tauris-Workspace') === '1'
  const max = full ? limit + 1024 * 1024 : limit
  if (Number(request.headers.get('content-length')) > max) return new Response(null, { status: 413 })
  const bytes = await request.arrayBuffer()
  if (bytes.byteLength > max) return new Response(null, { status: 413 })
  let parsed
  try {
    parsed = poll.safeParse(JSON.parse(new TextDecoder().decode(bytes)))
  } catch {
    return new Response(null, { status: 400 })
  }
  if (!parsed.success) return new Response(null, { status: 400 })
  const { workspace_id, deadlines, receipts, entities } = parsed.data
  if (!full && entities !== undefined) return new Response(null, { status: 400 })
  const now = new Date().toISOString()
  const statements: D1PreparedStatement[] = []
  // Check ownership inside every statement in the same transaction. Two PCs
  // racing on first sync cannot read each other's queue or overwrite a snapshot.
  const owns = 'EXISTS (SELECT 1 FROM workspace WHERE workspace_id=?1)'
  if (deadlines) {
    statements.push(DB.prepare('INSERT OR IGNORE INTO workspace VALUES (1,?,?)').bind(workspace_id, now))
  }
  for (const [table, rows] of [
    ['deadlines', deadlines],
    ['entities', entities]
  ] as const) {
    if (rows === undefined) continue
    if (rows && new Set(rows.map((d) => d.id)).size !== rows.length)
      return new Response(null, { status: 400 })
    // Normalizing aliases can expand a nearly full 1 MiB entity snapshot
    // past one D1 parameter. Keep all chunks in the same atomic batch.
    const records = table === 'entities' ? (entities ?? []).map(indexedEntity) : deadlines!
    statements.push(
      DB.prepare(
        `DELETE FROM ${table} WHERE ${owns}
        AND id NOT IN (SELECT value FROM json_each(?2))`
      ).bind(workspace_id, JSON.stringify(records.map((record) => record.id)))
    )
    const chunks = [records]
    while (chunks.length) {
      const chunk = chunks.pop()!
      if (!chunk.length) continue
      const snapshot = JSON.stringify(chunk)
      if (new TextEncoder().encode(snapshot).length > limit) {
        if (chunk.length === 1) return new Response(null, { status: 413 })
        const mid = Math.floor(chunk.length / 2)
        chunks.push(chunk.slice(0, mid), chunk.slice(mid))
        continue
      }
      statements.push(
        DB.prepare(
          `INSERT INTO ${table} SELECT value->>'id',value FROM json_each(?2)
          WHERE ${owns} ON CONFLICT(id) DO UPDATE SET metadata=excluded.metadata
          WHERE ${table}.metadata<>excluded.metadata`
        ).bind(workspace_id, snapshot)
      )
    }
  }
  if (entities !== undefined) {
    statements.push(
      entities === null
        ? DB.prepare(`DELETE FROM entity_snapshot WHERE ${owns}`).bind(workspace_id)
        : DB.prepare(`INSERT OR REPLACE INTO entity_snapshot SELECT 1,?2 WHERE ${owns}`).bind(
            workspace_id,
            now
          )
    )
  }
  // A legacy desktop must not receive a newer operation, forge its receipt,
  // or process later jobs that might depend on a pending project or document.
  const compatible = workspace
    ? '1'
    : bulk
      ? 'extended<=1'
      : full
        ? "extended<=1 AND action <> 'bulk_create_entities'"
        : 'extended=0'
  const beforeIncompatible = workspace
    ? '1'
    : `seq < coalesce((SELECT min(seq) FROM operations WHERE status='pending' AND NOT (${compatible})),9223372036854775807)`
  for (const receipt of receipts) {
    statements.push(
      DB.prepare(
        `UPDATE operations SET status=?2, result_id=?3, finished_at=?4, args=NULL
      WHERE operation_id=?5 AND status='pending' AND ${compatible} AND ${beforeIncompatible} AND ${owns}`
      ).bind(workspace_id, receipt.status, receipt.id ?? null, now, receipt.operation_id)
    )
  }
  statements.push(
    DB.prepare('UPDATE workspace SET last_sync=? WHERE workspace_id=? RETURNING singleton').bind(
      now,
      workspace_id
    ),
    DB.prepare(
      `SELECT action,args FROM operations WHERE status='pending' AND ${compatible} AND ${beforeIncompatible} AND ${owns} ORDER BY seq LIMIT 10`
    ).bind(workspace_id)
  )
  const results = await DB.batch<{ action: string; args: string }>(statements)
  if (!results.at(-2)!.results.length) return new Response(null, { status: 409 })
  return Response.json(
    {
      operations: results.at(-1)!.results.map((row) => ({
        action: row.action,
        args: JSON.parse(String(row.args))
      }))
    },
    {
      headers: {
        'X-Tauris-Tools': '1',
        ...(bulk ? { 'X-Tauris-Bulk': '1' } : {}),
        ...(workspace ? { 'X-Tauris-Workspace': '1' } : {})
      }
    }
  )
}
