import { env } from 'cloudflare:workers'
import { SELF } from 'cloudflare:test'
import { beforeEach, expect, it } from 'vitest'
import { mcp } from '../src/mcp'

const workspace_id = crypto.randomUUID()
const item = {
  id: crypto.randomUUID(),
  title: 'Economics',
  due_local: '2027-03-30T15:30',
  timezone: 'Asia/Ho_Chi_Minh',
  project: 'Study',
  status: 'open',
  priority: 'normal',
  revision: 1,
  reminders: [{ before_minutes: 90 }],
  document_revision: 3
}
const create = {
  operation_id: crypto.randomUUID(),
  title: 'Exam',
  due_local: '2027-04-05',
  timezone: 'Asia/Ho_Chi_Minh'
}
const synced = { ...item, sync_status: 'synced' }

beforeEach(async () => {
  await env.DB.exec('DELETE FROM workspace; DELETE FROM operations; DELETE FROM deadlines;')
})
function poll(body: object, token = env.SYNC_SECRET) {
  return SELF.fetch('https://example.com/sync', {
    method: 'POST',
    headers: { Authorization: 'Bearer ' + token, 'content-type': 'application/json' },
    body: JSON.stringify({ workspace_id, receipts: [], ...body })
  })
}
async function exchange(body: object) {
  const res = await poll(body)
  expect(res.status).toBe(200)
  return (await res.json<{ operations: { action: string; args: object }[] }>()).operations
}
async function rpc(method: string, params: object) {
  const res = await mcp(
    new Request('https://example.com/mcp', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params })
    }),
    env.DB
  )
  expect(res.status).toBe(200)
  const response = await res.json<{
    result?: { content: { text: string }[]; isError?: boolean; tools: { name: string }[] }
    error?: unknown
  }>()
  expect(response.error).toBeUndefined()
  return response.result!
}
async function call(name: string, args: object = {}, error = false) {
  const result = await rpc('tools/call', { name, arguments: args })
  expect(!!result.isError, result.content[0].text).toBe(error)
  if (!error) return JSON.parse(result.content[0].text).result
}

it('requires desktop credentials and a single bound workspace, rejecting files or excess fields', async () => {
  expect((await poll({}, env.OWNER_SECRET)).status).toBe(401)
  expect((await poll({})).status).toBe(409)
  await call('create_deadline', create, true)
  for (const extra of [
    { description: 'private' },
    { content: 'text' },
    { file: 'secret' },
    { reminders: [{ at: 'now', extra: true }] }
  ]) {
    expect((await poll({ deadlines: [{ ...item, ...extra }] })).status).toBe(400)
  }
  expect((await poll({ deadlines: [item, item] })).status).toBe(400)
  expect((await poll({ deadlines: [{ ...item, title: 'a'.repeat(2097152) }] })).status).toBe(413)
  await exchange({ deadlines: [item] })
  await call('create_deadline', create)
  expect(
    (
      await poll({
        workspace_id: crypto.randomUUID(),
        deadlines: [],
        receipts: [{ operation_id: create.operation_id, status: 'conflict' }]
      })
    ).status
  ).toBe(409)
  expect(await exchange({})).toHaveLength(1)
  expect(await call('get_deadline', { id: item.id })).toEqual(synced)
})

it('serves only supported tools and refreshes changed or removed metadata', async () => {
  const { tools } = await rpc('tools/list', {})
  expect(tools.map((t) => t.name).sort()).toEqual([
    'create_deadline',
    'create_sheet',
    'get_deadline',
    'list_deadlines',
    'list_operations',
    'propose_document_edit',
    'update_deadline'
  ])
  const second = { ...item, id: crypto.randomUUID(), status: 'completed', due_local: '2027-04-01' }
  await exchange({ deadlines: [second, item] })
  expect(await call('list_deadlines', { limit: 1 })).toEqual({ items: [synced], next_offset: 1 })
  expect(
    (await call('list_deadlines', { from: '2027-04-01', status: 'completed', project: 'Study' })).items
  ).toEqual([{ ...second, sync_status: 'synced' }])
  expect((await call('list_deadlines', { to: '2027-03-30' })).items).toEqual([synced])
  await exchange({ deadlines: [{ ...second, revision: 2 }] })
  await call('get_deadline', { id: item.id }, true)
  expect((await call('get_deadline', { id: second.id })).revision).toBe(2)
  await exchange({ deadlines: [] })
  expect((await call('list_deadlines')).items).toEqual([])
})

