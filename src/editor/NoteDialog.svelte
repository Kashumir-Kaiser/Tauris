<script lang="ts">
  import { fromAction } from 'svelte/attachments'
  import { onMount, onDestroy, untrack } from 'svelte'
  import { X, FileText, Paperclip, Download, NotebookPen, Quote, Clipboard } from '../icons'
  import { call, notify, encodeAnchor, type SourceAnchor } from '../api'
  import { createCheckpoint } from '../checkpoints'
  import { mentions } from '../entities/mentions'
  import EntityText from '../entities/EntityText.svelte'
  import EntityTags from '../entities/EntityTags.svelte'
  import { followUp } from '../sources/notebook'
  import { connections, navigate, type Item } from '../project'
  import { type Note, upload, downloadAttachment, timestamp, detail, fail } from './research'

  let {
    note,
    deadlineId,
    projectId,
    prefill,
    readonly = false,
    onclose,
    onsaved,
    oncite,
    onopen
  }: {
    note?: Note
    deadlineId?: string
    projectId?: string
    prefill?: {
      source_id?: string
      source_page?: number
      source_anchor?: SourceAnchor
      title?: string
      quote?: string
      url?: string
      locator?: string
    }
    readonly?: boolean
    onclose: () => void
    onsaved: (n: Note) => void
    oncite?: (n: Note) => void
    onopen?: (id: string, block?: string) => void
  } = $props()
  const initial = untrack(() => note)
  const defaults = untrack(() => prefill)
  let dialog: HTMLDialogElement
  let documents = $state.raw<Item[]>([])
  let document_id = $state(
    untrack(() => (initial ? (initial.document_id ?? initial.deadline_id ?? '') : (deadlineId ?? '')))
  )
  const project_id = untrack(() => (initial ? (initial.project_id ?? undefined) : projectId || undefined))
  let title = $state(initial?.title ?? defaults?.title ?? '')
  let url = $state(initial?.url ?? defaults?.url ?? '')
  let author = $state(initial?.author ?? '')
  let published = $state(initial?.published ?? '')
  let quote = $state(initial?.quote ?? defaults?.quote ?? '')
  let locator = $state(initial?.locator ?? defaults?.locator ?? '')
  let body = $state(initial?.body ?? '')
  let summary = $state(initial?.summary ?? '')
  let tags = $state(initial?.tags.join(', ') ?? '')
  let attachment = $state<Note['attachment']>(initial?.attachment ?? null)
  let selectedFile = $state<File>()
  let editing = $state(!initial)
  let saving = $state(false)
  let error = $state('')
  let current = $state.raw<Note | undefined>(initial)
  let historical = $derived(!!current && current.evidence_id !== note?.evidence_id)
  async function readRevision(evidence_id: string) {
    try {
      current = await call<Note>('get_evidence', { evidence_id })
    } catch (e) {
      error = String(e)
    }
  }
  let query = $state('')
  let loaded = $state(false)

  onMount(() => {
    dialog.showModal()
    if (initial && !initial.backlinks) {
      call<Note>('get_evidence', { evidence_id: initial.evidence_id })
        .then((n) => (current = n))
        .catch(fail)
    }
  })
  $effect(() => {
    if (deadlineId || projectId || note) return
    const search = query
    let active = true
    const timer = setTimeout(async () => {
      try {
        const list = await call<Item[]>('list_items', {
          kind: 'document',
          query: search,
          limit: 100
        })
        if (active) {
          documents = list
          document_id = list[0]?.id ?? ''
          loaded = true
        }
      } catch (e) {
        error = String(e)
      }
    }, 150)
    return () => {
      active = false
      clearTimeout(timer)
    }
  })

  const checkpoint = untrack(() =>
    createCheckpoint('note', initial?.id ?? crypto.randomUUID(), title || 'New research note')
  )
  function payload() {
    return {
      document_id: document_id || undefined,
      source_id: initial?.source_id ?? defaults?.source_id,
      source_page: initial?.source_page ?? defaults?.source_page,
      source_anchor:
        quote === (initial?.quote ?? defaults?.quote ?? '')
          ? (initial?.source_anchor ?? defaults?.source_anchor)
          : undefined,
      project_id,
      id: note?.id,
      revision: note?.revision,
      title: title.trim(),
      url: url.trim(),
      author,
      published,
      quote,
      locator,
      body,
      summary,
      attachment,
      tags: tags
        .split(',')
        .map((t) => t.trim())
        .filter(Boolean)
    }
  }
  function record() {
    if (!editing) return
    checkpoint.schedule(() => ({ revision: initial?.revision ?? 0, data: payload() }))
  }
  function discard() {
    void checkpoint.acknowledged()
    onclose()
  }
  onDestroy(() => checkpoint.dispose())
  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (saving || !title.trim() || (!document_id && !project_id)) return
    error = ''
    saving = true
    try {
      if (selectedFile) attachment = await upload(selectedFile)
      await checkpoint.capture()
      const saved = await call<Note>('save_research_note', payload())
      await checkpoint.acknowledged()
      onsaved(saved)
      notify('Research note saved')
    } catch (e) {
      error = String(e)
    } finally {
      saving = false
    }
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="note-dialog-label"
  oncancel={(event) => (saving ? event.preventDefault() : discard())}
