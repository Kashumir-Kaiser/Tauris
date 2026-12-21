<script lang="ts">
  import { fromAction } from 'svelte/attachments'
  import { untrack, onDestroy, tick } from 'svelte'
  import { call, fail, type SourceAnchor } from '../api'
  import { createCheckpoint } from '../checkpoints'
  import EntityText from '../entities/EntityText.svelte'
  import type { Tag } from '../entities/model'
  import { mentions } from '../entities/mentions'
  import { timestamp, type Note } from '../editor/research'
  import { CalendarDays, ChevronRight, Quote, X, BookOpen, FileText } from '../icons'
  import type { SourcePage } from './files'
  import { followUp, type Clip } from './notebook'

  let {
    source,
    projectId,
    clip,
    notes,
    tags,
    filter = $bindable(),
    loading,
    more,
    loadMore,
    onsave,
    edit,
    jump,
    oncite,
    clear
  }: {
    source: SourcePage
    projectId: string
    clip: Clip
    notes: Note[]
    tags: Record<string, Tag[]>
    filter: 'all' | 'quotes'
    loading: boolean
    more: boolean
    loadMore: () => void
    onsave: (note: Note) => void
    edit: (note: Note) => void
    jump: (anchor: SourceAnchor) => void
    oncite: (note: Note) => void
    clear: () => void
  } = $props()
  let body = $state(''),
    title = $state(''),
    kind = $state('Observation'),
    pinned = $state<Clip>(),
    busy = $state(false)
  let current = $derived(pinned ?? clip)
  let checkpoint = untrack(() => createCheckpoint('note', crypto.randomUUID(), source.title))
  let field: HTMLTextAreaElement
  function payload() {
    return {
      project_id: projectId,
      source_id: source.id,
      source_page: current.anchor.page || undefined,
      source_anchor: current.anchor.page ? current.anchor : undefined,
      locator: current.locator,
      quote: current.quote,
      title: (title.trim() || source.title).slice(0, 500),
      body: body.trim(),
      author: current.anchor.speaker ?? '',
      tags: [kind],
      url: source.url ?? ''
    }
  }
  $effect(() => {
    void title
    void body
    void kind
    void pinned
    if (!title.trim() && !body.trim()) {
      if (pinned) pinned = undefined
      void checkpoint.acknowledged()
      return
    }
    if (!pinned) pinned = $state.snapshot(clip)
    checkpoint.schedule(() => ({ revision: 0, data: payload() }))
  })
  onDestroy(() => checkpoint.dispose())
  async function save() {
    if (busy || (!body.trim() && !current.quote)) return
    busy = true
    try {
      await checkpoint.capture()
      const saved = await call<Note>('save_research_note', payload())
      await checkpoint.acknowledged()
      if (kind === 'Follow-up') followUp(projectId, source.id, source.title, current, saved)
      else void tick().then(() => field?.focus())

      body = ''
      title = ''
      kind = 'Observation'
      pinned = undefined
      clear()
      onsave(saved)
    } catch (e) {
      fail(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="notes">
  <form
    onsubmit={(e) => {
      e.preventDefault()
      void save()
    }}
  >
    <div class="meta">
      <select aria-label="Note type" bind:value={kind} disabled={busy}>
        <option>Observation</option><option>Question</option><option>Key figure</option><option>
          Follow-up
        </option>
      </select>
      <button
        class="location"
        type="button"
        disabled={!current.anchor.page}
        onclick={() => jump(current.anchor)}
        title="Show passage"
      >
        <BookOpen size={13} /><span class="clip">
          {current.locator || 'Source'}{current.anchor.paragraph ? ' · ¶' + current.anchor.paragraph : ''}
        </span>
      </button>
    </div>
    {#if pinned && (clip.anchor.page !== pinned.anchor.page || clip.anchor.start !== pinned.anchor.start || clip.anchor.end !== pinned.anchor.end)}
      <button type="button" class="relocate" onclick={() => (pinned = $state.snapshot(clip))}>
        Use current {clip.quote ? 'selection' : 'location'}
      </button>
    {/if}
    {#if current.quote}
      <div class="excerpt">
        <Quote size={14} />
        <blockquote>{current.quote}</blockquote>
        <button
          type="button"
          class="icon"
          title="Remove quote"
          aria-label="Remove quote"
          onclick={() => {
            clear()
            if (pinned)
              pinned = {
                ...pinned,
                quote: '',
                anchor: {
                  page: pinned.anchor.page,
                  start_ms: pinned.anchor.start_ms,
                  end_ms: pinned.anchor.end_ms,
                  speaker: pinned.anchor.speaker
                }
              }
          }}
        >
          <X size={14} />
        </button>
      </div>
    {/if}
    <input
      aria-label="Note heading"
      placeholder="Heading (optional)"
      maxlength="500"
      bind:value={title}
      disabled={busy}
    />
    <textarea
      {@attach fromAction(mentions)}
      bind:this={field}
      aria-label="Quick note"
      placeholder="Write a note… Use @ or $ to tag."
      bind:value={body}
      maxlength="200000"
      rows="4"
      disabled={busy}
      onkeydown={(e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
          e.preventDefault()
          void save()
        }
      }}></textarea>
    <div class="bottom">
      <small>{kind === 'Follow-up' ? 'Set the due date after saving' : 'Ctrl + Enter'}</small>
      <button class="primary" disabled={busy || (!body.trim() && !current.quote)}>
        {busy ? 'Saving…' : kind === 'Follow-up' ? 'Save & schedule' : 'Add note'}
      </button>
    </div>
  </form>
  <div class="tabs">
    <button aria-pressed={filter === 'all'} onclick={() => (filter = 'all')}>
      All notes {#if filter === 'all'}<small>{notes.length}{more ? '+' : ''}</small>{/if}
    </button>
    <button aria-pressed={filter === 'quotes'} onclick={() => (filter = 'quotes')}>Highlights</button>
  </div>
  {#each notes as n (n.id)}
    <article>
      <div class="meta">
        <time datetime={n.created_at}>{timestamp(n.created_at)}</time>
        {#if n.tags.length}<small>{n.tags[0]}</small>{/if}
      </div>
      <div class="entry">
        <button class="open-note" aria-label={'Open note ' + n.title} onclick={() => edit(n)}></button>
        {#if n.title !== source.title}<strong>{n.title}</strong>{/if}
        {#if n.quote}<blockquote>{n.quote}</blockquote>{/if}
        {#if n.body || n.summary}<p>
            <EntityText text={n.body || n.summary || ''} entities={tags[n.id] ?? []} />
          </p>{/if}
        {#if !n.quote && !n.body && !n.summary && n.title === source.title}<strong>
            {n.title}<ChevronRight size={14} />
          </strong>{/if}
      </div>
      {#if n.source_anchor?.status === 'missing' || n.source_anchor?.status === 'ambiguous'}<p class="stale">
          The original passage could not be matched precisely.
        </p>{/if}
      <div class="bottom">
        <button
          class="location"
          title="Show passage"
          onclick={() => jump(n.source_anchor ?? { page: n.source_page || 1 })}
        >
          <BookOpen size={13} /><span class="clip">
            {n.locator || 'Source'}{n.source_anchor?.paragraph ? ' · ¶' + n.source_anchor.paragraph : ''}
          </span>
        </button>
        <button
          class="icon"
          aria-label={'Schedule follow-up for ' + n.title}
          title="Schedule follow-up"
          onclick={() => followUp(projectId, source.id, source.title, undefined, n)}
        >
          <CalendarDays size={15} />
        </button>
        <button
          class="icon"
          aria-label={'Cite ' + n.title + ' in draft'}
          title="Cite in draft"
          onclick={() => oncite(n)}
        >
          <FileText size={15} />
        </button>
      </div>
    </article>
  {:else}
    <p class="empty muted">
      {loading
        ? 'Opening notebook…'
        : filter === 'quotes'
          ? 'Select an excerpt to save a highlight.'
          : 'Notes are saved with the time and source location.'}
    </p>
  {/each}
  {#if more}<button class="secondary" disabled={loading} onclick={loadMore}>Load more notes</button>{/if}
</div>

<style>
  .notes {
    padding: 12px;
    overflow: auto;
    min-height: 0;
    height: 100%;
    scrollbar-width: thin;
    background: var(--bg);
    overscroll-behavior: contain;
  }
  form,
  article {
    padding: 11px;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    background: var(--surface);
    display: grid;
    gap: 8px;
    grid-template-columns: minmax(0, 1fr);
    margin-bottom: 9px;
  }
  form textarea:focus-visible,
  form input:focus-visible {
    outline: none;
    box-shadow: 0 1px 0 var(--accent);
  }
  form:focus-within {
    border-color: var(--accent);
  }
  .meta,
  .bottom,
  .tabs,
  .excerpt {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .meta,
  .bottom {
    justify-content: space-between;
  }
  input,
  select,
  textarea {
    min-width: 0;
    color: var(--ink);
    background: transparent;
    border: none;
    padding: 3px;
    outline-offset: 0;
  }
  input {
    font-weight: 600;
    font-size: 14px;
  }
  textarea {
    width: 100%;
    resize: vertical;
    line-height: 1.56;
    min-height: 70px;
    max-height: 45vh;
  }
  select {
    border: 1px solid var(--line);
    border-radius: 5px;
    font-size: 12px;
    background: var(--surface);
    color: var(--ink);
  }
  .location,
  .relocate {
    min-height: 24px;
    font-size: 12px;
    min-width: 0;
    justify-content: start;
    color: var(--accent);
    padding: 4px 0;
  }
  .bottom .location {
    margin-right: auto;
  }
  small,
  time {
    font-size: 11.5px;
    color: var(--muted);
  }
  small {
    overflow-wrap: anywhere;
  }
  .tabs {
    border-bottom: 1px solid var(--line);
    margin: 12px 0;
    padding-bottom: 5px;
  }
  .tabs button {
    min-height: 24px;
    padding: 5px 7px;
    color: var(--muted);
    border-radius: 5px;
    font-weight: 550;
  }
  button[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent);
  }
  .open-note {
    position: absolute;
    inset: 0;
    width: 100%;
    z-index: 1;
  }
  .entry p :global(button) {
    position: relative;
    z-index: 2;
  }
  .entry {
    position: relative;
    min-height: 24px;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    text-align: left;
    justify-content: stretch;
    gap: 6px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .entry:hover {
    color: var(--accent);
  }
  .location:hover,
  .relocate:hover {
    color: var(--accent);
    text-decoration: underline;
  }
  blockquote,
  p {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    overflow: hidden;
  }
  blockquote {
    padding-left: 8px;
    border-left: 2px solid var(--accent);
    font-family: var(--serif);
    font-size: 14px;
  }
  .excerpt {
    align-items: start;
    color: var(--accent);
  }
  .excerpt blockquote {
    flex: 1;
    line-height: 1.45;
  }
  .excerpt .icon {
    width: 24px;
    height: 24px;
  }
  .stale {
    color: var(--warning);
    font-size: 12px;
  }
  .empty {
    text-align: center;
    padding: 22px 12px;
  }
</style>
