<script lang="ts">
  import { tick, untrack } from 'svelte'
  import { call, fail, notify } from '../api'
  import { connections, focusItem, navigate } from '../project'
  import { Check, ChevronLeft, Link2, MessageSquareText, Plus, Search, Sparkles, X } from '../icons'
  import { timestamp } from '../editor/research'
  import {
    location,
    statuses,
    summary,
    type Target,
    type Issue,
    type Thread,
    type Reference,
    type Anchor,
    type Status
  } from './model'
  import LinkPicker from './LinkPicker.svelte'
  let {
    kind,
    fileId,
    projectId,
    open,
    version,
    revision,
    onopen,
    onclose,
    capture,
    flush,
    jump,
    onhighlights
  }: {
    kind: Target
    fileId: string
    projectId?: string
    open: boolean
    version: number
    revision: number
    onopen: () => void
    onclose: () => void
    capture: () => Promise<Anchor>
    flush: () => Promise<void>
    jump: (issue: Issue, explicit: boolean) => void
    onhighlights: (issues: Issue[], active?: string) => void
  } = $props()
  const pageSize = 100
  let issues = $state.raw<Issue[]>([])
  let current = $state.raw<Thread>()
  let target = $state('')
  let initial = $state.raw<Anchor>()
  let whole = $state(false),
    busy = $state(false),
    loading = $state(true),
    picking = $state(false),
    relocating = $state(false)
  let filter = $state<'active' | 'all' | Status>('active')
  let error = $state(''),
    message = $state('')
  let context = $state.raw<Reference[]>([])
  let next = $state(false),
    count = $state(pageSize)
  let entry = $state<HTMLTextAreaElement>()
  let aside = $state<HTMLElement>()
  let seq = 0,
    request = 0
  let shown = $derived(
    issues.filter((i) =>
      filter === 'active' ? i.status !== 'resolved' : filter === 'all' || i.status === filter
    )
  )
  let active = $derived(current?.id === target ? current : undefined)
  let preview = $derived(
    initial && !whole ? location(initial, kind) : kind === 'document' ? 'Whole document' : 'Whole sheet'
  )
  let original = $derived(summary(active?.original)),
    present = $derived(summary(active?.current))
  let contextOnly = $derived(!!active && !!context.length && !message.trim())
  let prompt = $derived(initial ? 'Describe the problem…' : 'Write a reply…')
  let selected = $derived(open ? active?.id : undefined)
  let live = $derived.by(() => {
    const visible = issues.filter((row) => row.status !== 'resolved' || row.id === selected)
    if (selected && active && !visible.some((i) => i.id === selected)) visible.push(active)
    return visible
  })
  $effect(() => {
    const rows = live,
      id = selected
    untrack(() => onhighlights(rows, id))
  })
  async function refresh() {
    const requestId = ++seq
    try {
      const rows = await call<Issue[]>('list_issues', {
        kind,
        file_id: fileId,
        status: 'all',
        limit: Math.min(500, count + 1)
      })
      if (requestId !== seq) return
      issues = rows.slice(0, count)
      next = rows.length > count || rows.length === 500
      if (target && current && !busy) {
        const match = rows.find((r) => r.id === target)
        if (
          !match ||
          match.revision !== current.revision ||
          match.current_revision !== current.current_revision ||
          JSON.stringify(match.links) !== JSON.stringify(current.links)
        )
          await detail(target, false)
      }
    } catch (e) {
      if (requestId === seq) error = String(e)
    } finally {
      if (requestId === seq) loading = false
    }
  }
  $effect(() => {
    void version
    void count
    untrack(() => void refresh())
  })
  $effect(() => {
    void revision
    if (!untrack(() => issues.length)) return
    const timer = setTimeout(() => void refresh(), 180)
    return () => clearTimeout(timer)
  })
  async function more() {
    if (busy) return
    if (count < 499) {
      count = Math.min(count + pageSize, 499)
      return
    }
    busy = true
    try {
      const rows = await call<Issue[]>('list_issues', {
        kind,
        file_id: fileId,
        status: 'all',
        limit: pageSize,
        offset: issues.length
      })
      issues = issues.concat(rows.filter((row) => !issues.some((i) => i.id === row.id)))
      next = rows.length === pageSize
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
    }
  }

  async function detail(id: string, reveal: boolean) {
    const n = ++request
    const data = await call<Thread>('get_issue_context', { id })
    if (n !== request || target !== id) return
    if (data.file_id !== fileId || data.kind !== kind) throw new Error('This issue belongs to another file.')
    current = data
    if (reveal) {
      await tick()
      if (aside) aside.scrollTop = 0
      jump(data, false)
    }
  }

  function reset() {
    ++request
    target = ''
    current = undefined
    initial = undefined
    relocating = false
    whole = false
    context = []
    error = ''
    message = ''
  }
  export function thread(id: string) {
    if (busy) return
    if (id !== target) reset()
    target = id
    onopen()
    void detail(id, true).catch((e) => {
      error = String(e)
    })
  }
  export async function create() {
    if (busy) return
    onopen()
    busy = true
    try {
      const anchor = await capture()
      reset()
      initial = anchor
      await tick()
      entry?.focus()
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
    }
  }
  async function loadReplies() {
    if (!active || busy) return
    busy = true
    const id = active.id
    try {
      const data = await call<Thread>('get_issue_context', { id, offset: active.replies.length })
      if (id === target && active) current = { ...data, replies: [...active.replies, ...data.replies] }
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
    }
  }
  async function write(action: string, args: Record<string, unknown>) {
    if (busy) return
    busy = true
    error = ''
    try {
      const saved = await call<Issue>(action, args)
      if (action === 'create_issue' || action === 'reply_to_issue' || args.links) {
        message = ''
        context = []
      }
      initial = undefined
      relocating = false
      target = saved.id
      await Promise.all([detail(saved.id, action !== 'reply_to_issue'), refresh()])
      if (action === 'reply_to_issue') {
        await tick()
        if (aside) aside.scrollTop = aside.scrollHeight
      }
      if (action === 'create_issue') notify('Issue added')
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
      if (target) void detail(target, false).catch(fail)
    } finally {
      busy = false
    }
  }
  async function submit() {
    const body = message.trim()
    if ((!body && !contextOnly) || busy) return
    const links = context.map((c) => ({ ...c }))
    if (initial) {
      let anchor = initial
      if (whole) {
        try {
          anchor = { file_revision: (await capture()).file_revision }
        } catch (e) {
          error = String(e)
          return
        }
      }
      await write('create_issue', { kind, file_id: fileId, ...anchor, body, links })
    } else if (active) {
      const props = { id: active.id, revision: active.revision, links }
      if (contextOnly) await write('update_issue', props)
      else await write('reply_to_issue', { ...props, body })
    }
  }
  async function status(value: Status) {
    if (active) await write('update_issue', { id: active.id, revision: active.revision, status: value })
  }
  async function attach() {
    try {
      const next = await capture()
      if (!next.segments?.length && !next.range) throw new Error('Choose text, a block, or a range first.')
      if (initial) {
        initial = next
        whole = false
        relocating = false
      } else if (active) await write('update_issue', { id: active.id, revision: active.revision, ...next })
    } catch (e) {
      error = String(e)
    }
  }
  function add(ref: Reference) {
    if (!context.some((c) => c.id === ref.id && c.kind === ref.kind && c.locator === ref.locator))
      context = [...context, ref]
    picking = false
  }
  function focus() {
    const item = active
    void flush()
      .then(() => focusItem(item ? 'issue' : kind, item?.id ?? fileId))
      .catch(fail)
  }
