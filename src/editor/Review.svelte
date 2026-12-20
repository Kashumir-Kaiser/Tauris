<script lang="ts">
  import { Sparkles, History, Check, ArrowDown, RotateCcw } from '../icons'
  import { navigate } from '../project'
  import { call } from '../api'
  import { type Suggestion, type Revision, type Draft, preview } from './document'
  import { timestamp, fail } from './research'

  let {
    deadlineId,
    history,
    revision,
    suggestions,
    busy,
    onreview,
    onrestore,
    onjump
  }: {
    deadlineId: string
    history: boolean
    revision: number
    suggestions: Suggestion[]
    busy: boolean
    onreview: (id: string, accept: boolean) => void
    onrestore: (draft: Draft) => void
    onjump: (block: string, from?: number, to?: number) => void
  } = $props()
  let revisions = $state.raw<Revision[]>([])
  let selected = $state.raw<Draft>()
  let more = $state(false)
  let request = 0

  async function load(offset = 0) {
    const id = ++request
    try {
      const rows = await call<Revision[]>('list_revisions', { deadline_id: deadlineId, offset, limit: 30 })
      if (id !== request) return
      revisions = offset ? revisions.concat(rows) : rows
      more = rows.length === 30
    } catch (e) {
      fail(e)
    }
  }
  $effect(() => {
    void revision
    if (history) void load()
  })
  async function inspect(rev: number) {
    try {
      selected = await call<Draft>('read_document', { deadline_id: deadlineId, revision: rev })
    } catch (e) {
      fail(e)
    }
  }
</script>

{#if history}
  <h2><History size={16} /> Version history</h2>
  {#if selected}
    <article>
      <small>Revision {selected.revision} · {timestamp(selected.updated_at)}</small>
      <p class="excerpt">{preview(selected.content) || 'Blank document'}</p>
      <p>Restoring creates a new revision. Your previous writing stays in history.</p>
      <div class="actions">
        <button class="secondary" disabled={busy} onclick={() => (selected = undefined)}>Back</button>
        <button
          class="primary"
          disabled={busy}
          onclick={() => {
            onrestore(selected!)
            selected = undefined
          }}
        >
          <RotateCcw size={13} /> Restore
        </button>
      </div>
    </article>
  {:else}
    {#each revisions as rev (rev.revision)}
      <button
        class="revision"
        aria-current={rev.revision === revision ? 'true' : undefined}
        disabled={rev.revision === revision || busy}
        onclick={() => inspect(rev.revision)}
      >
        <strong>{timestamp(rev.updated_at)}</strong>
        <small>
          #{rev.revision} · {rev.word_count} words · {rev.actor === 'assistant'
            ? 'ChatGPT'
            : rev.actor === 'system'
              ? 'Created'
              : 'You'}
        </small>
        <span>{rev.revision === revision ? 'Current' : 'View revision'}</span>
      </button>
    {/each}
    {#if more}<button class="secondary" onclick={() => load(revisions.length)}>Earlier versions</button>{/if}
  {/if}
{:else}
  <h2><Sparkles size={16} /> Suggested edits</h2>
  {#each suggestions as s (s.id)}
    <article>
      <small>ChatGPT · {timestamp(s.created_at)}</small>
      {#if s.issue_id}<button class="jump" onclick={() => navigate('issue', s.issue_id!)}>
          Open linked issue
        </button>{/if}
      {#if s.reason}<p>{s.reason}</p>{/if}
      {#if s.block_id}
        <button
          class="jump"
          onclick={() =>
            onjump(
              s.block_id!,
              s.revision === revision ? s.from : undefined,
              s.revision === revision ? s.to : undefined
            )}
        >
          {s.mode === 'replace_selection'
            ? 'Replace selection'
            : s.mode === 'replace'
              ? 'Replace passage'
              : 'Insert after passage'}
        </button>
        <p class={{ old: s.mode.startsWith('replace') }}>{s.original}</p>
        <ArrowDown size={14} />
      {:else}
        <p>Append to the end of the draft</p>
      {/if}
      <p class="new">{s.text}</p>
      {#if s.revision !== revision}
        <p class="warning">Your draft has changed. Request a new suggestion for revision {revision}.</p>
      {/if}
      <div class="actions">
        <button class="secondary" disabled={busy} onclick={() => onreview(s.id, false)}>Reject</button>
        <button
          class="primary"
          disabled={busy || s.revision !== revision}
          onclick={() => onreview(s.id, true)}
        >
          <Check size={14} /> Accept
        </button>
      </div>
    </article>
  {:else}
    <div class="empty">
      <Sparkles size={24} />
      <strong>No pending edits</strong>
      <p>
        Ask ChatGPT to suggest a change to this draft. Review it here before it becomes part of your writing.
      </p>
    </div>
  {/each}
{/if}

<style>
  h2,
  .actions {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  h2 {
    font-size: 15px;
    margin: 4px 0 14px;
  }
  .revision,
  article {
    display: block;
    width: 100%;
    padding: 10px 11px;
    font-size: 13px;
    text-align: left;
    line-height: 1.5;
    overflow-wrap: anywhere;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    margin-bottom: 8px;
  }
  .revision {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 3px 6px;
  }
  .revision strong {
    grid-column: 1/-1;
    font-weight: 550;
  }
  .revision[aria-current='true'] {
    background: var(--tint);
  }
  .revision:disabled {
    opacity: 1;
    border-color: var(--control-border);
  }
  .revision:not(:disabled):hover {
    border-color: var(--accent);
  }
  small {
    color: var(--muted);
    display: block;
    font-size: 11.5px;
  }
  .revision span,
  .jump {
    color: var(--accent);
    font-size: 12px;
    padding: 0;
    display: block;
    margin-top: 0;
  }
  .jump {
    padding: 4px 0;
    text-align: left;
  }
  .jump:hover {
    text-decoration: underline;
  }
  p {
    margin: 7px 0;
    white-space: pre-wrap;
  }
  .old,
  .new,
  .excerpt {
    padding: 8px;
    font: 400 15px/1.5 var(--serif);
    border-radius: 5px;
  }
  .old {
    color: var(--danger);
    border-left: 3px solid currentColor;
    background: var(--surface);
    text-decoration: line-through;
  }
  .new {
    border-left: 3px solid currentColor;
    background: var(--tint);
    color: var(--accent);
  }
  .excerpt {
    max-height: 45vh;
    overflow: auto;
    background: var(--bg);
  }
  .actions {
    justify-content: flex-end;
    margin-top: 10px;
    flex-wrap: wrap;
  }
  button.primary,
  button.secondary {
    padding: 5px 10px;
    font-size: 12px;
  }
  .warning {
    color: var(--warning);
    font-size: 12px;
  }
  .empty {
    text-align: center;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
    padding: 24px 12px;
  }
  .empty strong {
    display: block;
    color: var(--ink);
    margin-top: 12px;
  }
</style>
