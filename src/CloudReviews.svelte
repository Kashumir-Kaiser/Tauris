<script lang="ts">
  import { call, lockWorkspace, notify, type Deadline } from './api'
  import Dialog from './Dialog.svelte'
  import { ChevronRight, ListChecks } from './icons'

  type Review = {
    review_id: string
    action: string
    created_at: string
    request: {
      id?: string
      kind?: string
      revision?: number
      document_id?: string
      suggestion_id?: string
      accept?: boolean
      name?: string
      sequence?: number
      branch?: string
      current_revision?: number
    }
  }
  type Suggestion = {
    id: string
    revision: number
    reason: string
    changes?: Record<string, string>
    original?: string
    text?: string
    mode?: string
  }
  type Preview = {
    expected_sequence: number
    next_offset?: number
    counts: Record<string, number>
    point: { at_ms?: number }
    items: { id: string; kind: string; revision: number; current_revision: number | null; title: string }[]
  }
  type Details = {
    lines: string[]
    warning?: string
    sequence?: number
  }
  let {
    refresh,
    flush,
    applied
  }: {
    refresh: number
    flush: () => Promise<void>
    applied: (review: Review) => void
  } = $props()
  let reviews = $state.raw<Review[]>([])
  let open = $state(false),
    selected = $state.raw<Review>()
  let details = $state.raw<Details>()
  let error = $state(''),
    loadingError = $state('')
  let deciding = $state(false),
    confirmed = $state(false)
  let generation = 0,
    inspection = 0

  function title({ action, request }: Review) {
    const decision = request.accept ? 'Accept' : 'Reject'
    switch (action) {
      case 'review_suggestion':
        return decision + ' document edit'
      case 'review_sheet_suggestion':
        return decision + ' spreadsheet edit'
      case 'purge_entity':
        return 'Permanently delete an entity'
      case 'undo_deadline':
        return 'Undo a deadline change'
      case 'restore_item':
        return 'Restore one ' + request.kind
      case 'restore_backup':
        return 'Restore workspace from backup'
      case 'restore_point':
        return 'Restore workspace from history'
      default:
        return 'Unknown request'
    }
  }
  function back() {
    inspection++
    selected = details = undefined
    error = ''
    confirmed = false
  }
  function close() {
    back()
    open = false
  }
  async function load() {
    const current = ++generation
    try {
      const rows = await call<Review[]>('list_cloud_reviews')
      if (current !== generation) return
      reviews = rows
      loadingError = ''
      if (!rows.length) close()
      else if (!rows.some((r) => r.review_id === selected?.review_id)) back()
    } catch (e) {
      if (current === generation) loadingError = String(e)
    }
  }
  // Reuse the app's change stream. Opening a separate stream for this
  // control would consume another connection on every window.
  $effect(() => {
    refresh
    void load()
    return () => {
      generation++
    }
  })

  async function inspect({ action, request: r }: Review): Promise<Details> {
    await flush()
    switch (action) {
      case 'review_suggestion':
      case 'review_sheet_suggestion': {
        const document = action === 'review_suggestion'
        const rows = document
          ? await call<Suggestion[]>('list_suggestions', { document_id: r.document_id })
          : await call<Suggestion[]>('list_sheet_suggestions', { id: r.id })
        const item = rows.find((row) => row.id === (document ? r.id : r.suggestion_id))
        if (!item) throw new Error('This suggestion is no longer pending.')
        const lines = document
          ? [
              item.mode?.replaceAll('_', ' ') || 'Edit',
              item.original && 'Original\n' + item.original,
              'Proposed\n' + item.text
            ]
          : Object.entries(item.changes || {}).map(([cell, value]) => cell + ' → ' + (value || 'Clear cell'))
        return { lines: ['Revision ' + item.revision, ...lines, item.reason].filter((s): s is string => !!s) }
      }
      case 'undo_deadline': {
        const current = await call<Deadline>('get_deadline', { id: r.id })
        if (current.revision !== r.revision) throw new Error('This deadline has changed.')
        return {
          lines: [
            current.title,
            current.project + ' · ' + current.due_local,
            r.revision === 1
              ? 'Undo creation by moving this deadline to Trash.'
              : 'Revert the schedule to revision ' + (r.revision - 1) + '.'
          ]
        }
      }
      case 'purge_entity': {
        for (let offset = 0; ; offset += 100) {
          const rows = await call<{ id: string; name: string; revision: number }[]>('list_trashed_entities', {
            limit: 100,
            offset
          })
          const item = rows.find((row) => row.id === r.id)
          if (item) {
            if (item.revision !== r.revision) throw new Error('This entity has changed.')
            const counts = await call<{ items: number; projects: number }>('entity_deletion_info', {
              id: r.id
            })
            return {
              lines: [item.name, counts.items + ' linked items · ' + counts.projects + ' projects'],
              warning:
                'Deleting this entity and its connections is permanent. Original mention text stays intact.'
            }
          }
          if (rows.length < 100) throw new Error('This entity is no longer in Trash.')
        }
      }
      case 'restore_item':
      case 'restore_backup':
      case 'restore_point': {
        let p = await call<Preview>(action === 'restore_backup' ? 'verify_backup' : 'preview_point', r)
        if (!Number.isSafeInteger(p.expected_sequence))
          throw new Error('Unable to verify the current workspace.')
        const lines = [r.name || 'Save ' + r.sequence + (r.branch ? ' · ' + r.branch : '')]
        if (p.point?.at_ms) lines.push(new Date(p.point.at_ms).toLocaleString())
        if (action === 'restore_item') {
          const target = (i: Preview['items'][number]) => i.id === r.id && i.kind === r.kind
          while (!p.items.some(target) && p.next_offset != null) {
            const next = await call<Preview>('preview_point', { ...r, offset: p.next_offset })
            if (next.expected_sequence !== p.expected_sequence)
              throw new Error('The workspace has changed. Check again.')
            p = next
          }
          const item = p.items.find(target)
          if (!item) throw new Error('The requested item was not found at this save.')
          if (item.current_revision !== (r.current_revision ?? null))
            throw new Error('The current revision has changed.')
          lines.push(item.title, 'Restore revision ' + item.revision)
          return {
            lines,
            sequence: p.expected_sequence,
            warning: 'This restores only the selected item. Its current contents will be replaced.'
          }
        }
        lines.push(
          Object.entries(p.counts)
            .map(([kind, n]) => n + ' ' + kind)
            .join(' · ')
        )
        return {
          lines,
          sequence: p.expected_sequence,
          warning:
            'This replaces the whole workspace. Tauris will make a safety copy, pause Cloud sync, turn off local MCP and reload. You may need to sign in again.'
        }
      }
      default:
        throw new Error('Unsupported request. You can decline it.')
    }
  }
  async function review(item: Review) {
    back()
    selected = item
    const current = inspection
    try {
      const info = await inspect(item)
      if (inspection === current) details = info
    } catch (e) {
      if (inspection === current) error = String(e)
    }
  }
  async function decide(item: Review, approve: boolean) {
    if (deciding || (approve && (!details || (details.warning && !confirmed)))) return
    deciding = true
    const current = inspection
    try {
      await call('decide_cloud_review', {
        review_id: item.review_id,
        approve,
        ...(approve && details?.sequence !== undefined ? { preview_sequence: details.sequence } : {})
      })
      if (approve && ['restore_backup', 'restore_point'].includes(item.action)) {
        lockWorkspace()
        return
      }
      back()
      if (approve) applied(item)
      notify(approve ? 'Cloud request applied' : 'Cloud request declined')
      await load()
    } catch (e) {
      if (current === inspection) {
        details = undefined
        confirmed = false
        error = String(e)
      } else notify(String(e), true)
    } finally {
      deciding = false
    }
  }
