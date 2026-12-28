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

// A stale browser tab can retain an earlier consent form across deployments.
// Bind the approval to the version of the permissions actually shown.
async function workspacePermission(handle: string, env: AuthEnv) {
  const key = await crypto.subtle.importKey(
    'raw',
    encode(env.OWNER_SECRET),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign']
  )
  const tag = await crypto.subtle.sign('HMAC', key, encode('tauris-workspace-v2:' + handle))
  return btoa(String.fromCharCode(...new Uint8Array(tag)))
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
async function checkCredential(value: string, env: AuthEnv) {
  if (crypto.subtle.timingSafeEqual(await digest(value), await digest(env.OWNER_SECRET)))
    return { verifier: null }
  if (!/^tc-[0-9a-f]{24}$/.test(value)) return null
  const key = await crypto.subtle.importKey(
    'raw',
    encode(env.OWNER_SECRET),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign']
  )
  const signature = await crypto.subtle.sign('HMAC', key, encode(value))
  const verifier = btoa(String.fromCharCode(...new Uint8Array(signature)))
  // A typo should leave the form usable. Wait for the provider to verify the
  // browser and transaction before consuming a valid code.
  const valid = await env.DB.prepare(
    'SELECT singleton FROM pairing WHERE singleton=1 AND verifier=? AND expires>unixepoch()'
  )
    .bind(verifier)
    .first()
  return valid ? { verifier } : null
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
  <p>ChatGPT can read synced deadlines, entity names, symbols and aliases, and check queued operations even while your PC is off. Changes you request, including research notes, links, sheet cells, issues and editing proposals, wait in Cloudflare D1 until Tauris acknowledges them.</p>
  <p>While Tauris is running, ChatGPT can also request workspace data including document text, spreadsheet cells, research, source passages and images, and import ChatGPT attachments. Requested results pass through Cloudflare to ChatGPT. The relay does not save them. Your files stay on your PC.</p>
  <h2>Additional workspace permissions</h2>
  <p>ChatGPT can edit projects, relationship maps, entity tags and research, change the theme and focus, delete sheets, issues and work sessions, and move entities to or from trash. Queued changes apply automatically when your PC syncs. Pending text and cell edits stay in D1 until acknowledged.</p>
  <p>While Tauris runs, ChatGPT can read file attachments, revision and activity history and backup details. It can save supported files to Tauris, export sources locally and start a local backup. File transfers pass through Cloudflare without entering the D1 queue.</p>
  <p>Document and sheet edits, proposal decisions, permanent entity deletion, deadline undo and recovery restores require confirmation in Tauris. ChatGPT cannot directly delete or reopen deadlines or enable a tunnel.</p>
  <p>Requested permissions <code>${escapeHtml(auth.scope.join(' '))}</code>. Access can continue while your computer is offline.</p>
  <h2>Where is my setup code?</h2>
  <p>Copy the entire code starting with <code>tc-</code> from the same window that ran <strong>Setup Tauris Cloud.cmd</strong>. Paste it below and select <strong>Allow access</strong>. Never send the code in chat.</p>
  <p>If the code is missing or expired, double-click <strong>Get Tauris Code.cmd</strong> on the Windows PC you used for setup. Only the newest code works, once, for 20 minutes.</p>
  <p>This page expires after 10 minutes. If it has been open that long, reconnect from ChatGPT before entering your code.</p>
  <form method="post" action="/authorize?tools=2">
    <input type="hidden" name="permission" value="${await workspacePermission(handle, env)}">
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
  const version = url.searchParams.get('tools')
  const workspaceTools = version === '2' ? 2 : version === '1' ? 1 : 0
  if (workspaceTools === 2 && form.get('permission') !== (await workspacePermission(handle, env))) {
    return new Response('Reconnect Tauris to review the updated workspace permissions.', { status: 400 })
  }
  const credential = await checkCredential(form.get('secret') ?? '', env)
  if (!credential) {
    return new Response(
      'Incorrect, expired or already used code. Go back and paste the newest code. For a fresh code, double-click Get Tauris Code.cmd on your Windows PC.',
      { status: 403 }
    )
  }
  // The single-use handle is bound to this browser. All grant details come
  // from the provider's stored, validated request, never from the form.
  const approved = await oauth.approveConsent(request, handle)
  if (credential.verifier !== null) {
    // Two forms may have passed the check. Only the one that atomically
    // consumes the same unexpired verifier can receive an authorization grant.
    const used = await env.DB.prepare(
      'DELETE FROM pairing WHERE singleton=1 AND verifier=? AND expires>unixepoch() RETURNING singleton'
    )
      .bind(credential.verifier)
      .first()
    if (!used) {
      return new Response(
        'Code expired, replaced or already used. Reconnect from ChatGPT with a fresh code.',
        {
          status: 403
        }
      )
    }
  }
  const { redirectTo } = await oauth.completeAuthorization({
    request: approved.request,
    userId: 'owner',
    metadata: {},
    scope: approved.request.scope,
    props: { ownerTag: await ownerTag(env), workspaceTools }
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
              return new Response(
                'Invalid or expired form. Reconnect from ChatGPT and enter your latest code on the new page.',
                { status: 400 }
              )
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
