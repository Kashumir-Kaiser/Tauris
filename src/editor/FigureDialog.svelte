<script lang="ts">
  import { onMount } from 'svelte'
  import { X, Table2, Plus } from '../icons'
  import SheetIcon from '@lucide/svelte/icons/sheet'
  import Picture from '@lucide/svelte/icons/image'
  import Bar from '@lucide/svelte/icons/chart-column'
  import Line from '@lucide/svelte/icons/chart-line'
  import { call } from '../api'
  import { upload } from './research'
  import { validatePicture } from '../sheets/pictures'
  import type { Sheet, SheetMeta } from '../sheets/model'
  import type { Figure } from '../sheets/figure'
  import Snapshot from './Snapshot.svelte'

  let {
    deadlineId,
    onclose,
    oninsert
  }: {
    deadlineId: string
    onclose: () => void
    oninsert: (f: Figure) => void
  } = $props()

  const types = [
    { name: 'Table', kind: 'table', icon: Table2 },
    { name: 'Bar chart', kind: 'bar', icon: Bar },
    { name: 'Line chart', kind: 'line', icon: Line },
    { name: 'Image', kind: 'image', icon: Picture }
  ] as const
  let dialog: HTMLDialogElement
  let fromSheet = $state(true)
  let sheets = $state.raw<SheetMeta[]>()
  let id = $state('')
  let sheet = $state.raw<Sheet>()
  let kind = $state<Figure['kind']>('table')
  let range = $state('A1:B5')
  let cell = $state('')
  let images = $derived(Object.entries(sheet?.cells ?? {}).filter(([, c]) => !!c.image))
  let loadingError = $state('')
  let previewError = $state('')
  let preview = $state.raw<Figure>()
  let file = $state.raw<File>()
  let src = $state('')
  let caption = $state('')
  let busy = $state(false)
  let imageError = $state('')
  let saveError = $state('')
  let canInsert = $derived(fromSheet ? !!preview : !!(file && src && caption.trim()))

  onMount(() => {
    dialog.showModal()
    call<SheetMeta[]>('list_sheets')
      .then((list) => {
        sheets = list.sort(
          (a, b) => Number(b.deadline_id === deadlineId) - Number(a.deadline_id === deadlineId)
        )
        id = sheets[0]?.id ?? ''
      })
      .catch((e) => (loadingError = String(e)))
  })
  $effect(() => {
    if (!id) return
    sheet = undefined
    loadingError = ''
    let active = true
    call<Sheet>('get_sheet', { id })
      .then((result) => {
        if (!active) return
        sheet = result
        cell = Object.keys(result.cells).find((key) => !!result.cells[key].image) ?? ''
      })
      .catch((e) => {
        if (active) loadingError = String(e)
      })
    return () => {
      active = false
    }
  })
  $effect(() => {
    const current = sheet
    const type = kind
    const selection = type === 'image' ? cell : range.trim()
    preview = undefined
    previewError = ''
    saveError = ''
    if (!fromSheet || !current) return
    if (type === 'image' && !selection) {
      previewError = 'There are no images in this sheet. Choose another sheet or upload an image.'
      return
    }
    let active = true
    const timer = setTimeout(async () => {
      try {
        const { buildFigure } = await import('../sheets/figure')
        const result = await buildFigure(current, selection, type)
        if (active) preview = result
      } catch (e) {
        if (active) previewError = e instanceof Error ? e.message : String(e)
      }
    }, 140)
    return () => {
      active = false
      clearTimeout(timer)
    }
  })
  $effect(() => {
    const selected = file
    src = ''
    imageError = ''
    saveError = ''
    if (!selected) return
    let active = true
    let url = ''
    validatePicture(selected)
      .then(() => {
        if (active) {
          url = URL.createObjectURL(selected)
          src = url
        }
      })
      .catch((e) => {
        if (active) imageError = e instanceof Error ? e.message : String(e)
      })
    return () => {
      active = false
      if (url) URL.revokeObjectURL(url)
    }
  })

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!canInsert || busy) return
    busy = true
    saveError = ''
    try {
      if (fromSheet && preview && sheet) {
        oninsert(preview)
      } else if (file) {
        const image = await upload(file)
        oninsert({
          kind: 'image',
          image,
          title: caption.trim(),
          sheet_id: null,
          revision: null,
          range: null,
          data: [],
          formulas: [],
          formats: []
        })
      }
    } catch (e) {
      saveError = String(e)
    } finally {
      busy = false
    }
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="insert-figure"
  oncancel={(e) => (busy ? e.preventDefault() : onclose())}
