// Node 24, no npm packages. Drive the installed WebView2 over its temporary
// loopback DevTools endpoint. Send real input through the browser event loop.
import assert from 'node:assert/strict'
import { createHash, randomBytes, X509Certificate } from 'node:crypto'
import { connect } from 'node:tls'
import { request as httpsRequest } from 'node:https'
import { writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const [, , port, phase, dir] = process.argv
if (!/^\d+$/.test(port) || !['create', 'restore', 'reopen'].includes(phase)) throw Error('Invalid arguments')

async function waitFor(label, probe, ms = 20000) {
  const end = Date.now() + ms
  while (Date.now() < end) {
    const found = await probe()
    if (found) return found
    await sleep(100)
  }
  throw Error('Timed out waiting for ' + label)
}

const observed = new Set()
function report(status) {
  if (observed.has(status)) return
  observed.add(status)
  console.log('WebView2 on loopback port ' + port + ' · ' + status)
}

const target = await waitFor(
  'the Tauris WebView2 target',
  async () => {
    try {
      const response = await fetch(`http://127.0.0.1:${port}/json/list`, {
        signal: AbortSignal.timeout(2000)
      })
      report('HTTP ' + response.status)
      const targets = await response.json()
      const pages = targets.filter((t) => t.type === 'page')
      const origins = pages.map((t) => {
        if (/^https?:\/\/tauri\.localhost\//.test(t.url)) return 'Tauris'
        if (t.url === 'about:blank') return 'blank'
        if (t.url.startsWith('chrome-error:')) return 'browser error'
        return 'other'
      })
      report(targets.length + ' targets, pages ' + JSON.stringify(origins))
      return targets.find((t) => t.type === 'page' && /^https?:\/\/tauri\.localhost\//.test(t.url))
    } catch (error) {
      report(error.cause?.code || error.name)
      return false // WebView2 is still starting.
    }
  },
  45000
)

const endpoint = new URL(target.webSocketDebuggerUrl)
if (
  !['localhost', '127.0.0.1'].includes(endpoint.hostname) ||
  endpoint.port !== port ||
  endpoint.protocol !== 'ws:'
)
  throw Error('Expected a local WebView2 target')
endpoint.hostname = '127.0.0.1'
const socket = new WebSocket(endpoint)
let seq = 0
const pending = new Map()
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data)
  if (message.method === 'Runtime.exceptionThrown') console.error(message.params.exceptionDetails)
  pending.get(message.id)?.(message)
}
function send(method, params = {}) {
  const id = ++seq
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => reject(Error(method + ' timed out')), 15000)
    pending.set(id, (message) => {
      clearTimeout(timeout)
      pending.delete(id)
      if (message.error) reject(Error(message.error.message))
      else resolve(message.result)
    })
    socket.send(JSON.stringify({ method, params, id }))
  })
}
async function evaluate(expression) {
  const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true })
  if (exceptionDetails) throw Error(exceptionDetails.exception?.description || exceptionDetails.text)
  return result.value
}
const query = (selector) => 'document.querySelector(' + JSON.stringify(selector) + ')'
async function click(selector) {
  const point = await waitFor(selector, () =>
    evaluate(`(() => {
    const el = ${query(selector)}
    if (!el || el.disabled || el.closest('[inert]')) return
    el.scrollIntoView({block:'center',inline:'nearest'})
    const rect=el.getBoundingClientRect()
    const x=rect.x+rect.width/2, y=rect.y+rect.height/2
    if (el.contains(document.elementFromPoint(x,y))) return {x,y}
  })()`)
  )
  for (const type of ['mousePressed', 'mouseReleased'])
    await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 })
}
async function typeInto(selector, text) {
  await click(selector)
  await waitFor('focus on ' + selector, () => evaluate(`document.activeElement === ${query(selector)}`))
  await send('Input.insertText', { text })
}
function textIn(selector, value) {
  return waitFor(selector + ' to contain ' + value, () =>
    evaluate(`${query(selector)}?.textContent.includes(${JSON.stringify(value)})`)
  )
}
async function cell(id, text) {
  await click('#cell-' + id)
  await typeInto('[aria-label="Formula bar"]', text)
  for (const type of ['keyDown', 'keyUp'])
    await send('Input.dispatchKeyEvent', { type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 })
}
async function capture(name) {
  const { data } = await send('Page.captureScreenshot', { format: 'png' })
  await writeFile(join(dir, name + '.png'), Buffer.from(data, 'base64'))
}