it('shows queued deadlines immediately, pages them with synced items and resolves IDs after sync', async () => {
  await exchange({ deadlines: [item] })
  // The caller might supply an operation ID that is already a *different* deadline UUID.
  const early = { ...create, operation_id: item.id, due_local: '2027-03-01', project: 'Study' }
  const { deadline_id } = await call('create_deadline', early)
  expect(deadline_id).toBe('pending:' + early.operation_id)
  expect((await call('create_deadline', early)).deadline_id).toBe(deadline_id)
  const late = await call('create_deadline', create)
  const queued = await call('get_deadline', { id: deadline_id })
  expect(queued).toEqual({
    ...early,
    priority: 'normal',
    id: deadline_id,
    status: 'open',
    sync_status: 'pending'
  })
  expect(await call('get_deadline', { id: item.id })).toEqual(synced)
  expect(await call('list_deadlines', { limit: 1 })).toEqual({ items: [queued], next_offset: 1 })
  expect(await call('list_deadlines', { offset: 1, limit: 1 })).toEqual({ items: [synced], next_offset: 2 })
  expect(await call('list_deadlines', { offset: 2, limit: 1 })).toEqual({
    items: [await call('get_deadline', { id: late.deadline_id })],
    next_offset: null
  })
  expect((await call('list_deadlines', { project: 'Personal' })).items).toMatchObject([
    { id: late.deadline_id }
  ])
  expect((await call('list_deadlines', { project: 'study', to: early.due_local })).items).toEqual([queued])
  await call('create_sheet', { operation_id: crypto.randomUUID(), deadline_id, title: 'Budget' }, true)
  await call(
    'update_deadline',
    { operation_id: crypto.randomUUID(), id: deadline_id, revision: 1, status: 'completed' },
    true
  )
  const saved = { ...item, id: crypto.randomUUID(), title: early.title, due_local: early.due_local }
  await exchange({
    deadlines: [item, saved],
    receipts: [
      { operation_id: early.operation_id, status: 'applied', id: saved.id },
      { operation_id: create.operation_id, status: 'conflict' }
    ]
  })
  const resolved = { ...saved, sync_status: 'synced' }
  expect(await call('get_deadline', { id: deadline_id })).toEqual(resolved)
  expect((await call('create_deadline', early)).deadline_id).toBe(saved.id)
  expect((await call('list_deadlines')).items).toEqual([resolved, synced])
  await call('get_deadline', { id: late.deadline_id }, true)
})

it('shows a pending completion once, respects newer revisions and excludes draft text', async () => {
  await exchange({ deadlines: [item] })
  const operation_id = crypto.randomUUID()
  const complete = { operation_id, id: item.id, status: 'completed', revision: 1 }
  await call('propose_document_edit', {
    operation_id: crypto.randomUUID(),
    document_id: item.id,
    revision: 3,
    text: 'private suggestion'
  })
  await call('update_deadline', complete)
  await call('update_deadline', complete)
  await call('update_deadline', { ...complete, operation_id: crypto.randomUUID() }, true)
  const pending = { ...item, operation_id, status: 'completed', sync_status: 'pending' }
  expect((await call('list_deadlines', { status: 'open' })).items).toEqual([])
  expect((await call('list_deadlines', { status: 'completed' })).items).toEqual([pending])
  expect(await call('get_deadline', { id: item.id })).toEqual(pending)
  await exchange({ deadlines: [{ ...item, revision: 2 }] })
  expect((await call('list_deadlines')).items).toEqual([{ ...synced, revision: 2 }])
  await exchange({ receipts: [{ operation_id, status: 'conflict' }] })
  expect((await call('get_deadline', { id: item.id })).status).toBe('open')
})

