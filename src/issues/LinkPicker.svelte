<script lang="ts">
  import { call } from '../api'
  import type { Item } from '../project'
  import { ArrowLeft, Link2 } from '../icons'
  import Dialog from '../Dialog.svelte'
  import ItemPicker from '../projects/ItemPicker.svelte'
  import { position } from '../sheets/model'
  import type { Reference } from './model'

  let {
    projectId,
    title = 'Insert workspace link',
    onclose,
    onpick
  }: { projectId?: string; title?: string; onclose: () => void; onpick: (ref: Reference) => void } = $props()
  let chosen = $state.raw<Item>()
  let label = $state('')
  let address = $state('')
  let error = $state('')
  let outline = $state.raw<{ type: string; id: string; preview: string }[]>([])
  let passages = $state.raw<{ locator: string; snippet: string }[]>([])
  let query = $state('')
  function choose(item: Item) {
    error = ''
    address = item.locator ?? ''
    label = item.title
    chosen = item
    query = ''
    outline = []
    passages = []
    if (item.kind === 'document') {
      call<{ outline: typeof outline }>('read_document', { document_id: item.id, outline_only: true })
        .then((doc) => {
          if (chosen === item) outline = doc.outline.filter((row) => row.type === 'heading')
        })
        .catch((e) => {
          if (chosen === item) error = String(e)
        })
    }
  }
  $effect(() => {
    const item = chosen
    if (item?.kind !== 'source') return
    const term = query.trim()
    let current = true
    const timer = setTimeout(
      async () => {
        try {
          const result = term
            ? await call<typeof passages>('search_sources', { id: item.id, query: term, limit: 12 })
            : (
                await call<{ pages: { locator: string; text: string }[] }>('read_source', {
                  id: item.id,
                  page: 1,
                  limit: 8
                })
              ).pages.map((p) => ({ locator: p.locator, snippet: p.text.slice(0, 110) }))
          if (current) passages = result
        } catch (e) {
          if (current) error = String(e)
        }
      },
      term ? 160 : 0
    )
    return () => {
      current = false
      clearTimeout(timer)
    }
  })
  function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!chosen || !label.trim()) return
    let locator = address.trim()
    if (locator && chosen.kind === 'sheet') {
      locator = locator.toUpperCase().replaceAll('$', '')
      const parts = locator.split(':')
      try {
        if (parts.length > 2) throw new Error()
        parts.forEach((part) => position(part))
      } catch {
        error = 'Enter a cell or range such as A1:B5.'
        return
      }
    }
    const target = chosen.kind === 'document' ? outline.find((h) => h.id === locator)?.preview : locator
    const text = label.trim() === chosen.title && target ? chosen.title + ' · ' + target : label.trim()
    onpick({ kind: chosen.kind, id: chosen.id, label: text.slice(0, 500), locator: locator || undefined })
  }
</script>

<Dialog {title} close={onclose}>
  {#if chosen}
    <button class="back" onclick={() => (chosen = undefined)}>
      <ArrowLeft size={14} />Choose another item
    </button>
    <form onsubmit={submit}>
      <strong>{chosen.title}</strong>
      {#if chosen.kind === 'sheet'}
        <label>
          Cell or range (optional)<input bind:value={address} placeholder="A1:B5" spellcheck="false" />
        </label>
      {:else if chosen.kind === 'document'}
        <label>
          Heading<select bind:value={address}>
            <option value="">Whole document</option>
            {#each outline as h}<option value={h.id}>{h.preview || 'Untitled heading'}</option>{/each}
          </select>
        </label>
      {:else if chosen.kind === 'source'}
        <label>
          Find a passage<input type="search" placeholder="Search this source…" bind:value={query} />
        </label>
        {#if passages.length}
          <div class="passages">
            {#each passages as p}
              <button
                type="button"
                aria-pressed={p.locator === address}
                onclick={() => (address = p.locator)}
              >
                <strong>{p.locator}</strong><span>{p.snippet}</span>
              </button>
            {/each}
          </div>
        {/if}
        <label>Location (optional)<input bind:value={address} maxlength="200" placeholder="Page 12" /></label>
      {/if}
      <label>Link text<input bind:value={label} maxlength="500" required /></label>
      {#if error}<p role="alert">{error}</p>{/if}
      <footer>
        <button type="button" class="secondary" onclick={onclose}>Cancel</button>
        <button class="primary" disabled={!label.trim()}><Link2 size={15} />Add link</button>
      </footer>
    </form>
  {:else}
    <ItemPicker
      project_id={projectId || undefined}
      onpick={choose}
      placeholder="Search documents, sheets and sources…"
      autofocus
    />
  {/if}
</Dialog>

<style>
  form {
    display: grid;
    gap: 12px;
    margin-top: 12px;
    font-size: 14px;
    overflow-wrap: anywhere;
    grid-template-columns: minmax(0, 1fr);
  }
  .back {
    color: var(--accent);
    font-size: 13px;
  }
  label {
    display: grid;
    gap: 6px;
    min-width: 0;
    font-size: 13px;
    font-weight: 550;
  }
  input,
  select {
    min-width: 0;
    max-width: 100%;
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: 8px;
    padding: 9px;
    font-size: 14px;
    font-weight: 400;
    accent-color: var(--accent);
  }
  .passages {
    max-height: 170px;
    overflow: auto;
    display: grid;
    gap: 6px;
  }
  .passages button {
    display: grid;
    justify-content: start;
    text-align: left;
    padding: 8px;
    gap: 4px;
    background: var(--paper);
    border-radius: 8px;
    font-size: 12px;
  }
  .passages button:hover,
  .passages button[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent);
  }
  .passages button[aria-pressed='true'] {
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .passages span {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  p {
    font-size: 13px;
    color: var(--danger);
  }
</style>
