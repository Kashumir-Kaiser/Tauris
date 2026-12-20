// Run after npm run build and a debug build of tauris-web and tauris-mcp.
// This uses a fresh local workspace. No tunnel, ChatGPT account or API key.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { setTimeout as wait } from 'node:timers/promises'
import { chromium } from '@playwright/test'
import pdf from 'pdfmake/build/pdfmake.js'
import fonts from 'pdfmake/build/vfs_fonts.js'
import { zipSync, strToU8 } from 'fflate'

const root = fileURLToPath(new URL('../', import.meta.url))
const bin = process.env.TAURIS_TEST_BIN || join(root, 'src-tauri', 'target', 'debug')
const dir = await mkdtemp(join(tmpdir(), 'tauris-images-'))
const env = {
  ...process.env,
  TAURIS_PORT: '0',
  TAURIS_DATA_DIR: dir,
  TAURIS_BACKUP_DIR: '',
  TAURIS_DIST: process.env.TAURIS_DIST || join(root, 'dist')
}
let host, adapter, browser
function start(name) {
  return spawn(join(bin, name + (process.platform === 'win32' ? '.exe' : '')), [], {
    env,
    stdio: ['pipe', 'pipe', 'inherit']
  })
}
async function stop(child) {
  if (!child?.pid || child.exitCode !== null) return
  const stopped = once(child, 'exit')
  child.kill()
  await stopped
}

try {
  host = start('tauris-web')
  const line = String((await once(host.stdout, 'data'))[0])
  const origin = line.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0]
  assert.ok(origin, line)
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH })
  const page = await browser.newPage()
  await page.goto(origin)
  await page.getByRole('button', { name: 'New project' }).waitFor()
  async function ui(action, args = {}) {
    const reply = await page.request.post(origin + '/api', {
      headers: { Origin: origin, 'X-Tauris': '1' },
      data: { action, args: { ...args, operation_id: crypto.randomUUID() } }
    })
    assert.equal(reply.status(), 200)
    const data = await reply.json()
    assert.ok(!data.error, data.error)
    return data.result
  }
  await ui('set_preferences', { assistant: true })
  const { projects } = await ui('get_context')
  const project_id = projects[0].id
  async function upload(name, data) {
    const { upload_id } = await ui('begin_source_upload', { name, size: data.length })
    await ui('append_source_chunk', { upload_id, offset: 0, data: data.toString('base64') })
    const { id } = await ui('finish_source_upload', { project_id, upload_id })
    return id
  }

  const paper = await new Promise((resolve) =>
    pdf
      .createPdf(
        { content: ['Page one', { text: 'Page two', pageBreak: 'before' }] },
        undefined,
        undefined,
        fonts
      )
      .getBuffer(resolve)
  )
  const pdfId = await upload('paper.pdf', Buffer.from(paper))
  const png = await page.screenshot({ clip: { x: 0, y: 0, width: 72, height: 48 } })
  const slideId = await upload(
    'deck.pptx',
    Buffer.from(
      zipSync({
        'ppt/presentation.xml': strToU8('<p:presentation><p:sldId r:id="s1"/></p:presentation>'),
        'ppt/_rels/presentation.xml.rels': strToU8(
          '<Relationships><Relationship Id="s1" Type="x/slide" Target="slides/slide1.xml"/></Relationships>'
        ),
        'ppt/slides/slide1.xml': strToU8('<p:sld><a:blip r:embed="p1"/></p:sld>'),
        'ppt/slides/_rels/slide1.xml.rels': strToU8(
          '<Relationships><Relationship Id="p1" Type="x/image" Target="../media/photo.png"/></Relationships>'
        ),
        'ppt/media/photo.png': png
      })
    )
  )
  for (let i = 0; i < 100; i++) {
    if (!(await ui('list_sources', { project_id, status: 'pending' })).length) break
    await wait(150)
  }
  assert.equal((await ui('read_source', { id: pdfId, page: 2 })).pages[0].text, 'Page two')
  assert.equal((await ui('read_source', { id: slideId })).status, 'ready')

  adapter = start('tauris-mcp')
  const lines = createInterface({ input: adapter.stdout })
  let serial = 0
  async function rpc(method, params, notify = false) {
    const id = notify ? undefined : ++serial
    adapter.stdin.write(JSON.stringify({ jsonrpc: '2.0', method, id, params }) + '\n')
    if (notify) return
    const signal = AbortSignal.timeout(18000)
    for (;;) {
      const [line] = await once(lines, 'line', { signal })
      const message = JSON.parse(line)
      if (message.id !== id) continue
      assert.ok(!message.error, JSON.stringify(message.error))
      assert.ok(!message.result.isError, message.result.content?.[0]?.text)
      return message.result
    }
  }
  await rpc('initialize', {
    protocolVersion: '2025-11-25',
    capabilities: {},
    clientInfo: { name: 'MCP image test', version: '1' }
  })
  await rpc('notifications/initialized', {}, true)
  async function image(id, pageNumber) {
    const result = await rpc('tools/call', {
      name: 'read_source_image',
      arguments: { id, page: pageNumber, image: 1 }
    })
    assert.equal(result.structuredContent.ready, true, result.structuredContent.error)
    const block = result.content.find((entry) => entry.type === 'image')
    assert.equal(block.mimeType, 'image/jpeg')
    return page.evaluate(async (data) => {
      const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0))
      const bitmap = await createImageBitmap(new Blob([bytes]))
      return [bitmap.width, bitmap.height]
    }, block.data)
  }
  const [width, height] = await image(pdfId, 2)
  assert.ok(width > 1000 && height > width)
  assert.deepEqual(await image(slideId, 1), [72, 48])
  console.log('MCP image smoke passed for a PDF page and an embedded slide picture.')
} finally {
  await browser?.close()
  await stop(adapter)
  await stop(host)
  await rm(dir, { recursive: true, force: true })
}
