import { z } from 'zod'
import type { Bindings } from './index'
import { desktopAuthorized } from './sync'
import { liveWrites } from './catalog'

// One in-memory rendezvous per paired workspace. Only the Worker has a
// binding. Never use Durable Object storage, D1, KV or logs for live replies.
type Job = { id: string; action: string; args: Record<string, unknown> }
type CallResult = z.infer<typeof reply> | 'upgrade'
type Waiter<T> = (value: T | null) => void
const reply = z.strictObject({
  id: z.uuid(),
  result: z.unknown().optional(),
  error: z.string().optional()
})
const poll = z.strictObject({ workspace_id: z.uuid(), reply: reply.optional() })

export class WorkspaceRelay {
  private desktop?: Waiter<Job>
  private waiting = new Map<string, { job: Job; workspace: boolean }>()
  private calls = new Map<string, Waiter<CallResult>>()
  private wake = false

  private dispatch(freshPoll = false, workspace = false) {
    if (!this.desktop) return
    // The desktop parser is strict. Drop calls that this fresh poll cannot
    // serve, without putting their names or arguments on an older transport.
    let next = this.waiting.values().next().value
    while (freshPoll && !workspace && next?.workspace) {
      this.waiting.delete(next.job.id)
      this.calls.get(next.job.id)?.('upgrade')
      next = this.waiting.values().next().value
    }
    let job = next?.job
    if (this.wake) {
      this.wake = false
      job = { id: crypto.randomUUID(), action: 'sync', args: {} }
    } else if (job && !freshPoll) {
      // A socket can survive an abrupt PC shutdown until its next write.
      // Send a content-free probe and deliver the job only on a fresh poll.
      job = { id: crypto.randomUUID(), action: 'ping', args: {} }
    }
    if (!job) return
    this.waiting.delete(job.id)
    this.desktop(job)
    this.desktop = undefined
  }

  async fetch(request: Request) {
    const workspace = request.headers.get('X-Tauris-Workspace') === '1'
    switch (new URL(request.url).pathname) {
      case '/wake':
        this.wake = true
        this.dispatch()
        return new Response(null, { status: 204 })
      case '/poll': {
        const { reply } = await request.json<z.infer<typeof poll>>()
        if (reply) this.calls.get(reply.id)?.(reply)
        // A replacement desktop poll supersedes a dropped connection.
        this.desktop?.(null)
        let timer: ReturnType<typeof setTimeout>
        let deliver: Waiter<Job>
        const next = new Promise<Job | null>((resolve) => {
          this.desktop = deliver = resolve
          timer = setTimeout(() => resolve(null), 20000)
        })
        const cancel = () => deliver(null)
        if (request.signal.aborted) cancel()
        else {
          request.signal.addEventListener('abort', cancel, { once: true })
          this.dispatch(true, workspace)
        }
        try {
          const job = await next
          return job ? Response.json(job) : new Response(null, { status: 204 })
        } finally {
          clearTimeout(timer!)
          request.signal.removeEventListener('abort', cancel)
          if (this.desktop === deliver!) this.desktop = undefined
        }
      }
      case '/call': {
        const job = await request.json<Job>()
        if (this.calls.size >= 8) return new Response(null, { status: 429 })
        let timer: ReturnType<typeof setTimeout>
        this.waiting.set(job.id, { job, workspace })
        const response = new Promise<CallResult | null>((resolve) => {
          this.calls.set(job.id, resolve)
          // Give a desktop cycling between polls time to reconnect. If no
          // one picked up the job, drop it rather than queueing a file read.
          timer = setTimeout(() => {
            if (this.waiting.has(job.id)) resolve(null)
            // The desktop allows 180 seconds for an attachment download.
            // Leave time to commit the source and return the receipt.
            else timer = setTimeout(() => resolve(null), liveWrites.has(job.action) ? 210000 : 12000)
          }, 1600)
        })
        this.dispatch()
        try {
          const data = await response
          if (data === 'upgrade') return new Response(null, { status: 426 })
          return data
            ? Response.json(data)
            : new Response(null, { status: this.waiting.has(job.id) ? 503 : 504 })
        } finally {
          clearTimeout(timer!)
          this.calls.delete(job.id)
          this.waiting.delete(job.id)
        }
      }
      default:
        return new Response(null, { status: 404 })
    }
  }
}

export function relay(namespace: DurableObjectNamespace, workspace: string) {
  return namespace.get(namespace.idFromName(workspace))
}

// Expose only the reply-and-wait side of the rendezvous to the desktop.
// Authenticate before parsing and never forward caller-selected URLs.
export async function live(request: Request, env: Bindings) {
  if (request.method !== 'POST') return new Response(null, { status: 405 })
  if (!(await desktopAuthorized(request, env.SYNC_SECRET))) return new Response(null, { status: 401 })
  const max = 8 * 1024 * 1024 + 1024
  if (Number(request.headers.get('content-length')) > max) return new Response(null, { status: 413 })
  const bytes = await request.arrayBuffer()
  if (bytes.byteLength > max) return new Response(null, { status: 413 })
  let data
  try {
    data = poll.parse(JSON.parse(new TextDecoder().decode(bytes)))
  } catch {
    return new Response(null, { status: 400 })
  }
  const workspace = await env.DB.prepare('SELECT workspace_id FROM workspace').first('workspace_id')
  if (workspace !== data.workspace_id) return new Response(null, { status: 409 })
  return relay(env.RELAY, data.workspace_id).fetch('https://relay/poll', {
    method: 'POST',
    headers: request.headers.get('X-Tauris-Workspace') === '1' ? { 'X-Tauris-Workspace': '1' } : {},
    body: bytes,
    signal: request.signal
  })
}
