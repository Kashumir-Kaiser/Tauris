import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js'
import { WebStandardStreamableHTTPServerTransport } from '@modelcontextprotocol/sdk/server/webStandardStreamableHttp.js'
import type { CallToolResult } from '@modelcontextprotocol/sdk/types.js'
import { z } from 'zod'
import { digest, priority, status } from './sync'

const operation_id = z
  .uuid()
  .toLowerCase()
  .describe('Fresh UUID per request. Reuse only to retry the same input.')
const title = z.string().trim().min(1).max(256)
const page = {
  limit: z.int().min(1).max(50).optional(),
  offset: z.int().nonnegative().optional()
}
const date = z.iso.date()
const due = z.union([date, z.iso.datetime({ local: true, precision: -1 }).refine((v) => v.length === 16)])
const zone = z
  .string()
  .min(1)
  .max(80)
  .refine((value) => {
    try {
      new Intl.DateTimeFormat('en', { timeZone: value })
      return !/^[+-]/.test(value)
    } catch {
      return false
    }
  })
const commands = {
  create_deadline: z.strictObject({
    operation_id,
    title,
    due_local: due.describe('YYYY-MM-DD or YYYY-MM-DDTHH:MM in the specified timezone'),
    timezone: zone.describe('IANA timezone, e.g. Asia/Ho_Chi_Minh'),
    project: title.optional(),
    priority: priority.optional(),
    reminders: z
      .array(
        z.union([
          z.strictObject({ before_minutes: z.int().min(0).max(5256000) }),
          z.strictObject({ at: z.iso.datetime({ offset: true }) })
        ])
      )
      .max(64)
      .optional()
  }),
  update_deadline: z.strictObject({
    operation_id,
    id: z.uuid().toLowerCase(),
    revision: z.int().positive(),
    status: z.literal('completed')
  }),
  create_sheet: z.strictObject({ operation_id, title, deadline_id: z.uuid().toLowerCase().optional() }),
  propose_document_edit: z.strictObject({
    operation_id,
    document_id: z.uuid().toLowerCase(),
    revision: z.int().nonnegative(),
    text: z
      .string()
      .min(1)
      .max(4000)
      .refine((v) => v.trim().length > 0)
  })
}
type Action = keyof typeof commands
type Command = z.infer<(typeof commands)[Action]>
const descriptions: Record<Action, string> = {
  create_deadline:
    'Queue a new deadline and its blank draft. Omitted reminders use Tauris defaults. Notifications require Tauris running.',
  update_deadline: 'Queue completion of an open deadline. Use its last synced id and revision.',
  create_sheet: 'Queue a blank local spreadsheet, optionally linked to a synced deadline.',
  propose_document_edit:
    'Queue new text to append for local review. Use the deadline id as document_id and document_revision as revision. This text stays in D1 until acknowledged. Never send existing file contents.'
}

const fields = 'operation_id,action,status,queued_at,finished_at,result_id'
class UserError extends Error {}

async function queue(db: D1Database, action: Action, input: Command) {
  // Re-parse into schema order for a stable fingerprint independent of client key order.
  const args = commands[action].parse(input)
  const fingerprint = btoa(
    String.fromCharCode(...new Uint8Array(await digest(JSON.stringify([action, args]))))
  )
  const id =
    'id' in args
      ? args.id
      : 'document_id' in args
        ? args.document_id
        : 'deadline_id' in args
          ? args.deadline_id
          : undefined
  let condition = 'EXISTS (SELECT 1 FROM workspace)'
  const values: (string | number)[] = [
    args.operation_id,
    action,
    fingerprint,
    JSON.stringify(args),
    new Date().toISOString()
  ]
  if (id) {
    condition += ' AND EXISTS (SELECT 1 FROM deadlines WHERE id=?'
    values.push(id)
    if ('revision' in args) {
      condition +=
        action === 'update_deadline'
          ? " AND metadata->>'status'='open' AND metadata->>'revision'=?"
          : " AND metadata->>'document_revision'=?"
      values.push(args.revision)
    }
    condition += ')'
  }
  // Atomically check the last snapshot and return the original receipt on retries,
  // even after the desktop advanced the revision or removed this deadline.
  const [, result] = await db.batch<Record<string, unknown>>([
    db
      .prepare(
        `INSERT INTO operations(operation_id,action,fingerprint,args,queued_at)
       SELECT ?,?,?,?,? WHERE ${condition}
       AND (SELECT count(*) FROM operations WHERE status='pending') < 500
       ON CONFLICT(operation_id) DO NOTHING`
      )
      .bind(...values),
    db.prepare(`SELECT ${fields},fingerprint FROM operations WHERE operation_id=?`).bind(args.operation_id)
  ])
  const row = result.results[0]
  if (!row)
    throw new UserError(
      'Check the latest synced id, status and revision, or let Tauris drain the full queue.'
    )
  if (row.fingerprint !== fingerprint)
    throw new UserError('This operation_id was already used with different input.')
  const { fingerprint: _, ...receipt } = row
  return receipt
}

