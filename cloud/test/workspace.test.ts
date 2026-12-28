import { env } from 'cloudflare:workers'
import { SELF } from 'cloudflare:test'
import { beforeEach, expect, it } from 'vitest'
import type { Tool } from '@modelcontextprotocol/sdk/types.js'
import { mcp } from '../src/mcp'
import desktop from '../src/desktop-tools.json'
import { queued } from '../src/catalog'

const workspace_id = crypto.randomUUID()
const entity = {
  id: crypto.randomUUID(),
  kind: 'ticker',
  name: 'Example Corp',
  symbol: 'ABC',
  exchange: 'HOSE',
  aliases: ['Example Inc'],
  revision: 1
}
const deadline = {
  id: crypto.randomUUID(),
  title: 'Exam',
  project: 'Personal',
  priority: 'normal',
  due_local: '2099-06-01',
  timezone: 'Asia/Ho_Chi_Minh',
  status: 'open',
  revision: 1,
  document_revision: 0,
  reminders: []
}

function sync(body: object, full = true) {
  return SELF.fetch('https://example.com/sync', {
    method: 'POST',
    headers: { Authorization: 'Bearer ' + env.SYNC_SECRET, ...(full ? { 'X-Tauris-Tools': '1' } : {}) },
    body: JSON.stringify({ workspace_id, receipts: [], ...body })
  })
}
beforeEach(async () => {
  await env.DB.exec(
    'DELETE FROM workspace; DELETE FROM operations; DELETE FROM deadlines; DELETE FROM entities; DELETE FROM entity_snapshot;'
  )
  const response = await sync({ deadlines: [deadline], entities: [entity] })
  expect(response.status).toBe(200)
  expect(response.headers.get('X-Tauris-Tools')).toBe('1')
})
async function rpc(method: string, params: object, full = true) {
  const response = await mcp(
    new Request('https://example.com/mcp', {
      method: 'POST',
      headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 4, method, params })
    }),
    env.DB,
    full ? env.RELAY : undefined
  )
  expect(response.status).toBe(200)
  const { result } = await response.json<{
    result: { tools: Tool[]; content: { text: string }[]; isError?: boolean }
  }>()
  return result
}
async function call(name: string, args: object = {}, full = true) {
  const result = await rpc('tools/call', { name, arguments: args }, full)
  expect(result.isError, result.content[0].text).toBeFalsy()
  return JSON.parse(result.content[0].text).result
}
async function reject(name: string, args: object, full = true) {
  const result = await rpc('tools/call', { name, arguments: args }, full)
  expect(result.isError).toBe(true)
}

it('exposes every Rust tool and property, preserves annotations and routes every write explicitly', async () => {
  const { tools } = await rpc('tools/list', {})
  expect(tools.map((t) => t.name).sort()).toEqual([...desktop.map((t) => t.name), 'list_operations'].sort())
  for (const local of desktop) {
    const cloud = tools.find((t) => t.name === local.name)!
    expect(cloud.annotations).toEqual(local.annotations)
    expect(Object.keys(cloud.inputSchema.properties ?? {})).toEqual(
      expect.arrayContaining(Object.keys(local.inputSchema.properties ?? {}))
    )
    expect(queued.has(local.name)).toBe(!local.annotations.readOnlyHint && local.name !== 'import_source')
  }
  expect(tools.find((t) => t.name === 'import_source')!._meta?.['openai/fileParams']).toEqual(['file'])
  expect(JSON.stringify(tools.find((t) => t.name === 'update_deadline'))).not.toContain('"open"')
  expect((await rpc('tools/list', {}, false)).tools).toHaveLength(7)
  await reject('search_entities', {}, false)
  await reject('create_entity', { operation_id: crypto.randomUUID(), name: 'A', kind: 'topic' }, false)
})

