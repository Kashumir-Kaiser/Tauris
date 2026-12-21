import { call } from '../api'
import { indexTranscript, timedText } from './transcript'
import { chunkSize, sourceInput, type Source, type Passage, type Input } from './files'

type Save = (pages: Passage[], done: boolean) => Promise<void>
async function indexArchive(input: Input, format: string, save: Save) {
  const worker = new Worker(new URL('./archive.worker.ts', import.meta.url), { type: 'module' })
  try {
    await new Promise<void>((resolve, reject) => {
      worker.onerror = () => reject(new Error('Failed to read the archive.'))
      worker.onmessage = async ({ data }) => {
        try {
          if (data.error) throw new Error(data.error)
          if (data.batch) {
            await save(data.batch, !!data.done)
            if (data.done) return resolve()
            worker.postMessage({})
          } else {
            const bytes = await input.get(data.start, data.end)
            worker.postMessage({ bytes }, [bytes.buffer])
          }
        } catch (e) {
          reject(e)
        }
      }
      worker.postMessage({ size: input.size, format })
    })
  } finally {
    worker.terminate()
  }
}

async function indexText(input: Input, save: Save) {
  const decoder = new TextDecoder('utf-8', { fatal: true })
  let rest = '',
    page = 0
  for (let start = 0; start < input.size; start += 256 * 1024) {
    const end = Math.min(input.size, start + 256 * 1024),
      done = end === input.size
    const text = rest + decoder.decode(await input.get(start, end), { stream: !done })
    if (text.includes('\0')) throw new Error('Choose a plain UTF-8 text file.')
    let at = 0
    const batch: Passage[] = []
    while (at < text.length && (done || text.length - at >= 16000)) {
      let next = Math.min(text.length, at + 16000)
      if (next < text.length) {
        const newline = text.lastIndexOf('\n', next - 1)
        if (newline > at + 8000) next = newline + 1
        else if (/[\uD800-\uDBFF]/.test(text[next - 1])) next--
      }
      batch.push({ page: ++page, locator: 'Section ' + page, text: text.slice(at, next) })
      at = next
    }
    rest = text.slice(at)
    if (batch.length || done) await save(batch, done)
  }
}

async function indexPdf(input: Input, save: Save) {
  const pdf = await (await import('./pdf')).openPdf(input)
  try {
    let batch: Passage[] = [],
      length = 0
    for (let page = 1; page <= pdf.count; page++) {
      const text = await pdf.text(page)
      length += text.length
      batch.push({ page, locator: 'Page ' + page, text })
      if (batch.length >= 24 || page === pdf.count || length > 192 * 1024) {
        await save(batch, page === pdf.count)
        batch = []
        length = 0
      }
    }
  } finally {
    await pdf.close()
  }
}

export async function indexSource(source: Source) {
  const { id, format } = source,
    input = sourceInput(source)
  let reset = true
  const save: Save = async (pages, done) => {
    for (const { text, locator } of pages)
      if (text.length > 65536 && new TextEncoder().encode(text).length > chunkSize / 4)
        throw new Error(locator + ' exceeds the 256 KiB text limit.')
    await call('index_source', { id, pages, reset, done })
    reset = false
  }
  try {
    switch (format) {
      case 'pdf':
        return await indexPdf(input, save)
      case 'epub':
      case 'pptx':
        return await indexArchive(input, format, save)
      case 'srt':
      case 'vtt':
      case 'transcript':
        return await indexTranscript(input, format, save)
      case 'txt':
        if (timedText(new TextDecoder().decode(await input.get(0, Math.min(input.size, 8192)))))
          return await indexTranscript(input, format, save)
        return await indexText(input, save)
      case 'md':
        return await indexText(input, save)
      case 'jpg':
      case 'png':
        return await save([{ page: 1, locator: 'Image 1', text: '' }], true)
      default:
        throw new Error('This format can only be stored as a file.')
    }
  } catch (e) {
    const error = e instanceof Error ? e.message : String(e)
    await call('index_source', { id, pages: [], error: error.slice(0, 450) || 'Could not index this file.' })
  }
}
