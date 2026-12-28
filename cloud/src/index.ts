import { withOAuth, type AuthEnv } from './auth'
import { mcp } from './mcp'
import { desktopAuthorized, sync } from './sync'
import { live } from './relay'
export { WorkspaceRelay } from './relay'

export interface Bindings extends AuthEnv {
  AUTH_LIMIT: RateLimit
  RELAY: DurableObjectNamespace
}

const oauth = withOAuth<Bindings>({
  fetch(request, env, ctx) {
    // Never expand a grant when refreshing a token or installing a newer Worker.
    const version = (ctx.props as { workspaceTools?: number }).workspaceTools
    return mcp(request, env.DB, version === 1 || version === 2 ? env.RELAY : undefined, version === 2)
  }
})

// A fixed, read-only deployment probe. Never forward request bytes or the
// sync token to MCP. ChatGPT still needs its own OAuth grant for every tool.
async function checkInstallation(request: Request, env: Bindings) {
  if (request.method !== 'POST') return new Response(null, { status: 405 })
  if (!(await desktopAuthorized(request, env.SYNC_SECRET))) return new Response(null, { status: 401 })
  if ((request.body && request.headers.get('content-length') !== '0') || !env.RELAY)
    return new Response(null, { status: 400 })
  await env.DB.prepare('SELECT entity_index FROM operations LIMIT 0').all()
  const result = await mcp(
    new Request(new URL('/mcp', request.url), {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} })
    }),
    env.DB,
    env.RELAY
  )
  const rpc = await result.json<{ result: { tools: { name: string }[] } }>()
  return Response.json({ tools: rpc.result.tools.map((t) => t.name) })
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url)
    if (url.protocol !== 'https:' && !['localhost', '127.0.0.1'].includes(url.hostname)) {
      return new Response(null, { status: 403 })
    }
    if (
      !env.SYNC_SECRET ||
      env.SYNC_SECRET.length < 32 ||
      !env.OWNER_SECRET ||
      env.OWNER_SECRET.length < 32 ||
      env.SYNC_SECRET === env.OWNER_SECRET
    ) {
      return new Response('Configure two distinct Tauris secrets.', { status: 503 })
    }
    try {
      // Bound unauthenticated registration, consent and token requests per edge location.
      if (['/register', '/authorize', '/token'].includes(url.pathname)) {
        const key = url.pathname + ':' + (request.headers.get('CF-Connecting-IP') ?? 'local')
        if (!(await env.AUTH_LIMIT.limit({ key })).success) {
          return new Response(null, { status: 429, headers: { 'Retry-After': '60' } })
        }
      }
      const result =
        url.pathname === '/sync/catalog'
          ? await checkInstallation(request, env)
          : url.pathname === '/sync'
            ? await sync(request, env)
            : url.pathname === '/live'
              ? await live(request, env)
              : await oauth.fetch(request, env, ctx)
      const response = new Response(result.body, result)
      response.headers.set('Cache-Control', 'no-store')
      response.headers.set('X-Content-Type-Options', 'nosniff')
      return response
    } catch {
      // Never send database diagnostics, tokens or untrusted inputs to clients or logs.
      return new Response('Tauris temporarily unavailable.', { status: 503 })
    }
  }
} satisfies ExportedHandler<Bindings>
