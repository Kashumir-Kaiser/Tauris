import { expect, test as base } from '@playwright/test'
import { execFile, spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { promisify } from 'node:util'

// Discover the actual executable paths, including on Windows or with CARGO_TARGET_DIR.
async function buildTools() {
  const { stdout } = await promisify(execFile)(
    'cargo',
    [
      'build',
      '--locked',
      '--no-default-features',
      '--manifest-path',
      'src-tauri/Cargo.toml',
      '--bin',
      'tauris-web',
      '--bin',
      'tauris-mcp',
      '--message-format=json-render-diagnostics'
    ],
    { maxBuffer: 8 * 1024 * 1024 }
  )
  const files = stdout
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line))
  function binary(name: string): string {
    const path = files.find((f) => f.target?.name === name && f.executable)?.executable
    if (!path) throw new Error('Missing build artifact for ' + name)
    return path
  }
  return { web: binary('tauris-web'), mcp: binary('tauris-mcp') }
}

// One in-flight request at a time, using the same stdio transport as a local MCP client.
async function connect(adapter: ChildProcessWithoutNullStreams) {
  const lines = createInterface({ input: adapter.stdout })[Symbol.asyncIterator]()
  let id = 0
  function send(method: string, params: object, id?: number) {
    adapter.stdin.write(JSON.stringify({ jsonrpc: '2.0', method, params, id }) + '\n')
  }
  async function request(method: string, params: object) {
    send(method, params, ++id)
    for (;;) {
      const { value, done } = await lines.next()
      if (done) throw new Error('MCP closed while waiting for ' + method)
      const reply = JSON.parse(value)
      if (!('id' in reply)) continue
      expect(reply.id).toBe(id)
      if (reply.error || reply.result?.isError) throw new Error(JSON.stringify(reply.error ?? reply.result))
      return reply.result
    }
  }
  const hello = await request('initialize', {
    protocolVersion: '2025-11-25',
    capabilities: {},
    clientInfo: { name: 'Tauris browser test', version: '1' }
  })
  expect(hello.serverInfo.name).toBe('tauris')
  send('notifications/initialized', {})
  return async (name: string, args: object) => {
    const result = await request('tools/call', { name, arguments: args })
    return result.structuredContent
  }
}

type Workspace = { origin: string; call: Awaited<ReturnType<typeof connect>> }

const test = base.extend<{ workspace: Workspace }>({
  workspace: [
    async ({}, use) => {
      const binaries = await buildTools()
      const dir = await mkdtemp(join(tmpdir(), 'tauris-sheet-mcp-'))
      const env = {
        ...process.env,
        TAURIS_DATA_DIR: dir,
        TAURIS_BACKUP_DIR: '',
        TAURIS_PORT: '0',
        TAURIS_DIST: join(process.cwd(), 'dist')
      }
      const children: ChildProcessWithoutNullStreams[] = []
      function start(file: string) {
        const processHandle = spawn(file, [], { env })
        children.push(processHandle)
        processHandle.stderr.pipe(process.stderr, { end: false })
        return processHandle
      }
      try {
        const host = start(binaries.web)
        const output = createInterface({ input: host.stdout })
        const [banner] = await once(output, 'line', { signal: AbortSignal.timeout(15_000) })
        const origin = banner.match(/^Tauris is running on (http:\/\/127\.0\.0\.1:\d+)$/)?.[1]
        if (!origin) throw new Error('Unexpected host startup message ' + banner)
        const call = await connect(start(binaries.mcp))
        await use({ origin, call })
      } finally {
        await Promise.all(
          children.map(async (child) => {
            if (child.exitCode !== null || child.signalCode !== null) return
            const closed = once(child, 'close')
            child.kill()
            await closed
          })
        )
        await rm(dir, { recursive: true, force: true, maxRetries: 3 })
      }
    },
    { timeout: 240_000 }
  ]
})