>
  <form onsubmit={submit}>
    <header>
      <h2 id="insert-figure">Insert figure</h2>
      <button type="button" class="icon" disabled={busy} aria-label="Close" onclick={onclose}>
        <X size={17} />
      </button>
    </header>
    <fieldset disabled={busy}>
      <div class="tabs">
        <button type="button" aria-pressed={fromSheet} onclick={() => (fromSheet = true)}>
          <SheetIcon size={16} />From Sheets
        </button>
        <button type="button" aria-pressed={!fromSheet} onclick={() => (fromSheet = false)}>
          <Picture size={16} />Upload image
        </button>
      </div>
      {#if fromSheet}
        <div class="choices">
          {#each types as item}
            <button type="button" aria-pressed={kind === item.kind} onclick={() => (kind = item.kind)}>
              <item.icon size={16} />{item.name}
            </button>
          {/each}
        </div>
        {#if sheets?.length}
          <div class="inputs">
            <label>
              Sheet
              <select bind:value={id}>
                {#each sheets as item}
                  <option value={item.id}>
                    {item.title}{item.deadline_id === deadlineId ? ' · Linked' : ''}
                  </option>
                {/each}
              </select>
            </label>
            {#if kind === 'image'}
              <label>
                Image cell
                <select bind:value={cell} disabled={!images.length}>
                  {#each images as [key, c]}
                    <option value={key}>{key} · {c.image?.name}</option>
                  {/each}
                </select>
              </label>
            {:else}
              <label>
                Cell range
                <input autocomplete="off" spellcheck="false" bind:value={range} placeholder="A1:B5" />
              </label>
            {/if}
          </div>
        {/if}
        {#if loadingError || previewError}
          <p class="error" role="alert">{loadingError || previewError}</p>
        {:else if sheets?.length === 0}
          <p>Create a sheet first, or choose Upload image to add a picture from this device.</p>
        {:else if preview}
          <Snapshot figure={preview} />
          <p>The document keeps this revision until you choose Update.</p>
        {:else}
          <p>Preparing preview…</p>
        {/if}
      {:else}
        <label>
          Image file
          <input
            type="file"
            accept="image/png,image/jpeg"
            onchange={(e) => {
              file = e.currentTarget.files?.[0]
              caption = file?.name.replace(/\.(png|jpe?g)$/i, '') ?? ''
            }}
          />
        </label>
        {#if imageError}
          <p class="error" role="alert">{imageError}</p>
        {:else if src}
          <img {src} alt={caption} />
          <label>Caption<input bind:value={caption} required maxlength="500" /></label>
        {:else}
          <p>PNG or JPEG, up to 8 MB. A local copy will be saved with the document.</p>
        {/if}
      {/if}
      {#if saveError}<p class="error" role="alert">{saveError}</p>{/if}
    </fieldset>
    <footer>
      <button class="secondary" type="button" disabled={busy} onclick={onclose}>Cancel</button>
      <button class="primary" disabled={!canInsert || busy}>
        <Plus size={15} />{busy ? 'Inserting…' : 'Insert figure'}
      </button>
    </footer>
  </form>
</dialog>

<style>
  dialog {
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--line);
    border-radius: 17px;
    box-shadow: 0 16px 80px #0003;
    padding: 0;
    width: min(570px, calc(100vw - 24px));
    max-width: 100%;
    overflow: hidden;
    font:
      400 14px/1.5 Inter,
      system-ui,
      sans-serif;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  form {
    display: flex;
    flex-direction: column;
    max-height: calc(100dvh - 54px);
  }
  header,
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 15px 20px;
  }
  header {
    justify-content: space-between;
  }
  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--line);
  }
  fieldset {
    border: 0;
    min-width: 0;
    margin: 0;
    padding: 3px 20px 18px;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 15px;
  }
  fieldset > * {
    flex: none;
  }
  .tabs,
  .choices,
  .inputs {
    display: grid;
    gap: 8px;
  }
  .tabs {
    grid-template-columns: 1fr 1fr;
    background: var(--paper);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 4px;
    gap: 4px;
  }
  .choices {
    grid-template-columns: repeat(4, 1fr);
  }
  .inputs {
    grid-template-columns: minmax(0, 2fr) minmax(120px, 1fr);
  }
  fieldset button {
    padding: 8px 4px;
    font-size: 13px;
    font-weight: 550;
    border-radius: 7px;
    color: var(--muted);
  }
  .choices button {
    border: 1px solid var(--control-border);
  }
  fieldset button:hover {
    background: var(--hover);
  }
  .tabs button[aria-pressed='true'] {
    background: var(--surface);
    color: var(--ink);
    box-shadow: 0 1px 4px #0002;
  }
  .choices button[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent);
    border-color: var(--accent);
  }
  label {
    display: grid;
    gap: 5px;
    font-size: 12px;
    font-weight: 550;
    min-width: 0;
  }
  input,
  select {
    display: block;
    min-width: 0;
    width: 100%;
    border: 1px solid var(--control-border);
    border-radius: 8px;
    background: var(--surface);
    padding: 8px 10px;
    font-size: 14px;
    line-height: 1.4;
    font-weight: 400;
    height: 39px;
  }
  input[type='file'] {
    height: auto;
  }
  img {
    display: block;
    max-width: 100%;
    max-height: 260px;
    object-fit: contain;
  }
  p {
    color: var(--muted);
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  p.error {
    color: var(--danger);
  }
  @media (max-width: 470px) {
    .choices {
      grid-template-columns: repeat(2, 1fr);
    }
    .inputs {
      grid-template-columns: 1fr;
    }
    fieldset,
    header,
    footer {
      padding-inline: 14px;
    }
  }
</style>