</script>

{#if open}
  {#if relocating}
    <div class="reattach" role="group" aria-label="Reattach issue">
      <span>Select {kind === 'document' ? 'a passage or figure' : 'cells'}.</span>
      <button class="primary" disabled={busy} onclick={attach}>Attach selection</button>
      <button
        class="icon"
        aria-label="Cancel reattachment"
        onclick={() => {
          relocating = false
          error = ''
        }}
      >
        <X size={16} />
      </button>
      {#if error}<p role="alert">{error}</p>{/if}
    </div>
  {:else}
    <aside bind:this={aside} class="issues" aria-label="Issues">
      <header>
        {#if target || initial}
          <button class="icon" title="All issues" aria-label="All issues" disabled={busy} onclick={reset}>
            <ChevronLeft size={18} />
          </button>
        {:else}<MessageSquareText size={17} />{/if}
        <h2>{initial ? 'New issue' : target ? 'Issue' : 'Issues'}</h2>
        {#if !initial && !target}
          <button
            class="icon"
            title="Connections and backlinks"
            aria-label="Connections and backlinks"
            onclick={() =>
              void flush()
                .then(() => connections(kind, fileId, projectId))
                .catch(fail)}
          >
            <Link2 size={16} />
          </button>
        {/if}
        <button class="icon" title="Close issues" aria-label="Close issues" onclick={onclose}>
          <X size={16} />
        </button>
      </header>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      {#if initial}
        <div class="anchor">{preview}</div>
        <div class="row">
          <label><input type="checkbox" bind:checked={whole} />Whole {kind}</label>
          <button
            class="action"
            onclick={() => {
              relocating = true
              error = ''
            }}
          >
            Change selection
          </button>
        </div>
      {:else if active}
        <div class="row">
          <select
            disabled={busy}
            aria-label="Issue status"
            value={active.status}
            onchange={(e) => status(e.currentTarget.value as Status)}
          >
            {#each Object.entries(statuses) as [value, label]}<option {value}>{label}</option>{/each}
          </select>
          {#if active.status !== 'resolved'}
            <button class="action" disabled={busy} onclick={() => status('resolved')}>
              <Check size={14} />Resolve
            </button>
          {:else}
            <button class="action" disabled={busy} onclick={() => status('open')}>Reopen</button>
          {/if}
        </div>
        <button class="anchor" title="Show location" onclick={() => jump(active!, true)}>
          <Search size={13} /><span>{location(active, kind)}</span>
        </button>
        {#if active.stale}<p class="warn">
            The original selection changed. Check the context or reattach this issue.
          </p>{/if}
        <div class="row">
          <small>Revision {active.file_revision}</small>
          <button
            class="action"
            disabled={busy}
            onclick={() => {
              relocating = true
              error = ''
            }}
          >
            Reattach
          </button>
        </div>
        {#if original || present}
          <details>
            <summary>Saved context</summary>
            <small>Original · Revision {active.file_revision}</small>
            <pre>{original || 'Unavailable'}</pre>
            {#if active.current_revision !== active.file_revision}
              <small>Current · Revision {active.current_revision}</small>
              <pre>{present || 'Selection missing'}</pre>
            {/if}
          </details>
        {/if}
        <article>
          <small>{active.actor === 'assistant' ? 'ChatGPT' : 'You'} · {timestamp(active.created_at)}</small>
          <p>{active.body}</p>
        </article>
        {#if active.links?.length}
          <section class="links">
            <strong>Supporting links</strong>
            {#each active.links as link}
              <button class="action" onclick={() => navigate(link.kind, link.id, link.locator, projectId)}>
                <Link2 size={13} />{link.label ||
                  active.connections?.items.find((item) => item.kind === link.kind && item.id === link.id)
                    ?.title ||
                  link.kind}
              </button>
            {/each}
          </section>
        {/if}
        <div class="row">
          <button class="action" onclick={focus}><Sparkles size={14} />Focus for ChatGPT</button>
          <button class="action" onclick={() => connections('issue', target, projectId)}>Connections</button>
        </div>
        {#each active.replies as reply (reply.id)}
          <article class={{ assistant: reply.actor === 'assistant' }}>
            <small>{reply.actor === 'assistant' ? 'ChatGPT' : 'You'} · {timestamp(reply.created_at)}</small>
            <p>{reply.body}</p>
          </article>
        {/each}
        {#if active.reply_count > active.replies.length}<button
            class="action"
            onclick={loadReplies}
            disabled={busy}
          >
            More replies
          </button>{/if}
      {:else if target}
        {#if !error}<p>Opening issue…</p>{/if}
      {:else}
        <div class="row">
          <select aria-label="Filter issues" bind:value={filter}>
            <option value="active">Active</option>
            {#each Object.entries(statuses) as [value, label]}<option {value}>{label}</option>{/each}
            <option value="all">All</option>
          </select>
          <button class="primary" onclick={create} disabled={busy}><Plus size={15} />New issue</button>
        </div>
        {#each shown as item (item.id)}
          <button class="issue" data-status={item.status} onclick={() => thread(item.id)}>
            <small>
              {statuses[item.status]}{item.stale ? ' · Changed' : ''} · {item.reply_count}
              {item.reply_count === 1 ? 'reply' : 'replies'}
            </small>
            <strong>{item.body}</strong>
            <span>{location(item, kind)}</span>
          </button>
        {:else}
          {#if !loading}
            <div class="empty">
              <MessageSquareText size={25} />
              <strong>No {filter === 'all' ? '' : filter.replace('_', ' ')} issues</strong>
              <p>
                Select {kind === 'document' ? 'text or a figure' : 'cells'} and press Ctrl + Alt + M to start a
                discussion.
              </p>
            </div>
          {/if}
        {/each}
        {#if next}<button class="action" disabled={busy} onclick={more}>Load more issues</button>{/if}
        <button class="action focus" onclick={focus}><Sparkles size={14} />Focus {kind} for ChatGPT</button>
      {/if}
      {#if initial || active}
        <form
          onsubmit={(e) => {
            e.preventDefault()
            void submit()
          }}
        >
          <textarea
            bind:this={entry}
            bind:value={message}
            aria-label={initial ? 'Issue description' : 'Reply'}
            placeholder={prompt}
            rows={initial ? 5 : 3}
            maxlength="8000"
            required={!contextOnly}
            onkeydown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                e.preventDefault()
                void submit()
              }
            }}></textarea>
          {#each context as ref}
            <button
              type="button"
              class="pending"
              title="Remove link"
              onclick={() => (context = context.filter((c) => c !== ref))}
            >
              <Link2 size={13} /><span class="clip">{ref.label}</span><X size={13} />
            </button>
          {/each}
          <div class="row">
            <button
              type="button"
              class="action"
              disabled={busy || context.length >= 20}
              onclick={() => (picking = true)}
            >
              <Link2 size={14} />Add context
            </button>
            <button class="primary" disabled={busy || (!message.trim() && !contextOnly)}>
              {initial ? 'Create issue' : contextOnly ? 'Save links' : 'Reply'}
            </button>
          </div>
        </form>
      {/if}
    </aside>
  {/if}
{/if}
{#if picking}
  <LinkPicker title="Add supporting link" {projectId} onclose={() => (picking = false)} onpick={add} />
{/if}

<style>
  .issues,
  .reattach {
    color: var(--ink);
    font:
      400 13px/1.5 Inter,
      system-ui,
      sans-serif;
    overflow-wrap: anywhere;
    background: var(--bg);
    padding: 12px 14px;
    z-index: 5;
  }
  .issues {
    border-left: 1px solid var(--line);
    width: clamp(302px, 28cqw, 346px);
    scroll-padding-block: 52px 10px;
    flex: none;
    overflow: auto;
    scrollbar-width: thin;
    overscroll-behavior: contain;
  }
  .reattach {
    position: absolute;
    bottom: 14px;
    left: 50%;
    transform: translateX(-50%);
    max-width: calc(100% - 28px);
    width: max-content;
    border-radius: var(--radius);
    border: 1px solid var(--control-border);
    box-shadow: 0 6px 28px #0002;
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .reattach [role='alert'] {
    color: var(--danger);
    flex-basis: 100%;
  }
  header,
  .row,
  label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  header {
    position: sticky;
    top: -12px;
    z-index: 1;
    margin: -12px -14px 10px;
    padding: 6px 10px 6px 14px;
    background: var(--bg);
    border-bottom: 1px solid var(--line);
  }
  h2 {
    font-size: 15px;
    flex: 1;
    line-height: 1.35;
    margin: 0;
  }
  .row {
    justify-content: space-between;
    flex-wrap: wrap;
    margin: 6px 0 9px;
  }
  .row button.primary {
    padding: 5px 10px;
    min-height: var(--control-height);
  }
  .action,
  summary {
    font-size: 12px;
    color: var(--accent);
    font-weight: 550;
    padding: 4px 0;
    text-align: left;
    cursor: pointer;
  }
  .action:hover,
  summary:hover {
    text-decoration: underline;
  }
  input {
    accent-color: var(--accent);
  }
  select,
  textarea {
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    padding: 6px 8px;
    min-height: var(--control-height);
    color: var(--ink);
    background: var(--surface);
    min-width: 0;
  }
  select {
    font-size: 12px;
  }
  textarea {
    width: 100%;
    resize: vertical;
    min-height: 76px;
    max-height: 45vh;
    display: block;
    line-height: 1.6;
  }
  small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
  }
  .anchor,
  .issue,
  article,
  .pending {
    display: block;
    text-align: left;
    width: 100%;
    background: var(--surface);
    border-radius: var(--radius);
    padding: 9px 10px;
    border: 1px solid var(--line);
    margin-top: 8px;
    overflow-wrap: anywhere;
  }
  .anchor,
  .pending {
    background: var(--tint);
    color: var(--accent);
    font-size: 12px;
  }
  .anchor {
    max-height: 104px;
    overflow: auto;
  }
  button.anchor,
  .pending {
    display: flex;
    justify-content: flex-start;
    align-items: baseline;
  }
  .pending span {
    flex: 1;
  }
  button.anchor:hover,
  .issue:hover,
  .pending:hover {
    border-color: var(--accent);
  }
  .issue strong,
  .issue span {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    margin-top: 5px;
  }
  .issue small::before {
    content: '';
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 6px;
    vertical-align: 1px;
    border-radius: 50%;
    background: var(--accent);
  }
  .issue[data-status='in_review'] small::before {
    background: var(--warning);
  }
  .issue[data-status='resolved'] small::before {
    background: var(--muted);
  }
  .issue strong {
    font-weight: 550;
  }
  .issue span {
    color: var(--muted);
    font-size: 12px;
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  .links {
    margin: 9px 0;
    font-size: 12px;
  }
  .links button {
    display: flex;
    justify-content: flex-start;
  }
  .assistant {
    border-left: 3px solid var(--accent);
  }
  article p,
  pre {
    white-space: pre-wrap;
    margin: 5px 0 0;
  }
  pre {
    font-size: 12px;
    margin: 4px 0 9px;
    max-height: 150px;
    overflow: auto;
    color: var(--ink);
  }
  form,
  .focus {
    border-top: 1px solid var(--line);
    padding-top: 10px;
    margin-top: 10px;
  }
  .focus {
    width: 100%;
  }
  .empty {
    text-align: center;
    display: grid;
    gap: 7px;
    justify-items: center;
    padding: 24px 8px;
    color: var(--muted);
  }
  .empty p {
    margin: 0;
  }
  .empty strong {
    color: var(--ink);
  }
  .warn {
    color: var(--warning);
  }
  .error {
    color: var(--danger);
    font-size: 12px;
  }
  @container (max-width:825px) {
    .issues {
      position: absolute;
      inset: 0 0 0 auto;
      width: min(345px, 96%);
      box-shadow: 0 8px 24px #0002;
    }
  }
  @media print {
    .issues,
    .reattach {
      display: none;
    }
  }
</style>