const command = async (action, args = {}) => {
  const { result, exceptionDetails } = await send('Runtime.evaluate', {
    expression: 'window.__TAURI_INTERNALS__.invoke("request",' + JSON.stringify({ action, args }) + ')',
    awaitPromise: true,
    returnByValue: true
  })
  if (exceptionDetails) throw Error(action + ' failed')
  return result.value
}
async function checkChatGPT() {
  assert.equal((await command('native_status')).chatgpt, true)
  const status = await command('chatgpt_status', { detect: true })
  assert.equal(status.state, 'unconfigured')
  assert.equal(status.detected, 'tunnel_aaaabbbbccccdddd1111222233334444')
  assert.equal(status.other_client, false)
  assert.ok(!JSON.stringify(status).includes('synthetic'))
  await click('nav button[aria-label="Settings"]')
  await textIn('#cloud-title', 'Tauris Cloud')
  await click('#local-access')
  await textIn('.connection', 'Turn on local MCP access')
  await click('#assistant')
  await click('.connection .heading button')
  await waitFor('detected ID', () =>
    evaluate(`${query('#tunnel-id')}?.value === ${JSON.stringify(status.detected)}`)
  )
  assert.equal(await evaluate('document.querySelectorAll(".connection input[type=password]").length'), 0)
  await capture('chatgpt-setup')
  await click('.connection form button[type=button]')
  await click('#assistant')
  await textIn('.connection', 'Turn on local MCP access')
  assert.equal((await command('get_settings')).assistant, false)
  assert.equal((await command('chatgpt_status')).tunnel_id, null)
  console.log('Windows setup detected only the ID and cancellation left the tunnel off.')
}

// Exercise the actual installed HTTPS server on the disposable runner. Only
// the first TLS handshake is unauthenticated. It sends no application data.
async function checkPhone() {
  assert.equal((await command('phone_status')).enabled, false)
  const service = await command('phone_enable', { enabled: true })
  assert.equal(service.error, null)
  try {
    const { pairing, qr } = await command('phone_pair')
    assert.ok(qr.startsWith('data:image/svg+xml;base64,'))
    const { host, port, pin, code } = pairing
    const token = randomBytes(32).toString('hex')
    const hash = (data) => createHash('sha256').update(data).digest('hex')
    const ca = await new Promise((resolve, reject) => {
      const c = connect({ host, port, rejectUnauthorized: false }, () => {
        const cert = c.getPeerCertificate().raw
        c.end()
        if (hash(cert) !== pin) return reject(Error('Unexpected server certificate'))
        resolve(new X509Certificate(cert).toString())
      })
      c.on('error', reject)
    })
    const request = (path, method = 'GET', data, auth = true) =>
      new Promise((resolve, reject) => {
        const headers = {}
        if (auth) headers.Authorization = 'Bearer ' + token
        if (data) headers['Content-Type'] = 'application/json'
        const q = httpsRequest(
          {
            host,
            port,
            ca,
            servername: 'tauris.local',
            allowPartialTrustChain: true,
            headers,
            path: '/phone/v1/' + path,
            method,
            agent: false,
            timeout: 8000
          },
          (r) => {
            const chunks = []
            r.on('data', (chunk) => chunks.push(chunk))
            r.on('end', () => resolve({ status: r.statusCode, body: Buffer.concat(chunks) }))
            r.on('error', reject)
          }
        )
        q.on('timeout', () => q.destroy(Error('Phone request timed out')))
        q.on('error', reject)
        q.end(data ? JSON.stringify(data) : undefined)
      })
    const pair = () => request('pair', 'POST', { code, token, name: 'Android test' }, false)
    assert.equal((await pair()).status, 202)
    assert.equal((await request('manifest')).status, 401)
    const { pending } = await command('phone_status')
    assert.equal(pending.name, 'Android test')
    await command('phone_approve', { id: pending.id })
    assert.equal((await pair()).status, 200)
    const read = async (path, expected) => {
      const reply = await request(path)
      assert.equal(reply.status, 200)
      if (expected) assert.equal(hash(reply.body), expected)
      return JSON.parse(reply.body)
    }
    const manifest = await read('manifest')
    assert.equal(manifest.v, 1)
    const [task] = await read('deadlines', manifest.deadlines)
    assert.equal(task.title, deadline)
    const doc = manifest.documents.find((d) => d.deadline_id === task.id)
    assert.ok(JSON.stringify((await read('documents/' + doc.id, doc.hash)).content).includes(draft))
    const sheet = manifest.sheets.find((s) => s.deadline_id === task.id)
    const path = 'sheets/' + sheet.id
    assert.equal((await read(path, sheet.hash)).cells.B1.value, 42)
    assert.equal((await request(path, 'PUT', {})).status, 405)
    assert.equal((await request('api', 'POST', {})).status, 404)
    assert.deepEqual(manifest, await read('manifest'))
    await command('phone_revoke', { id: pending.id })
    assert.equal((await request('manifest')).status, 401)
    console.log('Phone TLS, approval, read-only document and sheet sync, and revocation passed.')
  } finally {
    await command('phone_enable', { enabled: false })
  }
}

