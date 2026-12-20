<script lang="ts">
  import { onDestroy } from 'svelte'
  import { call, type Deadline } from '../api'
  import Dialog from '../Dialog.svelte'
  import { ArrowLeft, ArrowRight, FileText, Search, Trash2 } from '../icons'
  import Upload from '@lucide/svelte/icons/upload'
  import { upload } from '../editor/research'
  import Thumbnail from './Thumbnail.svelte'
  import { type PictureRef, validatePicture } from './pictures'

  let {
    active,
    image,
    close,
    onchange,
    onsend
  }: {
    active: string
    image?: PictureRef
    close: () => void
    onchange: (image?: PictureRef) => void
    onsend: () => void
  } = $props()

  let file = $state<HTMLInputElement>()
  let uploading = $state(false),
    loading = $state(false),
    issue = $state('')
  let browse = $state(false),
    query = $state(''),
    selected = $state<Deadline>()
  let drafts = $state.raw<Deadline[]>([]),
    pictures = $state.raw<PictureRef[]>([])
  const pageSize = 6
  let page = $state(0)
  let alive = true
  onDestroy(() => {
    alive = false
  })

  async function chooseFile() {
    if (!file) return
    const selectedFile = file.files?.[0]
    file.value = ''
    if (!selectedFile || uploading) return
    uploading = true
    issue = ''
    try {
      await validatePicture(selectedFile)
      if (!alive) return
      const saved = await upload(selectedFile)
      if (alive) onchange(saved)
    } catch (e) {
      issue = e instanceof Error ? e.message : String(e)
    } finally {
      uploading = false
    }
  }

  type Draft = { content: { content?: { type: string; attrs?: { image?: PictureRef } }[] } }
  $effect(() => {
    if (!browse) return
    const term = query.trim(),
      deadline = selected
    let current = true
    loading = true
    page = 0
    issue = ''
    const task = window.setTimeout(
      async () => {
        try {
          if (deadline) {
            const { content } = await call<Draft>('read_document', { deadline_id: deadline.id })
            const found = new Map<string, PictureRef>()
            for (const node of content.content ?? []) {
              const ref = node.attrs?.image
              if (node.type === 'figure' && ref?.id && ref.name) found.set(ref.id, ref)
            }
            if (current) pictures = Array.from(found.values())
          } else {
            const list = await call<Deadline[]>('list_deadlines', {
              status: 'all',
              sort: 'recent',
              query: term,
              limit: 40
            })
            if (current) drafts = list
          }
        } catch (e) {
          if (current) issue = e instanceof Error ? e.message : String(e)
        } finally {
          if (current) loading = false
        }
      },
      term && !deadline ? 120 : 0
    )
    return () => {
      current = false
      clearTimeout(task)
    }
  })
</script>

