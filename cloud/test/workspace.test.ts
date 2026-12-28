import { env } from 'cloudflare:workers'
import { SELF } from 'cloudflare:test'
import { beforeEach, expect, it, vi } from 'vitest'
import type { Tool } from '@modelcontextprotocol/sdk/types.js'
import { mcp } from '../src/mcp'
import { WorkspaceRelay } from '../src/relay'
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

function sync(body: object, full = true, bulk = false) {
  return SELF.fetch('https://example.com/sync', {
    method: 'POST',
    headers: {
      Authorization: 'Bearer ' + env.SYNC_SECRET,
      ...(full ? { 'X-Tauris-Tools': '1' } : {}),
      ...(bulk ? { 'X-Tauris-Bulk': '1' } : {})
    },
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
async function rpc(method: string, params: object, full = true, relay: DurableObjectNamespace = env.RELAY) {
  const response = await mcp(
    new Request('https://example.com/mcp', {
      method: 'POST',
      headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 4, method, params })
    }),
    env.DB,
    full ? relay : undefined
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
  expect(await call('get_operation_status', { group_id, offset: 2 })).toEqual({
    items: [],
    next_offset: null
  })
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
  expect((await call('search_entities')).items).toEqual([
    { ...synced, title: synced.name, token: '@{Deposits}', sync_status: 'synced' }
  ])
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

it('matches native Unicode aliases, tickers, exact-before-prefix ordering, type filters and recency', async () => {
  const exact = {
    ...entity,
    name: 'Zeta',
    inferred: false,
    updated_at: '2026-10-01T00:00:00.000123+00:00',
    aliases: ['NGÂN  HÀNG', 'Other']
  }
  const prefix = {
    ...exact,
    id: crypto.randomUUID(),
    kind: 'topic',
    symbol: null,
    exchange: null,
    name: 'Alpha',
    inferred: true,
    updated_at: '2026-11-01T00:00:00Z',
    aliases: ['Ngân hàng khác']
  }
  const response = await sync({ entities: [exact, prefix] }, true, true)
  expect(response.status).toBe(200)
  expect(response.headers.get('X-Tauris-Bulk')).toBe('1')
  expect((await call('search_entities')).items[0]).toEqual({
    ...prefix,
    title: 'Alpha',
    token: '@{Alpha}',
    sync_status: 'synced'
  })
  for (const query of ['@{Ngân\t  Hàng}', '  @{ NGÂN HÀNG  }  ', '$abc', '$hOsE:Ab', 'zETa']) {
    expect((await call('search_entities', { query })).items[0]).toEqual({
      ...exact,
      title: 'Zeta',
      token: '$HOSE:ABC',
      sync_status: 'synced'
    })
  }
  const query = '@{Ngân Hàng}'
  expect((await call('search_entities', { query, limit: 1 })).next_offset).toBe(1)
  expect((await call('search_entities', { query, offset: 1 })).items[0].id).toBe(prefix.id)
  expect((await call('search_entities', { query, kind: 'topic' })).items[0].id).toBe(prefix.id)
  for (const q of ['hàng', 'eta', 'BC'])
    expect((await call('search_entities', { query: q })).items).toEqual([])
  await reject('search_entities', { query: 'x'.repeat(2001) })
  expect((await sync({ entities: [{ ...exact, inferred: 'true' }] }, true, true)).status).toBe(400)
  expect((await sync({ entities: [{ ...exact, updated_at: 'untrusted' }] }, true, true)).status).toBe(400)
})

it('keeps the old grant defaults while full snapshots use open/20 and inclusive, trimmed title and project filters', async () => {
  const deadlines = Array.from({ length: 21 }, (_, i) => ({
    ...deadline,
    id: crypto.randomUUID(),
    title: 'Kế hoạch ' + i,
    due_local: '2099-06-' + String(i + 1).padStart(2, '0') + 'T23:59'
  }))
  const completed = { ...deadline, status: 'completed' }
  const archived = { ...deadline, id: crypto.randomUUID(), status: 'archived' }
  expect((await sync({ deadlines: [...deadlines, completed, archived] })).status).toBe(200)
  const page = await call('list_deadlines')
  expect(page.items).toHaveLength(20)
  expect(page.next_offset).toBe(20)
  expect((await call('list_deadlines', { offset: 20 })).items[0].id).toBe(deadlines[20].id)
  expect((await call('list_deadlines', { status: 'all', limit: 100 })).items).toHaveLength(23)
  expect((await call('list_deadlines', {}, false)).items).toHaveLength(23)
  expect((await call('list_deadlines', { status: 'completed' })).items[0].id).toBe(completed.id)
  for (const query of ['  kế HOẠCH   ', ' kế hoạch  ', '1 ', '  ']) {
    const filtered = await call('list_deadlines', {
      query,
      project: ' personal ',
      from: '2099-06-02',
      to: '2099-06-02'
    })
    expect(filtered.items.map((d: typeof deadline) => d.id)).toEqual([deadlines[1].id])
  }
  await call('update_deadline', {
    operation_id: crypto.randomUUID(),
    id: deadlines[0].id,
    revision: 1,
    status: 'completed'
  })
  expect((await call('list_deadlines')).items[0].id).toBe(deadlines[1].id)
  expect((await call('list_deadlines', { status: 'completed' })).items).toHaveLength(2)
})

it('delivers a complete import only to upgraded desktops and redacts notes, associations and pending IDs', async () => {
  const operation_id = crypto.randomUUID()
  const group_id = 'import-review'
  const note = {
    title: 'Secret title',
    summary: 'Sensitive text',
    quote: 'Secret excerpt',
    tags: ['private'],
    url: 'https://example.com/private'
  }
  const entities = [
    { kind: 'topic', name: 'Hàng hóa', aliases: ['Sản phẩm'], project_id: 'personal', note },
    {
      kind: 'ticker',
      name: 'Test corp',
      symbol: 'vnm',
      exchange: 'hose',
      aliases: ['VNM', 'Milk', 'milk'],
      note: null
    }
  ]
  const args = { operation_id, group_id, entities }
  await reject('bulk_create_entities', args, false)
  const receipt = await call('bulk_create_entities', args)
  expect(receipt).toMatchObject({ operation_id, status: 'pending', count: 2 })
  expect(receipt).not.toHaveProperty('entity_id')
  expect(await call('bulk_create_entities', args)).toEqual(receipt)
  await reject('bulk_create_entities', { ...args, entities: entities.slice(1) })
  const topic = (await call('search_entities', { query: '@{SẢN PHẨM}' })).items[0]
  expect(topic).toMatchObject({
    operation_id,
    batch_index: 0,
    name: 'Hàng hóa',
    sync_status: 'pending',
    token: '@{Hàng hóa}'
  })
  const ticker = (await call('search_entities', { query: '$HOSE:VNM' })).items[0]
  expect(ticker).toMatchObject({
    operation_id,
    batch_index: 1,
    aliases: ['Milk'],
    symbol: 'VNM',
    exchange: 'HOSE',
    token: '$HOSE:VNM'
  })
  expect(topic).not.toHaveProperty('id')
  expect(ticker).not.toHaveProperty('id')
  const group = await call('get_operation_status', { group_id })
  expect(group.items).toHaveLength(1)
  expect(JSON.stringify([receipt, group, await call('list_operations'), topic, ticker])).not.toMatch(
    /private|Secret|Sensitive|project_id|_keys/
  )
  expect((await call('list_operations', {}, false)).items).toHaveLength(0)
  const receipts = [{ operation_id, status: 'conflict' }]
  for (const [full, bulk] of [
    [false, false],
    [false, true],
    [true, false]
  ]) {
    const old = await sync({ receipts }, full, bulk)
    expect(old.headers.has('X-Tauris-Bulk')).toBe(false)
    expect(await old.json()).toEqual({ operations: [] })
  }
  const upgraded = await sync({}, true, true)
  expect(upgraded.headers.get('X-Tauris-Bulk')).toBe('1')
  expect(await upgraded.json()).toEqual({ operations: [{ action: 'bulk_create_entities', args }] })
  expect(await (await sync({ receipts }, true, true)).json()).toEqual({ operations: [] })
  expect((await call('search_entities', { query: '@{SẢN PHẨM}' })).items).toEqual([])
  expect((await call('get_operation_status', { operation_id })).items[0].status).toBe('conflict')
  expect(await env.DB.prepare('SELECT args,entity_index FROM operations').first()).toEqual({
    args: null,
    entity_index: null
  })
})

it('accepts a hundred rows in one request over 64 KiB and pages through all of them', async () => {
  const operation_id = crypto.randomUUID()
  const entities = Array.from({ length: 100 }, (_, i) => ({
    kind: 'sector',
    name: 'Import ' + i,
    note: { title: 'Review', summary: 's'.repeat(850) }
  }))
  const args = { operation_id, entities }
  expect(await call('bulk_create_entities', args)).toMatchObject({ count: 100, status: 'pending' })
  const first = await call('search_entities', { query: 'Import', limit: 100 })
  expect(first.items).toHaveLength(99)
  expect(first.next_offset).toBe(99)
  expect((await call('search_entities', { query: 'Import', offset: 99 })).items).toHaveLength(1)
  expect(await (await sync({}, true, true)).json()).toEqual({
    operations: [{ action: 'bulk_create_entities', args }]
  })
  const receipts = [{ operation_id, status: 'applied' }]
  expect(await (await sync({ receipts }, true, true)).json()).toEqual({ operations: [] })
  expect((await call('bulk_create_entities', args)).status).toBe('applied')
  expect((await call('search_entities', { query: 'Import' })).items).toHaveLength(0)
})

it('rejects bad rows and nested local-only note fields before queueing anything', async () => {
  const row = { kind: 'topic', name: 'Valid' }
  const note = { title: 'Note', summary: 'Summary' }
  for (const entities of [
    [],
    Array(101).fill(row),
    [row, { ...row, name: ' ' }],
    [row, { ...row, kind: 'ticker' }],
    [{ ...row, symbol: 'XYZ' }],
    [{ ...row, aliases: ['{bad}'] }],
    [{ ...row, kind: 'other' }],
    [{ ...row, operation_id: crypto.randomUUID() }],
    ...[
      { title: 'Title' },
      { ...note, summary: ' ' },
      { ...note, body: 'private' },
      { ...note, url: 'file:///etc' },
      { ...note, tags: Array(51).fill('tag') },
      { ...note, attachment: {} },
      { ...note, entity_ids: [] }
    ].map((note) => [row, { ...row, note }])
  ]) {
    await reject('bulk_create_entities', { operation_id: crypto.randomUUID(), entities })
  }
  expect((await call('list_operations')).items).toHaveLength(0)
})

it('routes explicit local receipts past D1, distinguishes import uncertainty and never persists file URLs', async () => {
  const operation_id = crypto.randomUUID()
  await call('create_entity', { operation_id, kind: 'topic', name: 'Queued' })
  for (const origin of [undefined, 'cloud']) {
    expect(
      (await call('get_operation_status', { operation_id: operation_id.toUpperCase(), origin })).items[0]
        .status
    ).toBe('pending')
  }
  await reject('get_operation_status', { group_id: 'batch', origin: 'local' })
  await reject('get_operation_status', { operation_id, origin: 'invalid' })
  let forwarded: object | undefined
  const namespace = {
    idFromName: () => workspace_id,
    get: () => ({
      fetch: async (_url: string, options: { body: string }) => {
        forwarded = JSON.parse(options.body)
        return new Response(null, { status: 504 })
      }
    })
  } as unknown as DurableObjectNamespace
  const args = { operation_id, origin: 'local' }
  const local = await rpc('tools/call', { name: 'get_operation_status', arguments: args }, true, namespace)
  expect(local.isError).toBe(true)
  expect(forwarded).toMatchObject({ action: 'get_operation_status', args })
  const file = { file_id: 'file', download_url: 'https://example.com/signed' }
  const result = await rpc(
    'tools/call',
    { name: 'import_source', arguments: { operation_id: crypto.randomUUID(), project_id: 'personal', file } },
    true,
    namespace
  )
  expect(result.isError).toBe(true)
  expect(result.content[0].text).toMatch(/may still finish.*get_operation_status.*same operation_id/)
  expect(
    await env.DB.prepare("SELECT count(*) AS n FROM operations WHERE action='import_source'").first('n')
  ).toBe(0)
})

it('allows the desktop download budget after pickup and reports an unclaimed job separately', async () => {
  vi.useFakeTimers()
  try {
    const relay = new WorkspaceRelay()
    const job = { id: crypto.randomUUID(), args: {}, action: 'import_source' }
    const request = (path: string, payload: object) =>
      relay.fetch(new Request('https://relay/' + path, { method: 'POST', body: JSON.stringify(payload) }))
    const send = () => request('call', job)
    const received = send()
    await vi.advanceTimersByTimeAsync(1)
    const poll = await request('poll', { workspace_id })
    expect(await poll.json()).toEqual(job)
    await vi.advanceTimersByTimeAsync(181000)
    expect(await Promise.race([received, Promise.resolve('waiting')])).toBe('waiting')
    await vi.advanceTimersByTimeAsync(32000)
    expect((await received).status).toBe(504)
    const unclaimed = send()
    await vi.advanceTimersByTimeAsync(2000)
    expect((await unclaimed).status).toBe(503)
  } finally {
    vi.useRealTimers()
  }
})

it('keeps a full-sized entity snapshot searchable when lowercase expansion exceeds a D1 parameter', async () => {
  const aliases = Array.from({ length: 50 }, (_, i) => 'İ'.repeat(118) + i)
  const entities = Array.from({ length: 83 }, (_, i) => ({
    ...entity,
    id: crypto.randomUUID(),
    name: 'Snapshot ' + i,
    aliases
  }))
  expect(new TextEncoder().encode(JSON.stringify(entities)).length).toBeLessThan(1024 * 1024)
  expect((await sync({ entities }, true, true)).status).toBe(200)
  const page = await call('search_entities', { query: aliases[0], limit: 1 })
  expect(page.items[0].name).toBe('Snapshot 0')
  expect(page.next_offset).toBe(1)
  expect(await env.DB.prepare('SELECT count(*) AS n FROM entities').first('n')).toBe(83)
})

it('upgrades an existing v3 snapshot and pending writes without losing retries or links', async () => {
  // Recreate the records before the metadata index was added. In particular
  // a queued v3 creation can have no aliases property at all.
  const args = { operation_id: crypto.randomUUID(), kind: 'topic', name: 'Receivables' }
  const saved = await call('create_entity', args)
  const noteArgs = {
    operation_id: crypto.randomUUID(),
    project_id: 'personal',
    title: 'Receivables',
    summary: 'private terms',
    entity_ids: [saved.entity_id]
  }
  await call('save_research_note', noteArgs)
  await env.DB.prepare('UPDATE entities SET metadata=? WHERE id=?')
    .bind(JSON.stringify(entity), entity.id)
    .run()
  await env.DB.exec('UPDATE operations SET entity_index=NULL')
  const metadata = await call('search_entities', { query: '$HOSE:ABC' })
  expect(metadata.items[0].id).toBe(entity.id)
  const result = await call('search_entities', { query: '@{Receivables}' })
  expect(result.items).toHaveLength(1)
  expect(result.items[0].id).toBe(saved.entity_id)
  expect(await call('create_entity', args)).toEqual(saved)
  const fetched = await sync({}, true, true)
  expect((await fetched.json<{ operations: object[] }>()).operations).toEqual([
    { action: 'create_entity', args },
    { action: 'save_research_note', args: noteArgs }
  ])
  const applied = crypto.randomUUID()
  const receipts = [
    { operation_id: args.operation_id, id: applied, status: 'applied' },
    { operation_id: noteArgs.operation_id, id: crypto.randomUUID(), status: 'applied' }
  ]
  expect((await sync({ receipts }, true, true)).status).toBe(200)
  expect((await call('create_entity', args)).entity_id).toBe(applied)
  expect(await env.DB.prepare('SELECT count(*) AS n FROM operations WHERE args IS NOT NULL').first('n')).toBe(
    0
  )
})
