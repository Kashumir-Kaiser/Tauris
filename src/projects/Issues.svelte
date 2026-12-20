<script lang="ts">
  import { call } from '../api'
  import { navigate, connections } from '../project'
  import { MessageSquareText, Link2, ChevronLeft, ChevronRight, CircleAlert } from '../icons'
  import { dateLabel } from './items'
  import Glyph from './Glyph.svelte'

  let { projectId, version }: { projectId: string; version: number } = $props()
  const statuses = { open: 'Open', in_review: 'In review', resolved: 'Resolved' }
  type Status = keyof typeof statuses
  type Issue = {
    id: string
    kind: 'document' | 'sheet'
    file_id: string
    file_title: string
    body: string
    status: Status
    actor: string
    reply_count: number
    updated_at: string
    range?: string
    stale: boolean
    revision: number
  }
  let rows = $state.raw<Issue[]>([]),
    issueStatus = $state('all'),
    kind = $state(''),
    offset = $state(0)
  let loading = $state(true),
    error = $state(''),
    refresh = $state(0),
    saving = $state('')
  $effect(() => {
    const args = { project_id: projectId, status: issueStatus, kind: kind || undefined, limit: 31, offset }
    void version
    void refresh
    let stale = false
    loading = true
    error = ''
    call<Issue[]>('list_issues', args)
      .then((result) => {
        if (!stale) {
          rows = result
          if (!result.length && offset) offset = Math.max(0, offset - 30)
        }
      })
      .catch((e) => {
        if (!stale) error = String(e)
      })
      .finally(() => {
        if (!stale) loading = false
      })
    return () => {
      stale = true
    }
  })
  async function update(item: Issue, status: string) {
    saving = item.id
    try {
      await call('update_issue', { id: item.id, revision: item.revision, status })
      refresh++
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      saving = ''
    }
  }
</script>

<div class="project-filters">
  <h2>Issues</h2>
  <div class="spacer"></div>
  <select aria-label="Issue status" bind:value={issueStatus} onchange={() => (offset = 0)}>
    <option value="all">All statuses</option>
    {#each Object.entries(statuses) as [key, label]}<option value={key}>{label}</option>{/each}
  </select>
  <select aria-label="Issue file type" bind:value={kind} onchange={() => (offset = 0)}>
    <option value="">All files</option><option value="document">Documents</option><option value="sheet">
      Sheets
    </option>
  </select>
</div>
{#if error}<p role="alert" class="error">
    {error} <button class="secondary" onclick={() => refresh++}>Reload</button>
  </p>{/if}
{#each rows.slice(0, 30) as item (item.id)}
  <div class="issue">
    <button class="main" onclick={() => navigate('issue', item.id, undefined, projectId)}>
      <Glyph kind={item.kind} />
      <span>
        <small>{item.file_title}{item.range ? ' · ' + item.range : ''}</small>
        <strong>{item.body}</strong>
        <small class="meta">
          <MessageSquareText size={13} />{item.reply_count}
          {item.reply_count === 1 ? 'reply' : 'replies'} · {item.actor === 'assistant' ? 'ChatGPT' : 'You'} · {dateLabel(
            item.updated_at
          )}
          {#if item.stale}<b><CircleAlert size={13} />Check location</b>{/if}
        </small>
      </span>
    </button>
    <div class="actions">
      <select
        aria-label={'Status for ' + item.body}
        disabled={!!saving}
        class={item.status}
        value={item.status}
        onchange={(e) => update(item, e.currentTarget.value)}
      >
        {#each Object.entries(statuses) as [key, label]}<option value={key}>{label}</option>{/each}
      </select>
      <button
        class="icon"
        title="Connections"
        aria-label={'Connections for ' + item.body}
        onclick={() => connections('issue', item.id, projectId)}
      >
        <Link2 size={16} />
      </button>
    </div>
  </div>
{:else}
  {#if !error}
    <div class="project-empty">
      {#if loading}Loading issues…
      {:else}<MessageSquareText size={25} /><strong>
          {issueStatus !== 'all' || kind ? 'No matching issues' : 'No issues in this project'}
        </strong>
        <p>Select text in a document or cells in a sheet to start a discussion.</p>
      {/if}
    </div>
  {/if}
{/each}
{#if offset || rows.length > 30}
  <footer>
    <button class="icon" aria-label="Previous issues" disabled={!offset} onclick={() => (offset -= 30)}>
      <ChevronLeft size={16} />
    </button>
    {offset / 30 + 1}<button
      class="icon"
      aria-label="Next issues"
      disabled={rows.length <= 30}
      onclick={() => (offset += 30)}
    >
      <ChevronRight size={16} />
    </button>
  </footer>
{/if}

<style>
  h2 {
    font-size: 16px;
    color: var(--heading);
  }
  .issue,
  .main,
  .meta,
  .actions,
  footer,
  .meta b {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .issue {
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .main {
    flex: 1;
    min-width: min(250px, 100%);
    text-align: left;
    align-items: start;
    justify-content: start;
    gap: 9px;
  }
  .main > span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .main:hover strong {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  small {
    font-size: 12px;
    color: var(--muted);
  }
  strong {
    margin: 1px 0 3px;
    font-size: 13px;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-weight: 540;
  }
  .meta,
  .meta b {
    gap: 5px;
    flex-wrap: wrap;
  }
  .meta b {
    font-weight: 570;
    margin-left: 8px;
  }
  .actions {
    margin-left: auto;
  }
  .actions select {
    font-size: 12px;
    border-radius: var(--radius);
    border: 1px solid currentColor;
    background: var(--surface);
    color: var(--accent);
    padding: 5px 8px;
    min-height: var(--control-height);
    font-weight: 530;
  }
  .actions .in_review,
  .meta b {
    color: var(--warning);
  }
  .actions .resolved {
    color: var(--muted);
  }
  option {
    background: var(--surface);
    color: var(--ink);
  }
  footer {
    justify-content: flex-end;
    margin-top: 12px;
  }
</style>
