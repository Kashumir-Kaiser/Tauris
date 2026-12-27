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

export async function digest(value: string) {
  return crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))
}

export async function sync(request: Request, { DB, SYNC_SECRET }: Bindings) {
  if (request.method !== 'POST') return new Response(null, { status: 405 })
  const token = request.headers.get('authorization') ?? ''
  if (!crypto.subtle.timingSafeEqual(await digest(token), await digest('Bearer ' + SYNC_SECRET))) {
    return new Response(null, { status: 401 })
  }
  if (Number(request.headers.get('content-length')) > limit) return new Response(null, { status: 413 })
  const bytes = await request.arrayBuffer()
  if (bytes.byteLength > limit) return new Response(null, { status: 413 })
  let parsed
  try {
    parsed = poll.safeParse(JSON.parse(new TextDecoder().decode(bytes)))
  } catch {
    return new Response(null, { status: 400 })
  }
  if (!parsed.success) return new Response(null, { status: 400 })
  const { workspace_id, deadlines, receipts } = parsed.data
  const now = new Date().toISOString()
  const statements: D1PreparedStatement[] = []
  // Check ownership inside every statement in the same transaction. Two PCs
  // racing on first sync cannot read each other's queue or overwrite a snapshot.
  const owns = 'EXISTS (SELECT 1 FROM workspace WHERE workspace_id=?1)'
  if (deadlines) {
    if (new Set(deadlines.map((d) => d.id)).size !== deadlines.length)
      return new Response(null, { status: 400 })
    const snapshot = JSON.stringify(deadlines)
    statements.push(
      DB.prepare('INSERT OR IGNORE INTO workspace VALUES (1,?,?)').bind(workspace_id, now),
      DB.prepare(
        `DELETE FROM deadlines WHERE ${owns}
        AND id NOT IN (SELECT value->>'id' FROM json_each(?2))`
      ).bind(workspace_id, snapshot),
      DB.prepare(
        `INSERT INTO deadlines SELECT value->>'id',value FROM json_each(?2)
        WHERE ${owns} ON CONFLICT(id) DO UPDATE SET metadata=excluded.metadata
        WHERE deadlines.metadata<>excluded.metadata`
      ).bind(workspace_id, snapshot)
    )
  }
  for (const receipt of receipts) {
    statements.push(
      DB.prepare(
        `UPDATE operations SET status=?2, result_id=?3, finished_at=?4, args=NULL
      WHERE operation_id=?5 AND status='pending' AND ${owns}`
      ).bind(workspace_id, receipt.status, receipt.id ?? null, now, receipt.operation_id)
    )
  }
  statements.push(
    DB.prepare('UPDATE workspace SET last_sync=? WHERE workspace_id=? RETURNING singleton').bind(
      now,
      workspace_id
    ),
    DB.prepare(
      `SELECT action,args FROM operations WHERE status='pending' AND ${owns} ORDER BY seq LIMIT 10`
    ).bind(workspace_id)
  )
  const results = await DB.batch<{ action: string; args: string }>(statements)
  if (!results.at(-2)!.results.length) return new Response(null, { status: 409 })
  return Response.json({
    operations: results.at(-1)!.results.map((row) => ({
      action: row.action,
      args: JSON.parse(String(row.args))
    }))
  })
}
