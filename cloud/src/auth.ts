import {
  AuthorizationError,
  OAuthError,
  OAuthProvider,
  type OAuthHelpers,
  type OAuthResourceAuth
} from '@cloudflare/workers-oauth-provider'

export interface AuthEnv {
  DB: D1Database
  OAUTH_KV: KVNamespace
  OWNER_SECRET: string
  SYNC_SECRET: string
}

const scope = 'tauris'
const scopes = [scope, 'offline_access']
const encode = (value: string) => new TextEncoder().encode(value)
const digest = (value: string) => crypto.subtle.digest('SHA-256', encode(value))

// Tie encrypted OAuth grants to this installation. Rotating the owner secret
// invalidates existing access and refresh tokens without clearing the whole KV.
async function ownerTag(env: AuthEnv) {
  return btoa(String.fromCharCode(...new Uint8Array(await digest(env.OWNER_SECRET))))
}

function chatGptCallback(uri: unknown) {
  return (
    typeof uri === 'string' &&
    (uri === 'https://chatgpt.com/connector_platform_oauth_redirect' ||
      /^https:\/\/chatgpt\.com\/connector\/oauth\/[a-zA-Z0-9_-]+$/.test(uri))
  )
}

function escapeHtml(text: string) {
  return text.replace(/[&<>"']/g, (char) => `&#${char.charCodeAt(0)};`)
}

// The launcher issues a short-lived code through the authenticated D1 API.
// Rotating the owner secret also invalidates any unused code.
async function validCredential(value: string, env: AuthEnv) {
  if (crypto.subtle.timingSafeEqual(await digest(value), await digest(env.OWNER_SECRET))) return true
  if (!/^tc-[0-9a-f]{24}$/.test(value)) return false
  const key = await crypto.subtle.importKey(
    'raw',
    encode(env.OWNER_SECRET),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign']
  )
  const signature = await crypto.subtle.sign('HMAC', key, encode(value))
  const verifier = btoa(String.fromCharCode(...new Uint8Array(signature)))
  const used = await env.DB.prepare(
    'DELETE FROM pairing WHERE singleton=1 AND verifier=? AND expires>unixepoch() RETURNING singleton'
  )
    .bind(verifier)
    .first()
  return !!used
}

async function authorize(request: Request, env: AuthEnv, oauth: OAuthHelpers) {
  const url = new URL(request.url)
  if (url.pathname !== '/authorize') return new Response(null, { status: 404 })
  if (request.method === 'GET') {
    const auth = await oauth.parseAuthRequest(request)
    if (
      !chatGptCallback(auth.redirectUri) ||
      !auth.codeChallenge ||
      auth.codeChallengeMethod !== 'S256' ||
      auth.scope.some((s) => !scopes.includes(s)) ||
      (auth.scope.length && !auth.scope.includes(scope))
    )
      return new Response('Invalid Tauris authorization request.', { status: 400 })
    if (!auth.scope.length) auth.scope = [scope]
    const client = await oauth.describeConsent(auth)
    const { handle, headers } = await oauth.beginConsent(auth)
    headers.set('Content-Type', 'text/html; charset=utf-8')
    headers.set('Referrer-Policy', 'same-origin')
    headers.set(
      'Content-Security-Policy',
      "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self' https://chatgpt.com"
    )
    return new Response(
      `<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Connect Tauris</title>
<main>
  <h1>Connect Tauris to ChatGPT?</h1>
  <p>Continue only if you started this connection from your own ChatGPT account.</p>
  <p>Client name (unverified) <bdi>${escapeHtml(client.clientName)}</bdi>. The authorization code goes to <strong>chatgpt.com</strong>.</p>
  <p>ChatGPT will be able to read synced deadlines and queue status, queue new deadlines and completions, create blank sheets, and propose text additions. Existing file contents stay on your computer.</p>
  <p>Requested permissions <code>${escapeHtml(auth.scope.join(' '))}</code>. Access can continue while your computer is offline.</p>
  <form method="post" action="/authorize">
    <input type="hidden" name="handle" value="${escapeHtml(handle)}">
    <label>Tauris setup code or owner secret <input type="password" autocomplete="off" name="secret" required></label>
    <button name="decision" value="allow">Allow access</button>
    <button name="decision" value="deny" formnovalidate>Cancel</button>
  </form>
</main></html>`,
      { headers }
    )
  }
  if (request.method !== 'POST') return new Response(null, { status: 405 })
  if (
    request.headers.get('Origin') !== url.origin ||
    !request.headers.get('Content-Type')?.startsWith('application/x-www-form-urlencoded')
  ) {
    return new Response(null, { status: 403 })
  }
  const form = new URLSearchParams(await request.text())
  const handle = form.get('handle') ?? ''
  if (form.get('decision') !== 'allow') {
    const denied = await oauth.denyConsent(request, handle)
    return new Response(null, { status: 303, headers: denied.headers })
  }
  if (!(await validCredential(form.get('secret') ?? '', env))) {
    return new Response('Access denied. Go back and try again.', { status: 403 })
  }
  // The single-use handle is bound to this browser. All grant details come
  // from the provider's stored, validated request, never from the form.
  const approved = await oauth.approveConsent(request, handle)
  const { redirectTo } = await oauth.completeAuthorization({
    request: approved.request,
    userId: 'owner',
    metadata: {},
    scope: approved.request.scope,
    props: { ownerTag: await ownerTag(env) }
  })
  approved.headers.set('Location', redirectTo)
  return new Response(null, { status: 303, headers: approved.headers })
}

type Handler<E> = Required<Pick<ExportedHandler<E>, 'fetch'>>

export function withOAuth<E extends AuthEnv>(handler: Handler<E>): Handler<E> {
  return {
    async fetch(request, env, ctx) {
      const { origin, pathname } = new URL(request.url)
      const resource = origin + '/mcp'
      // The provider attaches OAuth helpers to its env. Keep them request-local.
      const provider = new OAuthProvider<E & { OAUTH_PROVIDER?: OAuthHelpers }>({
        apiRoute: '/mcp',
        authorizeEndpoint: '/authorize',
        tokenEndpoint: '/token',
        clientRegistrationEndpoint: '/register',
        clientIdMetadataDocumentEnabled: false,
        resourceMetadata: { resource, resource_name: 'Tauris' },
        scopesSupported: scopes,
        requiredScopes: [scope],
        refreshTokenIdleTTL: 30 * 86400,
        clientRegistrationCallback({ clientMetadata }) {
          const uris = clientMetadata.redirect_uris
          if (!Array.isArray(uris) || !uris.length || !uris.every(chatGptCallback)) {
            return { code: 'invalid_redirect_uri', description: 'Only ChatGPT callbacks are supported.' }
          }
        },
        async tokenExchangeCallback({ props, env }) {
          if (props?.ownerTag !== (await ownerTag(env))) {
            throw new OAuthError('invalid_grant', { description: 'Reconnect Tauris.' })
          }
        },
        defaultHandler: {
          async fetch(request, env) {
            try {
              return await authorize(request, env, env.OAUTH_PROVIDER!)
            } catch (error) {
              if (!(error instanceof AuthorizationError)) throw error
              return new Response('Invalid or expired connection. Start again from ChatGPT.', { status: 400 })
            }
          }
        },
        apiHandler: {
          async fetch(request, env, ctx) {
            if (pathname !== '/mcp') return new Response(null, { status: 404 })
            const { auth, props } = ctx as ExecutionContext<{ ownerTag: string }> & {
              auth: OAuthResourceAuth
            }
            if (
              auth.userId !== 'owner' ||
              !auth.scope.includes(scope) ||
              props.ownerTag !== (await ownerTag(env))
            ) {
              return new Response(null, {
                status: 401,
                headers: {
                  'WWW-Authenticate': `Bearer error="invalid_token", resource_metadata="${origin}/.well-known/oauth-protected-resource/mcp"`
                }
              })
            }
            return handler.fetch(request, env, ctx)
          }
        }
      })
      return provider.fetch(request, { ...env }, ctx)
    }
  }
}
