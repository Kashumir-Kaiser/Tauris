import { withOAuth, type AuthEnv } from './auth'
import { mcp } from './mcp'
import { sync } from './sync'
import { live } from './relay'
export { WorkspaceRelay } from './relay'

export interface Bindings extends AuthEnv {
  AUTH_LIMIT: RateLimit
  RELAY: DurableObjectNamespace
}

const oauth = withOAuth<Bindings>({
  fetch(request, env, ctx) {
    // Grants issued before the expanded consent retain only their seven tools.
    const full = (ctx.props as { workspaceTools?: number }).workspaceTools === 1
    return mcp(request, env.DB, full ? env.RELAY : undefined)
  }
})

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
        url.pathname === '/sync'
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