const deadline = 'Quarterly review'
const draft = 'Verify revenue in the linked spreadsheet.'
const body = '[aria-label="Document body"]'
const linked = '[aria-label="Sheets for this deadline"]'

try {
  await new Promise((resolve, reject) => {
    socket.onopen = resolve
    socket.onerror = () => reject(Error('Could not connect to WebView2'))
  })
  await send('Runtime.enable')
  await waitFor('native IPC', () => evaluate('typeof window.__TAURI_INTERNALS__?.invoke === "function"'))
  if (phase === 'create') {
    await textIn('.agenda', 'Plan your first deadline')
    await capture('01-first-launch')
    await click('button[aria-label="New deadline"]')
    await typeInto('input[aria-label="Deadline title"]', deadline)
    await click('dialog.calendar-dialog footer button.primary')
    await typeInto(body, draft)
    await textIn(body, draft)
    await textIn('.save-state', 'Saved locally')
    await capture('02-draft')
    await click(linked)
    await click('.heading button.primary')
    await cell('A1', '21')
    await textIn('#cell-A1', '21')
    await cell('B1', '=A1*2')
  } else if (phase === 'reopen') {
    await click('.task-name[title="' + deadline + '"]')
    await textIn(body, draft)
    await click(linked)
    await click('.item button.open')
  }
  await textIn('#cell-B1', '42')
  await waitFor('the original formula', () => evaluate(`${query('#cell-B1')}?.title === '=A1*2'`))
  await textIn('.workspace .status', 'Saved locally')
  if (phase === 'create') await checkPhone()
  await capture('sheet-' + phase)
  console.log(phase + ' passed. Linked sheet formula =A1*2 returned 42.')
  if (phase === 'reopen') await checkChatGPT()
  if (phase !== 'create')
    await evaluate(
      "void setTimeout(() => window.__TAURI_INTERNALS__.invoke('request', {action:'quit_app', args:{}}), 200)"
    )
} catch (error) {
  if (socket.readyState === WebSocket.OPEN) {
    console.error(
      await evaluate('document.body.innerText.slice(0,1500)').catch(() => 'No page text available.')
    )
    await capture('failed-' + phase).catch(() => {})
  }
  throw error
} finally {
  socket.close()
}
