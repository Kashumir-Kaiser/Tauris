<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { call, fail, notify, type Deadline } from '../api'
  import { createCheckpoint } from '../checkpoints'
  import { connections, type Item } from '../project'
  import { MessageSquareText } from '../icons'
  import More from '../editor/More.svelte'
  import type { Action } from '../editor/actions'
  import IssuePanel from '../issues/IssuePanel.svelte'
  import type { Issue } from '../issues/model'
  import { download } from '../editor/research'
  import {
    ArrowLeft,
    CheckCheck,
    Download,
    Link2,
    PanelLeft,
    Search,
    Sparkles,
    Sun,
    Moon,
    FileText,
    X
  } from '../icons'
  import SheetIcon from '@lucide/svelte/icons/sheet'
  import Dialog from '../Dialog.svelte'
  import Grid from './Grid.svelte'
  import { snapshotValues } from './snapshot'
  import { buildFigure, type Figure } from './figure'
  import { reconcile, type Edits } from './operations'
  import type { Sheet, SheetMeta } from './model'
  import type { SheetFormat } from './io'

  let {
    id,
    issueId,
    projectId,
    locator,
    version,
    onback,
    onopen,
    ondoc,
    onsend,
    dark,
    ontheme,
    onmenu
  }: {
    id: string
    issueId?: string
    projectId?: string
    locator?: string
    version: number
    onback: () => void
    onopen: (id: string) => void
    ondoc: (id: string) => void
    onsend: (deadline: string, figure: Figure) => void
    dark: boolean
    ontheme: () => void
    onmenu: () => void
  } = $props()
  type Suggestion = {
    id: string
    issue_id?: string | null
    revision: number
    changes: Record<string, string>
    reason: string
  }
  let sheet = $state.raw<Sheet>(),
    base: Sheet,
    grid = $state<Grid>()
  let persisted = $state(''),
    loadError = $state(''),
    err = $state(''),
    saving = $state(false),
    busy = $state(false)
  let dialog = $state<'download' | 'link' | 'send' | 'review' | null>(null)
  let title = $state(''),
    dirty = $state(false),
    inFlight: Promise<void> | undefined,
    timer: number,
    maxWait: number | undefined
  let checkpoint: ReturnType<typeof createCheckpoint> | undefined
  function clearTimers() {
    clearTimeout(timer)
    clearTimeout(maxWait)
    maxWait = undefined
  }
  // Preserve the formula bar or in-cell input without committing it. Escape
  // still cancels the edit and removes its temporary recovery record.
  function checkpointSheet() {
    const snapshot = sheet
    const pending = grid?.pendingCell()
    if (!checkpoint || !snapshot) return
    if (!pending && !dirty) {
      void checkpoint.acknowledged()
      return
    }
    checkpoint.schedule(() => {
      const cells = pending
        ? { ...snapshot.cells, [pending.key]: { ...snapshot.cells[pending.key], raw: pending.raw } }
        : snapshot.cells
      return {
        revision: snapshot.revision,
        data: {
          title: snapshot.title,
          cells,
          widths: snapshot.widths,
          deadline_id: snapshot.deadline_id,
          active: pending?.key
        }
      }
    })
  }
  $effect(checkpointSheet)
  let suggestions = $state.raw<Suggestion[]>([]),
    deadlines = $state.raw<(Deadline | Item)[]>([]),
    query = $state('')
  let issue = $state(''),
    sending = $state.raw<Figure>()
  let issuePanel = $state<IssuePanel>()
  let issueRows = $state.raw<Issue[]>([])
  let openIssueCount = $derived(issueRows.filter((i) => i.status !== 'resolved').length)
  let issueActive = $state<string>()
  let showIssues = $state(false)
  let workspace = $state<HTMLDivElement>()
  let width = $state(0)
  let compact = $derived(width <= 620)
  let actions = $derived.by(() => {
    const result: (Action & { linked?: boolean })[] = [
      { name: 'Link deadline', icon: Link2, run: () => show('link') }
    ]
    const linkedId = sheet?.deadline_id
    if (linkedId)
      result.push({ name: 'Open linked document', linked: true, icon: FileText, run: () => ondoc(linkedId) })
    result.push(
      { name: dark ? 'Switch to light mode' : 'Switch to dark mode', icon: dark ? Sun : Moon, run: ontheme },
      { name: 'Suggested edits', icon: Sparkles, count: suggestions.length, run: () => show('review') }
    )
    return result
  })
  function openIssue(id?: string) {
    if (id) issuePanel?.thread(id)
    else void issuePanel?.create()
  }
  async function capture() {
    if (!grid || !sheet) throw new Error('Wait for the sheet to load.')
    const range = grid.selectedRange()
    await flush()
    return { file_revision: sheet.revision, range }
  }
  function jump(row: Issue, explicit: boolean) {
    if (explicit && workspace && workspace.clientWidth <= 825) showIssues = false
    if (row.range) grid?.goTo(row.range)
  }
  $effect(() => {
    const target = issueId
    if (issuePanel && target) untrack(() => issuePanel?.thread(target))
  })
  $effect(() => {
    const range = locator
    if (grid && range) untrack(() => grid?.goTo(range))
  })
  const downloads: [SheetFormat, string, string][] = [
    ['xlsx', 'Excel workbook', 'Formulas, results and formatting'],
    ['pdf', 'PDF document', 'Printable table'],
    ['csv', 'CSV', 'Comma-separated values'],
    ['tsv', 'TSV', 'Tab-separated values'],
    ['txt', 'Plain text', 'Tab-separated text']
  ]
  function displaySheet(s: Sheet) {
    base = s
    sheet = s
    title = s.title
    persisted = s.title
    dirty = false
    err = ''
  }
  async function load() {
    try {
      const s = await call<Sheet>('get_sheet', { id })
      checkpoint = createCheckpoint('sheet', id, s.title)
      displaySheet(s)
      await call('cache_sheet_values', { id, revision: s.revision, values: snapshotValues(s.cells) })
    } catch (e) {
      if (!sheet) loadError = String(e)
    }
  }
  function change(patch: Edits) {
    if (!sheet) return
    sheet = { ...sheet, ...patch }
    dirty = true
    clearTimeout(timer)
    const run = () => void save().catch(() => {})
    timer = window.setTimeout(run, 500)
    maxWait ??= window.setTimeout(run, 1600)
  }
  function nameChanged() {
    const next = title.trim() || persisted
    if (sheet && sheet.title !== next) change({ title: next })
  }
  function endTitle() {
    nameChanged()
    title = sheet?.title || persisted
  }
  async function drain() {
    let retries = 0
    while (dirty && sheet) {
      const snapshot: Sheet = sheet
      try {
        clearTimers()
        checkpointSheet()
        await checkpoint?.capture()
        const { title: name, revision, cells, widths, deadline_id } = snapshot
        const meta = await call<SheetMeta>('save_sheet', {
          id,
          title: name,
          revision,
          deadline_id,
          cells,
          widths,
          values: snapshotValues(cells)
        })
        base = { ...snapshot, ...meta }
        persisted = base.title
        dirty = sheet !== snapshot
        sheet = dirty ? { ...sheet, revision: meta.revision, updated_at: meta.updated_at } : base
        if (!dirty && !grid?.isEditing()) await checkpoint?.acknowledged()
        err = ''
      } catch (e) {
        if (!String(e).includes('Revision conflict') || retries++ >= 2) throw e
        const latest = await call<Sheet>('get_sheet', { id })
        if (grid?.isEditing())
          throw new Error('Newer edits are available. Finish editing the cell and retry.')
        sheet = reconcile(base, sheet, latest)
        title = sheet.title
        base = latest
        grid?.resetHistory()
        notify('Merged changes from another window')
      }
    }
  }
  async function save() {
    clearTimers()
    while (inFlight) await inFlight
    if (!dirty) return
    saving = true
    inFlight = drain()
      .catch((e) => {
        err = e instanceof Error ? e.message : String(e)
        throw e
      })
      .finally(() => {
        inFlight = undefined
        saving = false
      })
    await inFlight
  }
  export async function flush() {
    grid?.commit()
    endTitle()
    await save()
  }
  async function copy() {
    if (!sheet || busy) return
    busy = true
    try {
      grid?.commit()
      clearTimers()
      if (inFlight) await inFlight.catch(() => {})
      const { cells, widths, deadline_id } = sheet
      const s = await call<Sheet>('create_sheet', {
        title: sheet.title + ' copy',
        project_id: projectId || undefined,
        deadline_id,
        cells,
        widths,
        values: snapshotValues(cells)
      })
      displaySheet(s)
      await checkpoint?.acknowledged()
      onopen(s.id)
    } catch (e) {
      fail(e)
    } finally {
      busy = false
    }
  }
  async function listProposals() {
    const current = id
    const found = await call<Suggestion[]>('list_sheet_suggestions', { id })
    if (current === id) suggestions = found
  }
  $effect(() => {
    void version
    void listProposals().catch(fail)
  })
  $effect(() => {
    if (dialog !== 'link' && dialog !== 'send') return
    let active = true
    const term = query
    const toDraft = dialog === 'send'
    const handle = setTimeout(
      async () => {
        try {
          const docs = toDraft
            ? await call<Item[]>('list_items', { kind: 'document', query: term, limit: 60 })
            : await call<Deadline[]>('list_deadlines', {
                query: term,
                status: 'all',
                sort: 'recent',
                limit: 60
              })
          if (active) deadlines = docs
        } catch (e) {
          if (active) issue = String(e)
        }
      },
      term ? 100 : 0
    )
    return () => {
      active = false
      clearTimeout(handle)
    }
  })
  async function show(which: typeof dialog) {
    grid?.commit()
    query = ''
    issue = ''
    dialog = which
  }
  async function review(s: Suggestion, accept: boolean) {
    if (!sheet || busy) return
    busy = true
    issue = ''
    try {
      await flush()
      const updated = await call<Sheet>('review_sheet_suggestion', {
        id,
        revision: sheet.revision,
        suggestion_id: s.id,
        accept
      })
      if (accept) {
        displaySheet(updated)
        grid?.resetHistory()
        await call('cache_sheet_values', {
          id,
          revision: updated.revision,
          values: snapshotValues(updated.cells)
        })
      }
      await listProposals()
      if (!suggestions.length) dialog = null
      notify(accept ? 'Changes applied' : 'Suggestion declined')
    } catch (e) {
      issue = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
  async function send(range: string, kind: Figure['kind']) {
    try {
      await flush()
      sending = await buildFigure(sheet!, range, kind)
      await show('send')
    } catch (e) {
      fail(e)
    }
  }
  function choose(d: Deadline | Item | null) {
    if (dialog === 'send' && d && sending) onsend(d.id, sending)
    else change({ deadline_id: d?.id ?? null, deadline_title: d?.title ?? null })
    dialog = null
  }
  async function exportSheet(format: SheetFormat) {
    if (!sheet || busy) return
    busy = true
    issue = ''
    try {
      grid?.commit()
      const current = sheet
      const { sheetBlob } = await import('./io')
      const blob = await sheetBlob(current, snapshotValues(current.cells), format)
      await download(current.title + '.' + format, blob)
      dialog = null
    } catch (e) {
      issue = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
  onMount(() => {
    void load()
    function guard(e: BeforeUnloadEvent) {
      if (dirty || saving || grid?.isEditing()) {
        e.preventDefault()
        e.returnValue = true
      }
    }
    function hide() {
      if (document.hidden) void flush().catch(fail)
    }
    window.addEventListener('beforeunload', guard)
    document.addEventListener('visibilitychange', hide)
    return () => {
      clearTimers()
      checkpoint?.dispose()
      window.removeEventListener('beforeunload', guard)
      document.removeEventListener('visibilitychange', hide)
    }
  })
</script>

<svelte:window
  onkeydown={(e) => {
    if (document.querySelector('dialog[open]')) return
    if ((e.ctrlKey || e.metaKey) && e.altKey && e.key.toLowerCase() === 'm') {
      e.preventDefault()
      openIssue()
    } else if (e.key === 'Escape' && showIssues) showIssues = false
  }}
/>
<svelte:head><title>Sheet · Tauris</title></svelte:head>
{#if !sheet}
  <div class="loader">
    {loadError || 'Opening sheet…'}{#if loadError}<button class="secondary" onclick={onback}>
        Back to sheets
      </button>{/if}
  </div>
{:else}
  <div class="workspace" bind:this={workspace} bind:clientWidth={width}>
    <h1>{sheet.title}</h1>
    <header>
      <button class="icon menu" title="Open navigation" aria-label="Open navigation" onclick={onmenu}>
        <PanelLeft size={18} />
      </button>
      <button class="icon" title="Back to sheets" aria-label="Back to sheets" onclick={onback}>
        <ArrowLeft size={18} />
      </button>
      <SheetIcon size={18} />
      <div class="identity">
        <input
          aria-label="Sheet name"
          bind:value={title}
          oninput={(e) => {
            title = e.currentTarget.value
            nameChanged()
          }}
          maxlength="160"
          onblur={endTitle}
          onkeydown={(e) => {
            if (e.key === 'Enter') e.currentTarget.blur()
          }}
        />
        <span class="status" aria-live="polite">
          {#if err}Unsaved{:else if dirty || saving}Saving…{:else}<CheckCheck size={13} />Saved locally{/if}
        </span>
      </div>
      {#if !compact}
        {#each actions as action (action.name)}
          <button
            class={action.linked ? 'doc' : 'icon'}
            title={action.name}
            aria-label={action.linked && sheet.deadline_title
              ? action.name + ' · ' + sheet.deadline_title
              : action.count
                ? action.name + ' ' + action.count
                : action.name}
            onclick={action.run}
          >
            <action.icon size={action.linked ? 15 : 17} />
            {#if action.linked}<span class="clip">{sheet.deadline_title}</span>{/if}
            {#if action.count}<b>{action.count}</b>{/if}
          </button>
        {/each}
      {/if}
      <button
        class="icon"
        title="Issues"
        aria-label={openIssueCount ? 'Issues ' + openIssueCount : 'Issues'}
        aria-pressed={showIssues}
        onclick={() => (showIssues = !showIssues)}
      >
        <MessageSquareText size={17} />{#if openIssueCount}<b>{openIssueCount}</b>{/if}
      </button>
      <button
        class={compact ? 'icon' : 'primary'}
        title="Download sheet"
        aria-label="Download sheet"
        onclick={() => show('download')}
      >
        <Download size={16} />{#if !compact}<span>Download</span>{/if}
      </button>
      {#if compact}
        <More label="More sheet actions" {actions} />
      {/if}
    </header>
    {#if err}
      <div class="failure">
        <span>{err}</span><button onclick={() => flush().catch(fail)}>Retry</button><button
          disabled={busy}
          onclick={copy}
        >
          Save a copy
        </button>
      </div>
    {/if}
    <div class="body">
      <div class="grid">
        <Grid
          {sheet}
          onedit={change}
          bind:this={grid}
          onsave={flush}
          onsend={send}
          {issueRows}
          {issueActive}
          onissue={openIssue}
          onconnections={() =>
            void flush()
              .then(() => connections('sheet', id, projectId))
              .catch(fail)}
        />
      </div>
      <IssuePanel
        bind:this={issuePanel}
        kind="sheet"
        fileId={id}
        {projectId}
        {version}
        revision={sheet.revision}
        open={showIssues}
        onopen={() => (showIssues = true)}
        onclose={() => (showIssues = false)}
        {capture}
        {flush}
        {jump}
        onhighlights={(rows, active) => {
          issueRows = rows
          issueActive = active
        }}
      />
    </div>
  </div>
{/if}
{#if dialog}
  <Dialog
    title={dialog === 'download'
      ? 'Download sheet'
      : dialog === 'review'
        ? 'Suggested edits'
        : dialog === 'send'
          ? 'Send to document'
          : 'Link to a deadline'}
    close={() => {
      if (!busy) dialog = null
    }}
  >
    {#if dialog === 'download'}
      {#each downloads as [format, name, detail]}
        <button class="result" disabled={busy} onclick={() => exportSheet(format)}>
          <Download size={16} /><span>{name}<small>{detail}</small></span><small>.{format}</small>
        </button>
      {/each}
      {#if busy}<p class="muted">Preparing download…</p>{/if}
    {:else if dialog === 'review'}
      {#each suggestions as s}
        <div class="proposal">
          <h3>ChatGPT · Revision {s.revision}</h3>
          {#if s.issue_id}<button
              class="secondary"
              onclick={() => {
                dialog = null
                openIssue(s.issue_id!)
              }}
            >
              Open linked issue
            </button>{/if}
          <p>{s.reason || 'Review these proposed cell changes.'}</p>
          {#each Object.entries(s.changes) as [key, raw]}
            <div class="diff">
              <strong>{key}</strong><code>{sheet?.cells[key]?.raw || 'Blank'}</code><span>→</span><code>
                {raw}
              </code>
            </div>
          {/each}
          <div class="actions">
            <button class="secondary" disabled={busy} onclick={() => review(s, false)}>Decline</button><button
              class="primary"
              disabled={busy}
              onclick={() => review(s, true)}
            >
              Accept changes
            </button>
          </div>
        </div>
      {:else}
        <p class="muted">Edits proposed through MCP will appear here for your approval.</p>
      {/each}
    {:else}
      {#if dialog === 'send'}<p class="muted">
          Insert {sending?.range} with its source and formulas. The draft keeps this version until you refresh it.
        </p>{/if}
      {#if sheet?.deadline_id}
        <button
          class="result"
          onclick={() => (dialog === 'link' ? choose(null) : onsend(sheet!.deadline_id!, sending!))}
        >
          {#if dialog === 'link'}<X size={16} />Unlink deadline{:else}<Link2 size={16} /><span>
              {sheet.deadline_title}<small>Linked document</small>
            </span>{/if}
        </button>
      {/if}
      <label class="search">
        <Search size={16} /><input
          placeholder={dialog === 'send' ? 'Find a document' : 'Find a deadline'}
          aria-label={dialog === 'send' ? 'Find a document' : 'Find a deadline'}
          bind:value={query}
        />
      </label>
      {#each deadlines.filter((d) => d.id !== sheet?.deadline_id) as d}
        <button class="result" onclick={() => choose(d)}>
          <FileText size={16} /><span>
            {d.title}<small>
              {'project' in d ? d.project + ' · ' : ''}{d.due_local?.slice(0, 10) || 'Document'}
            </small>
          </span>
        </button>
      {:else}<p class="muted">No other {dialog === 'send' ? 'documents' : 'deadlines'} found.</p>{/each}
    {/if}
    {#if issue}<p class="error" role="alert">{issue}</p>{/if}
  </Dialog>
{/if}

<style>
  .body {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
    min-width: 0;
    container-type: inline-size;
  }
  .grid {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    min-width: 0;
  }
  .icon[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent);
  }
  h1 {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .workspace {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    min-height: 0;
  }
  header,
  .failure,
  .status,
  .diff,
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  header {
    padding: 4px calc(var(--page-gutter) - 8px);
    gap: 3px;
    min-height: var(--toolbar-height);
    border-bottom: 1px solid var(--line);
    color: var(--accent);
  }
  .identity {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding-inline: 5px;
  }
  .identity input {
    background: none;
    padding: 5px;
    width: 100%;
    font-weight: 590;
    color: var(--heading);
    font-size: 14px;
    border: 0;
    letter-spacing: -0.025em;
    border-radius: 5px;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .identity input:hover {
    background: var(--hover);
  }
  .status {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
    gap: 4px;
    padding-inline: 5px;
  }
  .doc {
    color: var(--accent);
    font-size: 12px;
    max-width: 18%;
    min-width: 0;
    padding: 5px 8px;
    border-radius: var(--radius);
    background: var(--tint);
  }
  .icon {
    position: relative;
  }
  .icon b {
    position: absolute;
    right: -2px;
    top: -1px;
    font-size: 10px;
    color: var(--on-accent);
    background: var(--accent);
    border-radius: 9px;
    min-width: 15px;
    padding: 1px 3px;
  }
  .failure {
    padding: 10px 16px;
    color: var(--danger);
    background: var(--bg);
    flex-wrap: wrap;
    font-size: 13px;
  }
  .failure button {
    font-weight: 600;
    text-decoration: underline;
    padding: 0 6px;
  }
  .proposal {
    padding-block: 9px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .proposal p {
    margin: 5px 0;
  }
  .diff {
    padding: 6px;
    background: var(--paper);
    border-top: 1px solid var(--line);
  }
  code {
    white-space: pre-wrap;
    min-width: 0;
    flex: 1;
  }
  .search {
    border: 1px solid var(--control-border);
    border-radius: 9px;
    padding: 8px 12px;
    margin: 12px 0;
  }
  .search input {
    flex: 1;
    border: 0;
    background: transparent;
    min-width: 0;
    outline: 0;
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
  }
  .error {
    margin-top: 12px;
  }
  .menu {
    display: none;
  }
  .status :global(svg) {
    color: var(--success);
  }
  header .primary {
    margin-inline: 5px;
  }
  @media (max-width: 850px) {
    .menu {
      display: inline-flex;
    }
  }
  @media (max-width: 620px) {
    header {
      padding: 4px 6px;
      gap: 1px;
    }
    .identity {
      padding-inline: 2px;
      gap: 2px;
    }
    .status {
      font-size: 11px;
      padding-inline: 3px;
    }
    header > :global(svg) {
      display: none;
    }
  }
  @media (max-width: 390px) {
    .identity {
      flex-direction: column;
      align-items: flex-start;
      gap: 0;
    }
    .identity input {
      padding-block: 0;
    }
  }
</style>