>
  <form onsubmit={save} oninput={record}>
    <header>
      <NotebookPen size={17} />
      <strong id="note-dialog-label">
        {editing
          ? note
            ? 'Edit research note'
            : 'New research note'
          : readonly
            ? 'Cited evidence'
            : 'Research note'}
      </strong>
      <button class="icon" type="button" aria-label="Close note" disabled={saving} onclick={discard}>
        <X size={18} />
      </button>
    </header>
    <section>
      {#if !editing && current}
        <article>
          <h2>{current.title}</h2>
          {#if detail(current)}<p>{detail(current)}</p>{/if}
          {#if current.url}
            <button
              type="button"
              class="plain source"
              title="Copy source link"
              onclick={() =>
                navigator.clipboard
                  .writeText(current!.url)
                  .then(() => notify('Link copied'))
                  .catch(fail)}
            >
              <Clipboard size={14} />
              {current.url}
            </button>
          {/if}
          {#if current.source_id}
            <button
              type="button"
              class="plain"
              onclick={() => {
                onclose()
                navigate(
                  'source',
                  current!.source_id!,
                  current!.source_anchor
                    ? encodeAnchor(current!.source_anchor)
                    : current?.source_page
                      ? 'Page ' + current.source_page
                      : current?.locator,
                  project_id
                )
              }}
            >
              <FileText size={14} />Open source
            </button>
          {/if}
          {#if !readonly && !historical}
            <EntityTags kind="note" id={current.id} text={current.body || current.quote} />
            {#if current.source_id && project_id}<button
                type="button"
                class="plain"
                onclick={() => {
                  onclose()
                  followUp(project_id!, current!.source_id!, current!.title, undefined, current)
                }}
              >
                Schedule follow-up
              </button>{/if}
          {/if}
          {#if current.quote}<blockquote>{current.quote}</blockquote>{/if}
          {#if current.body}<h3>Personal notes</h3>
            <p><EntityText text={current.body} id={current.id} kind="note" /></p>{/if}
          {#if current.summary}<h3>AI summary</h3>
            <p><EntityText text={current.summary} id={current.id} kind="note" /></p>{/if}
          {#if current.attachment}
            <button
              type="button"
              class="plain"
              onclick={() => downloadAttachment(current!.attachment!).catch(fail)}
            >
              <Download size={15} />
              {current.attachment.name}
            </button>
          {/if}
          {#if current.tags.length}<p class="tags">{current.tags.map((t) => '#' + t).join('  ')}</p>{/if}
          {#if current.backlinks?.length}
            <h3>Referenced in</h3>
            {#each current.backlinks as link}
              <button
                type="button"
                class="plain"
                onclick={() => {
                  const target = link.document_id ?? link.deadline_id!
                  if (onopen && deadlineId) onopen(target, link.block_id)
                  else {
                    onclose()
                    navigate('document', target, link.block_id, project_id)
                  }
                }}
              >
                <FileText size={14} />{link.title}
              </button>
            {/each}
          {/if}
          {#if current.history && current.history.length > 1}
            <label>
              Revision history
              <select value={current.evidence_id} onchange={(e) => readRevision(e.currentTarget.value)}>
                {#each current.history as row}
                  <option value={row.evidence_id}>
                    #{row.revision} · {timestamp(row.updated_at)} · {row.actor === 'assistant'
                      ? 'ChatGPT'
                      : 'You'}
                  </option>
                {/each}
              </select>
            </label>
          {/if}
          <small>
            Revision {current.revision} · {current.actor === 'assistant' ? 'ChatGPT' : 'You'} · {timestamp(
              current.updated_at
            )}
          </small>
          {#if readonly || historical}<small>This snapshot is preserved even if the note changes.</small>{/if}
        </article>
      {:else}
        {#if !note && !deadlineId && !projectId}
          <label>
            Attach to a document
            <input type="search" placeholder="Find a document…" bind:value={query} />
            {#if documents.length}
              <select bind:value={document_id} required>
                {#each documents as d}<option value={d.id}>
                    {d.title}{d.due_local ? ' · ' + d.due_local.slice(0, 10) : ''}
                  </option>{/each}
              </select>
            {:else if loaded}
              <small>
                {query ? 'No matching documents.' : 'Create a document first to start collecting research.'}
              </small>
            {/if}
          </label>
        {/if}
        <label>
          Title<input required maxlength="500" bind:value={title} placeholder="Source or note title" />
        </label>
        <label>
          Source URL<input type="url" maxlength="2000" bind:value={url} placeholder="https://…" />
        </label>
        <div class="row">
          <label>
            Author<input maxlength="2000" bind:value={author} placeholder="Name or organization" />
          </label>
          <label>Published<input maxlength="2000" bind:value={published} placeholder="Date or year" /></label>
        </div>
        <label>
          Exact quotation<textarea
            rows="3"
            bind:value={quote}
            placeholder="Paste a passage exactly as it appears…"></textarea>
        </label>
        <label>
          Page or section<input maxlength="2000" bind:value={locator} placeholder="Page 42, chapter 3…" />
        </label>
        <label>
          Personal notes<textarea
            {@attach fromAction(mentions)}
            rows="4"
            bind:value={body}
            placeholder="What does this tell you?"></textarea>
        </label>
        {#if summary}<label>AI summary<textarea rows="4" bind:value={summary}></textarea></label>{/if}
        <label>Tags<input bind:value={tags} placeholder="Separate tags with commas" /></label>
        {#if selectedFile || attachment}
          <div class="plain">
            <Paperclip size={14} />
            {selectedFile?.name ?? attachment?.name}
            <button
              class="icon"
              type="button"
              aria-label="Remove attachment"
              onclick={() => {
                selectedFile = undefined
                attachment = null
                record()
              }}
            >
              <X size={15} />
            </button>
          </div>
        {:else}
          <label class="file">
            <Paperclip size={15} /> Attach a file<input
              type="file"
              onchange={(e) => (selectedFile = e.currentTarget.files?.[0])}
            />
          </label>
        {/if}
      {/if}
    </section>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <footer>
      {#if editing}
        <button type="button" class="secondary" disabled={saving} onclick={discard}>Cancel</button>
        <button class="primary" disabled={saving || !title.trim() || (!document_id && !project_id)}>
          {saving ? 'Saving…' : 'Save note'}
        </button>
      {:else if note}
        {#if !deadlineId && (note.document_id || note.deadline_id)}
          <button
            type="button"
            class="plain"
            onclick={() => {
              const target = (note!.document_id ?? note!.deadline_id)!
              if (onopen) onopen(target)
              else {
                onclose()
                navigate('document', target, undefined, project_id)
              }
            }}
          >
            <FileText size={15} /> Open draft
          </button>
        {/if}
        {#if !historical && !readonly}
          <button
            type="button"
            class="plain"
            onclick={() => {
              onclose()
              connections('note', note!.id, project_id)
            }}
          >
            Connections
          </button>
        {/if}
        {#if !readonly && !historical}
          <button type="button" class="secondary" onclick={() => (editing = true)}>Edit note</button>
        {/if}
        {#if oncite}
          <button type="button" class="primary" onclick={() => oncite?.(current!)}>
            <Quote size={14} /> Insert citation
          </button>
        {:else}
          <button type="button" class="primary" onclick={discard}>Done</button>
        {/if}
      {/if}
    </footer>
  </form>
</dialog>

<style>
  input::placeholder,
  textarea::placeholder {
    color: var(--muted);
    opacity: 1;
  }
  dialog {
    padding: 0;
    width: min(570px, 94vw);
    max-height: 94dvh;
    margin: auto;
    color: var(--ink);
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: 16px;
    box-shadow: 0 16px 60px rgb(0 0 0 / 20%);
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  form,
  section,
  label {
    display: flex;
    flex-direction: column;
  }
  form {
    max-height: 90dvh;
  }
  header,
  footer,
  .row,
  .plain,
  .file {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  header,
  footer {
    padding: 15px 22px;
  }
  header {
    border-bottom: 1px solid var(--line);
    color: var(--accent);
  }
  header button {
    margin-left: auto;
  }
  footer {
    border-top: 1px solid var(--line);
    justify-content: flex-end;
    flex-wrap: wrap;
  }
  footer .plain {
    margin-right: auto;
  }
  section {
    padding: 20px 24px;
    overflow: auto;
    gap: 15px;
  }
  label {
    gap: 6px;
    flex: 1;
    min-width: 0;
    font-size: 12px;
    font-weight: 600;
  }
  input,
  textarea,
  select {
    font-family: inherit;
    font-weight: 400;
    font-size: 14px;
    line-height: 1.5;
    width: 100%;
    padding: 9px 11px;
    border: 1px solid var(--control-border);
    border-radius: 7px;
    background: var(--bg);
    color: var(--ink);
  }
  option {
    background: var(--surface);
    color: var(--ink);
  }
  textarea {
    resize: vertical;
  }
  .file {
    cursor: pointer;
    position: relative;
    flex-direction: row;
    color: var(--accent);
    align-self: start;
    font-size: 13px;
    padding: 7px;
  }
  .file input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .file:focus-within {
    outline: 2px solid var(--accent);
  }
  .plain {
    font-size: 13px;
    color: var(--accent);
    padding: 6px 0;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .plain :global(svg) {
    flex: none;
  }
  .plain:not(:disabled):hover {
    text-decoration: underline;
  }
  article {
    overflow-wrap: anywhere;
    line-height: 1.6;
  }
  article h2 {
    font: 600 27px/1.2 var(--serif);
    margin: 0 0 10px;
  }
  article h3 {
    font-size: 12px;
    margin: 20px 0 8px;
    color: var(--muted);
    letter-spacing: 0.04em;
  }
  article p {
    white-space: pre-wrap;
    margin: 6px 0 10px;
  }
  article .tags {
    color: var(--accent);
    font-size: 13px;
  }
  blockquote {
    margin: 15px 0;
    padding: 12px 16px;
    border-left: 3px solid var(--accent);
    background: var(--tint);
    white-space: pre-wrap;
    font: 400 17px/1.55 var(--serif);
  }
  small {
    display: block;
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
    margin-top: 12px;
  }
  .error {
    margin: 0;
    padding: 10px 20px;
    color: var(--danger);
    font-size: 13px;
  }
</style>