test('MCP proposals preserve in-progress edits and link an approved chart to the saved revision', async ({
  page,
  workspace: { origin, call }
}) => {
  const connected = page.waitForResponse((r) => r.url() === origin + '/changes' && r.ok())
  await page.goto(origin)
  await page.locator('nav').getByRole('button', { name: 'Settings' }).click()
  await page.locator('#local-access').click()
  const access = page.getByRole('switch', { name: 'Local MCP access' })
  await expect(access).not.toBeChecked()
  await access.click()
  await expect(access).toBeChecked()
  await connected

  const { id: deadline_id } = await call('create_deadline', {
    operation_id: 'report',
    title: 'Regional report',
    due_local: '2099-05-07',
    reminders: []
  })
  const title = 'Regional totals'
  const { id, revision } = await call('create_sheet', {
    operation_id: 'totals',
    title,
    deadline_id,
    cells: {
      A1: { raw: 'Team' },
      B1: { raw: 'Units' },
      A2: { raw: 'North' },
      B2: { raw: '4' },
      A3: { raw: 'South' },
      B3: { raw: '5' },
      A4: { raw: 'Combined' },
      B4: { raw: '=SUM(B2:B3)' }
    }
  })
  const read = () => call('read_sheet', { id, range: 'B2:B4' })
  // A background change event must trigger calculation before the user even opens the grid.
  await expect
    .poll(read)
    .toMatchObject({ revision, values_available: true, cells: { B4: { raw: '=SUM(B2:B3)', value: 9 } } })
  await page.locator('nav').getByRole('button', { name: 'Sheets', exact: true }).click()
  await page.getByRole('button', { name: 'Open ' + title, exact: true }).click()
  const cell = (name: string) => page.getByRole('gridcell', { name: new RegExp('^' + name + ', ') })
  const edits = page.getByRole('button', { name: 'Suggested edits' })
  const review = page.getByRole('dialog', { name: 'Suggested edits' })
  const accept = review.getByRole('button', { name: 'Accept changes' })
  const input = page.getByRole('textbox', { name: 'Edit B3' })
  await expect(cell('B4')).toHaveText('9')

  // Hold a real uncommitted entry open while the assistant sends a patch and retries.
  await cell('B3').dblclick()
  await input.fill('6')
  const request = {
    id,
    revision,
    operation_id: 'north',
    changes: { B2: '8' },
    reason: 'Correct the North count'
  }
  const pending = await call('propose_sheet_edit', request)
  expect(await call('propose_sheet_edit', request)).toEqual(pending)
  expect(await call('propose_sheet_edit', { ...request, operation_id: 'retry' })).toEqual(pending)
  await expect(edits).toHaveText('1')
  await expect(input).toHaveValue('6')
  expect(await read()).toMatchObject({ revision, cells: { B2: { value: 4 }, B3: { value: 5 } } })
  await input.press('Enter')
  await expect.poll(read).toMatchObject({
    revision: revision + 1,
    cells: { B2: { value: 4 }, B3: { value: 6 }, B4: { value: 10 } }
  })
  await edits.click()
  await expect(review).toContainText(request.reason)
  await expect(accept).toHaveCount(1)
  await accept.click()
  await expect(review).toBeHidden()
  await expect(cell('B4')).toHaveText('14')
  await expect.poll(read).toMatchObject({
    revision: revision + 2,
    cells: { B2: { value: 8 }, B3: { value: 6 }, B4: { value: 14 } }
  })

  // A conflicting patch must fail atomically, including the non-conflicting B2 entry.
  await cell('B3').dblclick()
  await input.fill('7')
  await call('propose_sheet_edit', {
    id,
    revision: revision + 2,
    operation_id: 'both',
    changes: { B2: '91', B3: '17' }
  })
  await expect(edits).toHaveText('1')
  await input.press('Enter')
  await expect
    .poll(read)
    .toMatchObject({ revision: revision + 3, cells: { B3: { value: 7 }, B4: { value: 15 } } })
  await edits.click()
  await accept.click()
  await expect(review).toContainText(/conflict at B3/i)
  await review.getByRole('button', { name: 'Decline' }).click()
  await expect(review).toBeHidden()
  await expect(edits).toHaveText('')
  const latest = await read()
  expect(latest).toMatchObject({
    revision: revision + 3,
    cells: { B2: { value: 8 }, B3: { value: 7 }, B4: { value: 15 } }
  })

  await page.getByTitle('Open linked document').click()
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeVisible()
  const doc = await call('read_document', { deadline_id, outline_only: true })
  await call('propose_document_edit', {
    operation_id: 'chart',
    deadline_id,
    revision: doc.revision,
    mode: 'append',
    text: '[[sheet:' + id + ':' + latest.revision + ':A1:B4:bar]]'
  })
  await expect(edits).toHaveText('1')
  await edits.click()
  const figure = page.getByRole('figure', { name: title })
  await expect(figure).toHaveCount(0)
  await page.getByRole('button', { name: 'Accept', exact: true }).click()
  await expect(figure.getByRole('img')).toBeVisible()
  const saved = await call('read_document', { deadline_id })
  expect(saved.content.content[0]).toMatchObject({
    type: 'figure',
    attrs: {
      kind: 'bar',
      sheet_id: id,
      revision: latest.revision,
      range: 'A1:B4',
      data: [
        ['Team', 'Units'],
        ['North', 8],
        ['South', 7],
        ['Combined', 15]
      ]
    }
  })
})