it('uses typed pending references, redacts private fields and does not deliver new writes to old desktops', async () => {
  const operation_id = crypto.randomUUID()
  const group_id = crypto.randomUUID()
  const args = { operation_id, group_id, name: 'Deposits', kind: 'topic', aliases: ['Term deposit'] }
  const { entity_id } = await call('create_entity', args)
  expect(entity_id).toBe('pending:' + operation_id)
  expect((await call('search_entities', { query: 'TERM' })).items[0].id).toBe(entity_id)
  const note = {
    operation_id: crypto.randomUUID(),
    group_id,
    title: 'Notes',
    summary: 'private',
    quote: 'excerpt',
    entity_ids: [entity_id]
  }
  const saved = await call('save_research_note', note)
  expect(saved.note_id).toBe('pending:' + note.operation_id)
  expect(await call('save_research_note', note)).toEqual(saved)
  await reject('save_research_note', { ...note, title: 'Different' })
  const status = await call('get_operation_status', { group_id })
  expect(status.items).toHaveLength(2)
  expect(JSON.stringify([status, await call('list_operations')])).not.toMatch(/private|excerpt/)
  expect((await call('list_operations', {}, false)).items).toEqual([])
  const id = crypto.randomUUID()
  const receipts = [
    { operation_id, status: 'applied', id },
    { operation_id: note.operation_id, status: 'conflict' }
  ]
  expect(await (await sync({ receipts }, false)).json()).toEqual({ operations: [] })
  expect(await (await sync({})).json()).toEqual({
    operations: [
      { action: 'create_entity', args },
      { action: 'save_research_note', args: { ...note, project_id: 'personal' } }
    ]
  })
  const synced = {
    id,
    name: 'Deposits',
    kind: 'topic',
    aliases: ['Term deposit'],
    exchange: null,
    symbol: null,
    revision: 1
  }
  expect(await (await sync({ receipts, entities: [synced] })).json()).toEqual({ operations: [] })
  expect((await call('create_entity', args)).entity_id).toBe(id)
  expect((await call('search_entities')).items).toEqual([{ ...synced, sync_status: 'synced' }])
  expect(await env.DB.prepare('SELECT count(*) AS n FROM operations WHERE args IS NOT NULL').first('n')).toBe(
    0
  )
})

it('accepts only explicit metadata, respects workspace ownership and evicts overflowed entity snapshots', async () => {
  expect((await sync({ entities: [{ ...entity, body: 'local' }] })).status).toBe(400)
  expect((await sync({ entities: [entity, entity] })).status).toBe(400)
  expect((await sync({ entities: [] }, false)).status).toBe(400)
  expect((await sync({ workspace_id: crypto.randomUUID(), entities: [] })).status).toBe(409)
  for (const query of ['example inc', 'HOSE:abc', 'EXAMPLE CORP'])
    expect((await call('search_entities', { query })).items[0].id).toBe(entity.id)
  expect((await sync({ entities: null })).status).toBe(200)
  expect(await env.DB.prepare('SELECT count(*) AS n FROM entities').first('n')).toBe(0)
  expect(await env.DB.prepare('SELECT * FROM entity_snapshot').first()).toBeNull()
  expect((await call('list_deadlines')).items).toHaveLength(1)
})

it('never queues untyped fields, direct edits, unsafe transitions, or local admin actions', async () => {
  const operation_id = crypto.randomUUID()
  for (const [name, args] of [
    ['create_entity', { kind: 'ticker', name: 'Missing symbol' }],
    ['create_entity', { kind: 'topic', name: 'X', exchange: 'ABC' }],
    ['save_research_note', { title: 'Evidence', body: 'owner-only' }],
    ['update_deadline', { id: deadline.id, revision: 1, status: 'open' }],
    ['update_deadline', { id: deadline.id, revision: 1, status: 'trashed' }],
    ['create_sheet', { title: 'T', cells: { A1: { raw: '1', image: 'local' } } }],
    ['propose_sheet_edit', { id: entity.id, revision: 1, changes: {} }],
    ['review_suggestion', { id: entity.id }],
    ['read_file', { path: 'example' }],
    ['restore_backup', {}]
  ] as const)
    await reject(name, { operation_id, ...args })
  expect((await call('list_operations')).items).toEqual([])
})

it('shows reschedules without exposing private descriptions or marking the deadline complete', async () => {
  const group_id = crypto.randomUUID()
  await call('update_deadline', {
    operation_id: crypto.randomUUID(),
    group_id,
    id: deadline.id,
    revision: 1,
    title: 'Moved',
    description: 'private',
    due_local: '2099-07-01'
  })
  await call('create_deadline', {
    operation_id: crypto.randomUUID(),
    group_id,
    title: 'Private reading',
    description: 'private',
    due_local: '2099-07-02',
    timezone: deadline.timezone
  })
  expect((await call('list_deadlines', { query: 'mov', from: '2099-07-01' })).items[0]).toMatchObject({
    status: 'open',
    sync_status: 'pending',
    title: 'Moved'
  })
  for (const full of [false, true]) {
    const result = await call('list_deadlines', {}, full)
    expect(result.items).toHaveLength(2)
    expect(JSON.stringify(result)).not.toMatch(/private|group_id/)
  }
})

it('isolates desktop long polls from foreign credentials, unpaired workspaces and public callers', async () => {
  async function poll(token: string, id: string) {
    return SELF.fetch('https://example.com/live', {
      method: 'POST',
      headers: { Authorization: 'Bearer ' + token },
      body: JSON.stringify({ workspace_id: id })
    })
  }
  expect((await poll(env.OWNER_SECRET, workspace_id)).status).toBe(401)
  expect((await poll(env.SYNC_SECRET, crypto.randomUUID())).status).toBe(409)
  expect((await SELF.fetch('https://example.com/live')).status).toBe(405)
  expect((await SELF.fetch('https://example.com/call', { method: 'POST' })).status).toBe(404)
})
