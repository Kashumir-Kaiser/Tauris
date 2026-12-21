<script lang="ts">
  import { untrack } from 'svelte'
  import { ChevronLeft, ChevronRight, Maximize2, Minimize2 } from '../icons'
  import ScanText from '@lucide/svelte/icons/scan-text'
  import type { PdfLayer } from './pdf'
  import { sourceInput, type SourcePage, type SourceAnchor } from './files'
  import { picture, raster, recognize } from './media'
  import { call, notify } from '../api'

  let {
    source,
    page,
    locator,
    text,
    refresh,
    anchor,
    onselectquote
  }: {
    anchor?: SourceAnchor
    onselectquote?: (quote: string, anchor: SourceAnchor) => void
    source: SourcePage
    page: number
    locator: string
    text: string
    refresh: () => void
  } = $props()
  type Viewer = {
    show: (
      page: number,
      image: number,
      size: number
    ) => Promise<{ canvas?: HTMLCanvasElement; layer?: PdfLayer; count: number }>
    close?: () => Promise<void>
  }
  let viewer = $state.raw<Viewer>(),
    frame: HTMLDivElement,
    current = $state.raw<HTMLCanvasElement>()
  let layer = $state.raw<PdfLayer>()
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
          show: async (n, i, size) =>
            size === 1800
              ? { ...(await pdf.selectable(n, size)), count: 1 }
              : { canvas: await pdf.render(n, size), count: 1 }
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
    layer = undefined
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
        if (out.layer) {
          const wrapper = document.createElement('div')
          wrapper.className = 'pdf-page'
          wrapper.append(out.canvas, out.layer.node)
          frame.replaceChildren(wrapper)
          layer = out.layer
        } else frame.replaceChildren(out.canvas)
        current = out.canvas
      })
      .catch((e) => {
        if (!stale) error = String(e)
      })
    return () => {
      stale = true
    }
  })

  $effect(() => {
    const shown = layer,
      canvas = current
    if (!shown || !canvas) return
    const observer = new ResizeObserver(() => {
      const zoom = canvas.getBoundingClientRect().width / canvas.width
      shown.node.style.setProperty('--zoom', String(zoom))
    })
    observer.observe(canvas)
    return () => observer.disconnect()
  })
  $effect(() => {
    const target = anchor?.page === page ? anchor : undefined
    const paragraph = target?.paragraph
      ? source.pages[0]?.paragraphs?.find((row) => row.number === target.paragraph)
      : undefined
    if (layer && text.startsWith(layer.text))
      layer.highlight(target?.start ?? paragraph?.start, target?.end ?? paragraph?.end)
  })
  function selectPdf() {
    const selected = window.getSelection()
    if (!layer || !text.startsWith(layer.text) || !selected || selected.isCollapsed || !selected.rangeCount)
      return
    const span = layer.selection(selected.getRangeAt(0))
    if (span) {
      const paragraph = source.pages[0]?.paragraphs?.find(
        (row) => row.start <= span.start && span.start < row.end
      )?.number
      onselectquote?.(text.slice(span.start, span.end), { page, ...span, paragraph })
    }
  }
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

<svelte:document onselectionchange={selectPdf} />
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
  .frame :global(.pdf-page) {
    position: relative;
    width: fit-content;
    max-width: 100%;
    margin: 6px auto;
    overflow: clip;
  }
  .large .frame :global(.pdf-page) {
    max-width: none;
    margin: 0;
  }
  .frame :global(.pdf-page canvas) {
    margin: 0;
  }
  .frame :global(.textLayer) {
    position: absolute;
    inset: 0;
    overflow: clip;
    transform-origin: 0 0;
    transform: scale(var(--zoom, 1));
    line-height: 1;
    letter-spacing: normal;
    word-spacing: normal;
    text-size-adjust: none;
    forced-color-adjust: none;
    --text-scale-factor: calc(var(--total-scale-factor) * var(--min-font-size));
    --min-font-size-inv: calc(1 / var(--min-font-size));
  }
  .frame :global(.textLayer span),
  .frame :global(.textLayer br) {
    color: transparent;
    position: absolute;
    transform-origin: 0 0;
    white-space: pre;
    cursor: text;
    user-select: text;
    font-size: calc(var(--text-scale-factor) * var(--font-height));
    transform: rotate(var(--rotate, 0deg)) scaleX(var(--scale-x, 1)) scale(var(--min-font-size-inv));
  }
  .frame :global(.textLayer mark) {
    color: transparent;
    background: #facd4266;
    user-select: text;
  }
  .frame :global(.textLayer ::selection) {
    background: #2486da55;
    color: transparent;
  }
  .frame :global(.textLayer[data-main-rotation='90']) {
    transform: scale(var(--zoom, 1)) rotate(90deg) translateY(-100%);
  }
  .frame :global(.textLayer[data-main-rotation='180']) {
    transform: scale(var(--zoom, 1)) rotate(180deg) translate(-100%, -100%);
  }
  .frame :global(.textLayer[data-main-rotation='270']) {
    transform: scale(var(--zoom, 1)) rotate(270deg) translateX(-100%);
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
