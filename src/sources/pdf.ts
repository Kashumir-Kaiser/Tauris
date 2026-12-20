import { getDocument, GlobalWorkerOptions, PDFDataRangeTransport } from 'pdfjs-dist/legacy/build/pdf.mjs'
import type { Input } from './files'

const assets = new URL('/reader/', document.baseURI).href
GlobalWorkerOptions.workerSrc = assets + 'pdf.worker.mjs'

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
          const content = await page.getTextContent()
          const parts: string[] = []
          for (const item of content.items) {
            if (!('str' in item)) continue
            parts.push(item.str)
            if (item.hasEOL) parts.push('\n')
          }
          return parts.join('').trim()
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