function register(server: McpServer, db: D1Database) {
  function tool<S extends z.ZodRawShape>(
    name: string,
    description: string,
    inputSchema: z.ZodObject<S>,
    readOnly: boolean,
    run: (args: z.infer<z.ZodObject<S>>) => Promise<unknown>
  ) {
    server.registerTool<{}, typeof inputSchema>(
      name,
      {
        description,
        inputSchema,
        annotations: {
          readOnlyHint: readOnly,
          destructiveHint: false,
          openWorldHint: false,
          idempotentHint: true
        }
      },
      async (args): Promise<CallToolResult> => {
        try {
          const state = await db.prepare('SELECT last_sync FROM workspace').first<{ last_sync: string }>()
          if (!state)
            throw new UserError('Connect the desktop and complete its first sync before using Tauris Cloud.')
          const data = { last_sync: state.last_sync, result: await run(args as z.infer<z.ZodObject<S>>) }
          return { content: [{ type: 'text', text: JSON.stringify(data) }] }
        } catch (err) {
          return {
            isError: true,
            content: [
              {
                type: 'text',
                text:
                  err instanceof UserError
                    ? err.message
                    : 'Tauris temporarily unavailable. Retry using the same operation_id.'
              }
            ]
          }
        }
      }
    )
  }
  tool(
    'list_deadlines',
    'List last synced deadlines by local due date, excluding trash. Check list_operations separately for pending changes.',
    z.strictObject({
      ...page,
      status: status.optional(),
      project: title.optional(),
      from: date.optional(),
      to: date.optional()
    }),
    true,
    async ({ limit = 25, offset = 0, status, project, from, to }) => {
      const rows = await db
        .prepare(
          `SELECT metadata FROM deadlines
        WHERE (?1 IS NULL OR metadata->>'status'=?1) AND (?2 IS NULL OR metadata->>'project'=?2)
        AND (?3 IS NULL OR metadata->>'due_local'>=?3)
        AND (?4 IS NULL OR substr(metadata->>'due_local',1,10)<=?4)
        ORDER BY metadata->>'due_local',id LIMIT ?5 OFFSET ?6`
        )
        .bind(status ?? null, project ?? null, from ?? null, to ?? null, limit + 1, offset)
        .all<{ metadata: string }>()
      return {
        items: rows.results.slice(0, limit).map((row) => JSON.parse(row.metadata)),
        next_offset: rows.results.length > limit ? offset + limit : null
      }
    }
  )
  tool(
    'get_deadline',
    'Read one synced deadline and the revision of its local draft.',
    z.strictObject({ id: z.uuid().toLowerCase() }),
    true,
    async ({ id }) => {
      const row = await db
        .prepare('SELECT metadata FROM deadlines WHERE id=?')
        .bind(id)
        .first<string>('metadata')
      if (!row) throw new UserError('Deadline missing from the last snapshot.')
      return JSON.parse(row)
    }
  )
  tool(
    'list_operations',
    'Check pending, applied and conflicting changes, newest first. Pending means the desktop has not acknowledged the action yet. A document proposal still needs local review.',
    z.strictObject({
      ...page,
      operation_id: operation_id.optional(),
      status: z.enum(['pending', 'applied', 'conflict']).optional()
    }),
    true,
    async ({ limit = 25, offset = 0, operation_id, status }) => {
      const { results } = await db
        .prepare(
          `SELECT ${fields},args FROM operations WHERE
        (?1 IS NULL OR operation_id=?1) AND (?2 IS NULL OR status=?2)
        ORDER BY seq DESC LIMIT ?3 OFFSET ?4`
        )
        .bind(operation_id ?? null, status ?? null, limit + 1, offset)
        .all<{ args: string | null }>()
      return {
        items: results.slice(0, limit).map(({ args, ...row }) => {
          if (!args) return row
          const { text: _, ...details } = JSON.parse(args)
          return { ...row, details }
        }),
        next_offset: results.length > limit ? offset + limit : null
      }
    }
  )
  for (const action of Object.keys(commands) as Action[]) {
    tool(
      action,
      descriptions[action] + ' Pending is queued only. Check list_operations for the desktop receipt.',
      commands[action] as z.ZodObject<z.ZodRawShape>,
      false,
      (args) => queue(db, action, args as Command)
    )
  }
}

export async function mcp(request: Request, db: D1Database) {
  if (request.method !== 'POST') return new Response(null, { status: 405, headers: { Allow: 'POST' } })
  const origin = request.headers.get('Origin')
  if (origin && origin !== 'https://chatgpt.com' && origin !== new URL(request.url).origin)
    return new Response(null, { status: 403 })
  const transport = new WebStandardStreamableHTTPServerTransport({
    sessionIdGenerator: undefined,
    enableJsonResponse: true,
    maxRequestBodySize: 65536
  })
  const server = new McpServer({ name: 'tauris-cloud', version: '1.0.0' })
  register(server, db)
  await server.connect(transport)
  try {
    return await transport.handleRequest(request)
  } finally {
    await server.close()
  }
}
