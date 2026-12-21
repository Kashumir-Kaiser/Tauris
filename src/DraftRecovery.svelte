<script lang="ts">
  import { call, notify, workspaceIdentity } from './api'
  import Dialog from './Dialog.svelte'
  import { type Checkpoint, resolveCheckpoint } from './checkpoints'
  import { download } from './editor/research'
  import type { Sheet } from './sheets/model'
  import type { JSONContent } from '@tiptap/core'
  import type { Note } from './editor/research'

  let {
    drafts,
    close,
    resolved,
    flush
  }: {
    drafts: Checkpoint[]
    close: () => void
    resolved: (item: Checkpoint, applied: boolean) => void
    flush: () => Promise<void>
  } = $props()
  let selected = $state('')
  const draft = $derived(drafts.find((d) => d.key === selected) ?? drafts[0])
  const sameWorkspace = $derived(draft.epoch === workspaceIdentity()?.workspace_epoch)
  let busy = $state(false),
    error = $state(''),
    confirmDiscard = $state(false)
  let current = $state<number | null>()
  const canApply = $derived(sameWorkspace && current === draft.revision && current !== null)

  function text(node: JSONContent): string {
    return node.text ?? ((node.content || []).map(text).join('') || node.attrs?.label || '')
  }
  function preview(d: Checkpoint) {
    const data = JSON.parse(d.content)
    switch (d.kind) {
      case 'document':
        return (data.content || []).map(text).join('\n').slice(0, 8000)
      case 'sheet': {
        const cells = (data as Sheet).cells
        const keys = Object.keys(cells)
        if (data.active) keys.unshift(data.active)
        return [...new Set(keys.slice(0, 80))]
          .map((k) => k + '   ' + (cells[k].raw || cells[k].image?.name || '(empty)'))
          .join('\n')
          .slice(0, 8000)
      }
      case 'note':
        return [data.title, data.quote, data.body, data.summary, data.locator]
          .filter(Boolean)
          .join('\n')
          .slice(0, 8000)
    }
  }
  async function revision(d: Checkpoint): Promise<number | null> {
    if (d.kind === 'note')
      return (
        (await call<Note[]>('list_notes', { id: d.id, limit: 1 })).find((n) => n.id === d.id)?.revision ??
        null
      )
    if (d.kind === 'document')
      return (await call<{ revision: number }>('get_document', { document_id: d.id })).revision
    return (await call<Sheet>('get_sheet', { id: d.id })).revision
  }
  $effect(() => {
    const item = draft
    let live = true
    current = undefined
    confirmDiscard = false
    error = ''
    void revision(item)
      .then((n) => {
        if (live) current = n
      })
      .catch(() => {
        if (live) current = null
      })
    return () => {
      live = false
    }
  })
  async function save(d: Checkpoint, copy: boolean) {
    const data = JSON.parse(d.content)
    const title = Array.from('Recovered · ' + (data.title || d.title || d.kind))
      .slice(0, 160)
      .join('')
    if (!copy && (d.epoch !== workspaceIdentity()?.workspace_epoch || (await revision(d)) !== d.revision))
      throw new Error('A newer version exists. Save this draft as a copy.')
    if (d.kind === 'document') {
      if (copy) await call('create_document', { title, content: data })
      else await call('save_document', { document_id: d.id, revision: d.revision, content: data })
    } else if (d.kind === 'sheet') {
      const { calculate } = await import('./sheets/engine')
      const { cells, widths, deadline_id } = data as Sheet
      await call(copy ? 'create_sheet' : 'save_sheet', {
        ...(copy ? { title } : { id: d.id, title: data.title, revision: d.revision, deadline_id }),
        cells,
        widths,
        values: calculate(cells)
      })
    } else {
      await call('save_research_note', {
        ...data,
        id: copy ? undefined : d.id,
        revision: copy ? undefined : d.revision,
        title: copy ? title : data.title?.trim() || 'Recovered note'
      })
    }
  }

  async function handle(action: 'apply' | 'copy' | 'discard') {
    if (busy) return
    if (action === 'discard' && !confirmDiscard) {
      confirmDiscard = true
      return
    }
    busy = true
    error = ''
    const item = draft
    try {
      await resolveCheckpoint(item, async () => {
        if (action === 'apply') await flush()
        if (action !== 'discard') await save(item, action === 'copy')
      })
      resolved(item, action === 'apply')
      notify(
        action === 'discard'
          ? 'Recovery draft discarded'
          : action === 'copy'
            ? 'Saved a separate recovered copy'
            : 'Recovered changes saved'
      )
    } catch (e) {
      error = String(e)
      current = await revision(item).catch(() => null)
    } finally {
      busy = false
    }
  }
  async function exportJson() {
    try {
      await download(
        'Tauris draft - ' + draft.title + '.json',
        new Blob([draft.content], { type: 'application/json' })
      )
    } catch (e) {
      error = String(e)
    }
  }
</script>

<Dialog
  title="Recover unsaved changes"
  close={() => {
    if (!busy) close()
  }}
>
  <p>Review the local draft before applying it. Closing this panel keeps the draft for later.</p>
  {#if drafts.length > 1}
    <select
      disabled={busy}
      aria-label="Unsaved drafts"
      value={draft.key}
      onchange={(e) => (selected = e.currentTarget.value)}
    >
      {#each drafts as item}
        <option value={item.key}>{item.title} · {new Date(item.updated).toLocaleString()}</option>
      {/each}
    </select>
  {/if}
  <h3>{draft.title || 'Untitled ' + draft.kind}</h3>
  <small>{draft.kind} · {new Date(draft.updated).toLocaleString()}</small>
  <pre>{preview(draft) || 'Formatting or blank content'}</pre>
  {#if !sameWorkspace}
    <p>This draft predates a workspace restore. Save a separate copy to preserve the restored version.</p>
  {:else if current !== undefined && !canApply}
    <p>
      {current === null ? 'The original is unavailable.' : 'The saved version changed.'} You can save a separate
      copy.
    </p>
  {:else if canApply}
    <p>The saved version still matches revision {current}. Applying the draft saves a new revision.</p>
  {/if}
  {#if error}<p class="error">{error}</p>{/if}
  <div class="row">
    <button class="secondary" disabled={busy} onclick={exportJson}>Export JSON</button>
    <button class="danger" disabled={busy} onclick={() => handle('discard')}>
      {confirmDiscard ? 'Confirm discard' : 'Discard draft'}
    </button>
  </div>
  <div class="row">
    <button class="secondary" disabled={busy} onclick={close}>Later</button>
    <button class={canApply ? 'secondary' : 'primary'} disabled={busy} onclick={() => handle('copy')}>
      Save a copy
    </button>
    {#if canApply}<button class="primary" disabled={busy} onclick={() => handle('apply')}>
        Apply draft
      </button>{/if}
  </div>
</Dialog>

<style>
  h3 {
    margin: 16px 0 3px;
    font-size: 15px;
    overflow-wrap: anywhere;
  }
  small,
  p {
    color: var(--muted);
    line-height: 1.5;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: inherit;
    line-height: 1.55;
    max-height: 24dvh;
    overflow: auto;
    background: var(--bg);
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 7px;
  }
  select {
    max-width: 100%;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
    margin-top: 15px;
    justify-content: flex-end;
  }
  .danger {
    color: var(--danger);
    margin-right: auto;
  }
  .error {
    color: var(--danger);
  }
</style>