</script>

{#if reviews.length || loadingError}
  <button
    class="inbox"
    onclick={() => {
      open = true
      void load()
    }}
  >
    <ListChecks size={16} />Cloud requests ({reviews.length}{reviews.length === 50 ? '+' : ''})
    {#if loadingError}
      · Retry{/if}
  </button>
{/if}
{#if open}
  <Dialog title="Cloud requests" {close}>
    {#if loadingError}<p class="error" role="alert">{loadingError}</p>{/if}
    {#if selected}
      <div class="preview">
        <h3>{title(selected)}</h3>
        <small>{new Date(selected.created_at).toLocaleString()}</small>
        {#if selected.request.id}
          <p class="muted">{selected.request.document_id || selected.request.id}</p>
        {/if}
        {#if details}
          {#each details.lines as line}<p>{line}</p>{/each}
        {:else if error}
          <p class="error" role="alert">{error}</p>
          <button class="secondary" onclick={() => selected && review(selected)} disabled={deciding}>
            Check again
          </button>
        {:else}
          <p role="status">Checking this request…</p>
        {/if}
      </div>
      {#if details?.warning}
        <label><input type="checkbox" bind:checked={confirmed} />{details.warning}</label>
      {/if}
      <footer>
        <button class="secondary" disabled={deciding} onclick={back}>Back</button>
        <div class="spacer"></div>
        <button class="secondary" disabled={deciding} onclick={() => selected && decide(selected, false)}>
          Decline
        </button>
        <button
          class="primary"
          disabled={deciding || !details || (!!details.warning && !confirmed) || !!loadingError}
          onclick={() => selected && decide(selected, true)}
        >
          Approve
        </button>
      </footer>
    {:else}
      <p>Review each request from ChatGPT. Declining leaves your work unchanged.</p>
      <div class="preview">
        {#each reviews as item (item.review_id)}
          <button class="row" disabled={deciding} onclick={() => review(item)}>
            <span>{title(item)}<small>{new Date(item.created_at).toLocaleString()}</small></span>
            <ChevronRight size={16} />
          </button>
        {/each}
      </div>
    {/if}
  </Dialog>
{/if}

<style>
  .inbox {
    background: var(--tint);
    color: var(--accent);
    font-weight: 550;
    font-size: 13px;
    min-height: var(--control-height);
  }
  .preview {
    max-height: min(48dvh, 430px);
    overflow: auto;
    overflow-wrap: anywhere;
  }
  .row,
  footer {
    width: 100%;
    display: flex;
    justify-content: space-between;
    gap: 8px;
  }
  .row {
    text-align: left;
    border-bottom: 1px solid var(--line);
    padding: 10px 4px;
  }
  .row:hover {
    background: var(--hover);
  }
  small {
    display: block;
    color: var(--muted);
  }
  p {
    margin: 8px 0;
    white-space: pre-wrap;
  }
  label {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    color: var(--danger);
    font-size: 13px;
    margin-top: 10px;
  }
  footer {
    margin-top: 14px;
  }
  @media print {
    .inbox {
      display: none;
    }
  }
</style>
