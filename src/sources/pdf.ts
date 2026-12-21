import {
  TextLayer,
  getDocument,
  GlobalWorkerOptions,
  PDFDataRangeTransport
} from 'pdfjs-dist/legacy/build/pdf.mjs'
import type { Input } from './files'

const assets = new URL('/reader/', document.baseURI).href
GlobalWorkerOptions.workerSrc = assets + 'pdf.worker.mjs'

type Content = Parameters<typeof textItems>[0]
function textItems(content: { items: ({ str: string; hasEOL: boolean } | { type: string })[] }) {
  const offsets: number[] = []
  let raw = ''
  for (const item of content.items) {
    if (!('str' in item)) continue
    offsets.push(raw.length)
    raw += item.str + (item.hasEOL ? '\n' : '')
  }
  const left = raw.length - raw.trimStart().length
  return { text: raw.trim(), offsets: offsets.map((start) => start - left) }
}

export type PdfLayer = {
  node: HTMLDivElement
  text: string
  highlight: (start?: number, end?: number) => void
  selection: (range: Range) => { start: number; end: number } | undefined
}

// The text layer and index share one string builder. DOM selections may
// synthesize spaces or lose line breaks, so derive quotes by slicing the
// canonical indexed page at the selected PDF.js item positions.
function layerFor(layer: TextLayer, node: HTMLDivElement, content: Content): PdfLayer {
  const { text, offsets } = textItems(content)
  const runs = layer.textDivs
  for (const [i, run] of runs.entries()) run.dataset.offset = String(offsets[i])
  function position(child: Node, offset: number) {
    if (!node.contains(child)) return
    if (child === node) {
      const next = node.children.item(offset) as HTMLElement | null
      if (!next) return text.length
      const target = next.tagName === 'BR' ? (next.nextElementSibling as HTMLElement | null) : next
      return target ? Number(target.dataset.offset) : text.length
    }
    const el = child instanceof HTMLElement ? child : child.parentElement
    const run = el?.closest<HTMLElement>('[data-offset]')
    if (!run) return
    const range = document.createRange()
    range.selectNodeContents(run)
    range.setEnd(child, offset)
    return Number(run.dataset.offset) + range.toString().length
  }
  const marked = new Set<HTMLElement>()
  return {
    node,
    text,
    selection(range) {
      const a = position(range.startContainer, range.startOffset)
      const b = position(range.endContainer, range.endOffset)
      if (a === undefined || b === undefined) return
      const from = Math.max(a, 0)
      const raw = text.slice(from, Math.min(b, text.length))
      const quote = raw.trim()
      if (!quote) return
      const start = from + raw.length - raw.trimStart().length
      return { start, end: start + quote.length }
    },
    highlight(start, end) {
      for (const run of marked) run.textContent = run.textContent
      marked.clear()
      if (start == null || end == null || start < 0 || end > text.length || end <= start) return
      for (const [i, run] of runs.entries()) {
        const left = offsets[i]
        if (left >= end) break
        const raw = run.textContent ?? ''
        if (left + raw.length <= start || !raw) continue
        const mark = document.createElement('mark')
        mark.textContent = raw.slice(Math.max(0, start - left), end - left)
        run.replaceChildren(raw.slice(0, Math.max(0, start - left)), mark, raw.slice(end - left))
        marked.add(run)
      }
    }
  }
}

export async function openPdf(input: Input) {
  const chunk = 512 * 1024
  const initial = await input.get(0, Math.min(chunk, input.size))
  const range = new PDFDataRangeTransport(input.size, initial, true)
  let closed = false
  range.requestDataRange = (start, end) => {
    void input
      .get(start, end)
      .then((bytes) => {
        if (!closed) range.onDataRange(start, bytes)
      })
      .catch(() => {
        if (!closed) void task.destroy()
      })
  }
  const task = getDocument({
    range,
    rangeChunkSize: chunk,
    disableAutoFetch: true,
    disableStream: true,
    cMapUrl: assets + 'cmaps/',
    standardFontDataUrl: assets + 'standard_fonts/',
    wasmUrl: assets + 'wasm/',
    iccUrl: assets + 'iccs/',
    maxImageSize: 48_000_000,
    canvasMaxAreaInBytes: 32 * 1024 * 1024,
    enableXfa: false,
    disableWorkerRendering: true
  })
  async function close() {
    closed = true
    await task.destroy()
  }
  try {
    const doc = await task.promise
    if (doc.numPages > 25000) throw new Error('Indexing supports books up to 25,000 pages.')
    return {
      count: doc.numPages,
      close,
      async text(n: number) {
        const page = await doc.getPage(n)
        try {
          return textItems(await page.getTextContent()).text
        } finally {
          page.cleanup()
        }
      },
      async selectable(n: number, size: number) {
        const canvas = await this.render(n, size)
        const page = await doc.getPage(n)
        try {
          const content = await page.getTextContent()
          if (!content.items.length) return { canvas }
          const { width, height } = page.getViewport({ scale: 1 })
          const viewport = page.getViewport({ scale: size / Math.max(width, height) })
          const node = document.createElement('div')
          node.className = 'textLayer'
          const layer = new TextLayer({ textContentSource: content, viewport, container: node })
          node.style.width = (viewport.rotation % 180 === 0 ? viewport.width : viewport.height) + 'px'
          node.style.height = (viewport.rotation % 180 === 0 ? viewport.height : viewport.width) + 'px'
          node.style.setProperty('--total-scale-factor', String(viewport.scale * viewport.userUnit))
          await layer.render()
          return { canvas, layer: layerFor(layer, node, content) }
        } catch {
          // A malformed text stream must not hide an otherwise readable scan.
          return { canvas }
        } finally {
          page.cleanup()
        }
      },
      async render(n: number, size: number) {
        const page = await doc.getPage(n)
        try {
          const { width, height } = page.getViewport({ scale: 1 })
          const viewport = page.getViewport({ scale: size / Math.max(width, height) })
          const canvas = document.createElement('canvas')
          canvas.width = Math.max(1, Math.floor(viewport.width))
          canvas.height = Math.max(1, Math.floor(viewport.height))
          await page.render({ canvas, viewport }).promise
          return canvas
        } finally {
          page.cleanup()
        }
      }
    }
  } catch (e) {
    await close()
    throw e
  }
}