<Dialog title="Picture" {close}>
  <div class="target">
    <span class="badge">{active}</span>
    {#if image}
      <strong class="clip">{image.name}</strong>
    {:else}
      Insert a picture in this cell
    {/if}
  </div>
  {#if image}
    <div class="preview"><Thumbnail {image} /></div>
    <div class="actions">
      <button class="secondary remove" type="button" disabled={uploading} onclick={() => onchange()}>
        <Trash2 size={15} />Remove
      </button>
      <button class="primary" type="button" disabled={uploading} onclick={onsend}>
        <FileText size={15} />Send to document
      </button>
    </div>
  {/if}
  {#if browse}
    <div class="header">
      <button
        class="icon"
        type="button"
        aria-label={selected ? 'Back to documents' : 'Back to picture options'}
        onclick={() => {
          if (selected) selected = undefined
          else browse = false
          issue = ''
        }}
      >
        <ArrowLeft size={16} />
      </button>
      <strong class="clip">{selected?.title ?? 'From document'}</strong>
    </div>
    {#if !selected}
      <label class="search">
        <Search size={15} /><input
          type="search"
          placeholder="Search documents"
          aria-label="Search documents"
          bind:value={query}
        />
      </label>
    {/if}
    <div class="results">
      {#if loading}
        <p class="muted" role="status">Loading…</p>
      {:else if !issue}
        {#if selected}
          {#each pictures.slice(page, page + pageSize) as ref (ref.id)}
            <button class="item" type="button" disabled={image?.id === ref.id} onclick={() => onchange(ref)}>
              <span class="thumb"><Thumbnail image={ref} /></span>
              <span class="clip">{ref.name}</span>
              <span class="choose">{image?.id === ref.id ? 'Current' : image ? 'Replace' : 'Insert'}</span>
            </button>
          {:else}
            <p class="muted">This document has no pictures.</p>
          {/each}
        {:else}
          {#each drafts as draft (draft.id)}
            <button class="item" type="button" onclick={() => (selected = draft)}>
              <FileText size={16} /><span class="clip">{draft.title}</span><ArrowRight size={15} />
            </button>
          {:else}
            <p class="muted">{query.trim() ? 'No matching documents.' : 'No documents yet.'}</p>
          {/each}
        {/if}
      {/if}
    </div>
    {#if !loading && !issue && selected && pictures.length > pageSize}
      <div class="pages">
        <button
          class="icon"
          aria-label="Previous pictures"
          disabled={page === 0}
          onclick={() => (page -= pageSize)}
        >
          <ArrowLeft size={15} />
        </button>
        {page + 1}–{Math.min(page + pageSize, pictures.length)} of {pictures.length}
        <button
          class="icon"
          aria-label="Next pictures"
          disabled={page + pageSize >= pictures.length}
          onclick={() => (page += pageSize)}
        >
          <ArrowRight size={15} />
        </button>
      </div>
    {/if}
  {:else}
    <input hidden type="file" accept="image/png,image/jpeg" bind:this={file} onchange={chooseFile} />
    <button type="button" class="option" disabled={uploading} onclick={() => file?.click()}>
      <Upload size={18} />
      <span>
        {uploading ? 'Adding picture…' : image ? 'Replace picture' : 'Upload picture'}<small>
          PNG or JPEG · Up to 8 MB
        </small>
      </span>
    </button>
    <button type="button" class="option" disabled={uploading} onclick={() => (browse = true)}>
      <FileText size={18} /><span>From document<small>Reuse a picture from a saved draft</small></span>
      <ArrowRight size={16} />
    </button>
  {/if}
  {#if issue}<p role="alert">{issue}</p>{/if}
</Dialog>

<style>
  .target,
  .header,
  .actions,
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .target {
    color: var(--muted);
    font-size: 13px;
    margin-bottom: 12px;
  }
  .badge {
    color: var(--accent);
    background: var(--tint);
    padding: 3px 8px;
    border-radius: 6px;
    font-weight: 600;
  }
  .preview,
  .thumb {
    background: var(--paper);
    border-radius: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .preview {
    height: min(180px, 24dvh);
    padding: 8px;
  }
  .thumb {
    height: 46px;
    width: 60px;
    flex: none;
    padding: 3px;
  }
  .actions {
    justify-content: space-between;
    flex-wrap: wrap;
    margin: 12px 0 20px;
  }
  .remove,
  [role='alert'] {
    color: var(--danger);
  }
  .option,
  .item {
    display: flex;
    gap: 12px;
    width: 100%;
    justify-content: start;
    text-align: left;
    padding: 12px 14px;
    border-radius: 10px;
  }
  .option {
    border: 1px solid var(--line);
    margin-top: 8px;
    font-weight: 550;
    color: var(--accent);
  }
  .option small {
    display: block;
    color: var(--muted);
    font-weight: 400;
    font-size: 12px;
  }
  .option span,
  .item .clip {
    flex: 1;
  }
  .option:enabled:hover,
  .item:enabled:hover {
    background: var(--hover);
  }
  .search {
    padding: 7px 10px;
    border: 1px solid var(--control-border);
    border-radius: 8px;
    margin-top: 10px;
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: none;
    outline: none;
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
  }
  .results {
    max-height: min(34dvh, 260px);
    overflow: auto;
    margin-top: 8px;
    padding: 4px;
  }
  .item {
    font-size: 13px;
    padding: 9px 6px;
  }
  .choose {
    font-size: 12px;
    color: var(--accent);
    font-weight: 600;
  }
  .pages {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 12px;
    color: var(--muted);
    font-size: 12px;
  }
  p {
    font-size: 13px;
    margin-top: 8px;
  }
</style>