it('queues with stable operation IDs, validates revisions, and scrubs text on receipt', async () => {
  await exchange({ deadlines: [item] })
  const complete = { operation_id: crypto.randomUUID(), id: item.id, status: 'completed', revision: 1 }
  const propose = {
    operation_id: crypto.randomUUID(),
    document_id: item.id,
    revision: 3,
    text: 'New text only'
  }
  const sheet = { operation_id: crypto.randomUUID(), deadline_id: item.id, title: 'Empty' }
  for (const [name, args] of [
    ['create_deadline', { ...create, due_local: '2027-02-30' }],
    ['create_deadline', { ...create, timezone: 'Secret/Zone' }],
    ['update_deadline', { ...complete, status: 'open' }],
    ['update_deadline', { ...complete, revision: 2 }],
    ['propose_document_edit', { ...propose, revision: 4 }],
    ['propose_document_edit', { ...propose, mode: 'replace' }],
    ['create_sheet', { ...sheet, cells: { A1: 123 } }]
  ] as const)
    await call(name, args, true)
  const actions = [
    { action: 'create_deadline', args: create },
    { action: 'update_deadline', args: complete },
    { action: 'propose_document_edit', args: propose },
    { action: 'create_sheet', args: sheet }
  ]
  for (const { action, args } of actions) expect((await call(action, args)).status).toBe('pending')
  await call('create_deadline', { ...create, title: 'Duplicate' }, true)
  expect(await exchange({})).toEqual(actions)
  expect(await exchange({})).toEqual(actions)
  expect(JSON.stringify(await call('list_operations'))).not.toContain(propose.text)
  const receipts = actions.map(({ args }) => ({
    operation_id: args.operation_id,
    status: args === sheet ? 'conflict' : 'applied'
  }))
  const body = { receipts, deadlines: [{ ...item, status: 'completed', revision: 2 }] }
  expect(await exchange(body)).toEqual([])
  expect(await exchange(body)).toEqual([])
  expect((await call('list_deadlines')).items).toEqual([{ ...synced, status: 'completed', revision: 2 }])
  expect((await call('update_deadline', complete)).status).toBe('applied')
  expect((await call('list_operations', { status: 'conflict' })).items).toHaveLength(1)
  expect(await env.DB.prepare('SELECT count(*) AS n FROM operations WHERE args IS NOT NULL').first('n')).toBe(
    0
  )
})

it('delivers ten at a time, in order, with no duplicates on concurrent retry', async () => {
  await exchange({ deadlines: [] })
  await Promise.all([call('create_deadline', create), call('create_deadline', create)])
  const ids = [create.operation_id]
  for (let i = 0; i < 10; ++i) {
    ids.push(crypto.randomUUID())
    await call('create_deadline', { ...create, operation_id: ids.at(-1) })
  }
  expect((await exchange({})).map((op) => (op.args as typeof create).operation_id)).toEqual(ids.slice(0, 10))
  expect(
    await exchange({
      receipts: ids.slice(0, 10).map((operation_id) => ({ operation_id, status: 'conflict' }))
    })
  ).toHaveLength(1)
})

it('accepts 5000 deadline headers and rejects overflow without replacing the snapshot', async () => {
  const deadlines = Array.from({ length: 5000 }, () => ({ ...item, id: crypto.randomUUID() }))
  await exchange({ deadlines })
  expect((await poll({ deadlines: [item, ...deadlines] })).status).toBe(400)
  expect(await env.DB.prepare('SELECT count(*) AS n FROM deadlines').first('n')).toBe(5000)
  // Exercise the bounded join even when all 500 pending changes target revision 1.
  await env.DB.prepare(
    `INSERT INTO operations(operation_id,action,fingerprint,args,queued_at)
     SELECT id, 'update_deadline','test',json_object('operation_id',id,'id',id,'revision',1,'status','completed'),'test'
     FROM deadlines LIMIT 500`
  ).run()
  expect((await call('list_deadlines', { status: 'completed', offset: 499 })).items).toHaveLength(1)
  expect((await call('list_deadlines', { status: 'open', offset: 4499 })).items).toHaveLength(1)
  await exchange({ deadlines: [item] })
  expect(await env.DB.prepare('SELECT count(*) AS n FROM deadlines').first('n')).toBe(1)
}, 15000)
