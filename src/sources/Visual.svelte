<script lang="ts">
  import { untrack } from 'svelte'
  import { ChevronLeft, ChevronRight, Maximize2, Minimize2 } from '../icons'
  import ScanText from '@lucide/svelte/icons/scan-text'
  import { sourceInput, type Source } from './files'
  import { picture, raster, recognize } from './media'
  import { call, notify } from '../api'

  let {
    source,
    page,
    locator,
    text,
    refresh
  }: { source: Source; page: number; locator: string; text: string; refresh: () => void } = $props()
  type Viewer = {
    show: (
      page: number,
      image: number,
      size: number
    ) => Promise<{ canvas?: HTMLCanvasElement; count: number }>
    close?: () => Promise<void>
  }
  let viewer = $state.raw<Viewer>(),
    frame: HTMLDivElement,
    current = $state.raw<HTMLCanvasElement>()
  let image = $state(1),
    count = $state(0),
    busy = $state(''),
    error = $state(''),
    large = $state(false)
  const id = $derived(source.id)
  const format = $derived(source.format)
  const size = $derived(source.size)
  const label = $derived(format === 'pptx' ? 'Embedded picture ' + image : locator)

  $effect(() => {
    const input = sourceInput({ id, size })
    let closed = false,
      opened: Viewer | undefined
    viewer = undefined
    error = ''
    const type = format
    const src = untrack(() => source)
    async function load(): Promise<Viewer> {
      if (type === 'pdf') {
        const pdf = await (await import('./pdf')).openPdf(input)
        return {
          close: pdf.close,
          show: async (n, i, size) => ({ canvas: await pdf.render(n, size), count: 1 })
        }
      }
      if (type === 'pptx') {
        const deck = await (await import('./archive')).deck(input)
        return {
          show: async (n, i, size) => {
            const slide = await deck.slide(n)
            return {
              count: slide.count,
              canvas: slide.count ? await raster(await slide.image(i), size) : undefined
            }
          }
        }
      }
      return { show: async (n, i, size) => ({ canvas: await picture(src, n, i, size), count: 1 }) }
    }
    void load()
      .then((result) => {
        opened = result
        if (closed) void result.close?.()
        else viewer = result
      })
      .catch((e) => {
        if (!closed) error = String(e)
      })
    return () => {
      closed = true
      void opened?.close?.()
    }
  })
  $effect(() => {
    void page
    image = 1
    large = false
  })
  $effect(() => {
    const n = page,
      index = image,
      reader = viewer
    if (!reader) return
    let stale = false
    frame.replaceChildren()
    current = undefined
    count = 0
    error = ''
    void reader
      .show(n, index, 1800)
      .then((out) => {
        if (stale) return
        count = out.count
        if (!out.canvas) return
        frame.replaceChildren(out.canvas)
        current = out.canvas
      })
      .catch((e) => {
        if (!stale) error = String(e)
      })
    return () => {
      stale = true
    }
  })

  async function ocr() {
    if (!viewer || !current || busy || !locator) return
    error = ''
    busy = 'Preparing image…'
    const n = page,
      index = image,
      previous = text,
      target = { id, page, locator }
    const tag = '[English OCR' + (format === 'pptx' ? ' · Picture ' + index : '') + ']'
    try {
      const input = format === 'pdf' ? (await viewer.show(n, index, 2600)).canvas : current
      if (!input) throw new Error('Picture not found.')
      const words = await recognize(input, (status) => (busy = status))
      const extracted = (previous + '\n\n' + tag + '\n' + words).trim()
      await call('index_source', {
        id: target.id,
        pages: [{ ...target, text: extracted, previous_text: previous }],
        done: true
      })
      refresh()
      notify('OCR added to ' + target.locator + '. Check the text before quoting it.')
    } catch (e) {
      error = String(e)
    } finally {
      busy = ''
    }
  }
</script>

{#if error}<p role="alert" class="error">{error}</p>{/if}
<div class={['visual', { large, empty: !current }]}>
  <div role="img" aria-label={label} class="frame" bind:this={frame}></div>
</div>
{#if current}
  <div class="tools">
    {#if format === 'pptx'}
      <button
        class="icon"
        aria-label="Previous picture"
        disabled={image === 1 || !!busy}
        onclick={() => image--}
      >
        <ChevronLeft size={16} />
      </button>
      Picture {image} of {count}
      <button
        class="icon"
        aria-label="Next picture"
        disabled={image === count || !!busy}
        onclick={() => image++}
      >
        <ChevronRight size={16} />
      </button>
    {/if}
    <button
      class="icon"
      aria-label={large ? 'Fit preview' : 'Enlarge preview'}
      onclick={() => (large = !large)}
    >
      {#if large}<Minimize2 size={16} />{:else}<Maximize2 size={16} />{/if}
    </button>
    <span class="spacer"></span>
    {#if source.status === 'ready' && locator && !text.includes('[English OCR' + (format === 'pptx' ? ' · Picture ' + image : '') + ']')}
      <button class="secondary" disabled={!!busy} onclick={ocr} title="Extract English text on this device">
        <ScanText size={15} />{busy || 'Run English OCR'}
      </button>
    {/if}
  </div>
{:else if !error && !viewer}<p class="muted" role="status">Preparing preview…</p>{/if}

<style>
  .visual {
    background: var(--paper);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: auto;
    max-height: 63dvh;
  }
  .visual.empty {
    display: none;
  }
  .frame {
    width: 100%;
  }
  .frame :global(canvas) {
    display: block;
    max-height: 60dvh;
    max-width: 100%;
    margin: 6px auto;
    box-shadow: 0 1px 10px #0d312818;
  }
  .large .frame :global(canvas) {
    max-height: none;
    max-width: none;
    width: 1200px;
    margin: 0;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-wrap: wrap;
    font-size: 12px;
    color: var(--muted);
    margin-top: 5px;
  }
  .tools .secondary {
    font-size: 12px;
    padding: 5px 8px;
    min-height: 30px;
  }
  .error {
    margin-bottom: 10px;
    overflow-wrap: anywhere;
  }
</style>
