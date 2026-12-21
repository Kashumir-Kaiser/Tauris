import { call, native, notify } from '../api'
export type { SourceAnchor } from '../api'
import { download } from '../editor/research'

export type Source = {
  id: string
  title: string
  name: string
  format:
    'pdf' | 'pptx' | 'epub' | 'txt' | 'md' | 'png' | 'jpg' | 'srt' | 'vtt' | 'transcript' | 'url' | 'file'
  size: number
  attachment_id: string | null
  url: string | null
  status: 'pending' | 'ready' | 'failed' | 'unindexed'
  error: string
  page_count: number
  updated_at: string
}
export type Cue = { start_ms?: number; end_ms?: number; speaker?: string }
export type Passage = Cue & {
  page: number
  locator: string
  text: string
  paragraphs?: { number: number; start: number; end: number }[]
}
export type SourcePage = Source & { pages: Passage[] }
export type Match = Cue & { id: string; title: string; page: number; locator: string; snippet: string }
export type Input = { size: number; get: (start: number, end: number) => Promise<Uint8Array<ArrayBuffer>> }
export const chunkSize = 1024 * 1024

export function base64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.onerror = () => reject(new Error('This file could not be read.'))
    reader.readAsDataURL(blob)
  })
}

export async function uploadSource(
  file: File,
  project_id: string,
  progress: (percent: number) => void,
  title?: string
) {
  if (!file.size || file.size > 256 * chunkSize) throw new Error('Choose a nonempty file up to 256 MiB.')
  const { upload_id } = await call<{ upload_id: string }>('begin_source_upload', {
    name: file.name,
    size: file.size
  })
  try {
    let offset = 0
    while (offset < file.size) {
      const part = file.slice(offset, offset + chunkSize)
      const next = await call<{ offset: number }>('append_source_chunk', {
        upload_id,
        offset,
        data: await base64(part)
      })
      if (next.offset !== offset + part.size) throw new Error('The upload was interrupted. Please try again.')
      offset = next.offset
      progress(Math.floor((100 * offset) / file.size))
    }
    return await call<Source>('finish_source_upload', { upload_id, project_id, title })
  } catch (e) {
    await call('cancel_source_upload', { upload_id }).catch(() => {})
    throw e
  }
}

// Read only the requested region. The bridge also limits each call to 1 MiB.
export function sourceInput({ id, size }: Pick<Source, 'id' | 'size'>): Input {
  return {
    size,
    async get(start, end) {
      if (start < 0 || end < start || end > size) throw new Error('Invalid file range.')
      const bytes = new Uint8Array(end - start)
      let offset = start
      while (offset < end) {
        const length = Math.min(chunkSize, end - offset)
        const response = await call<{ data: string; offset: number }>('read_source_chunk', {
          id,
          offset,
          length
        })
        const data = atob(response.data)
        if (!data.length || data.length > length || response.offset !== offset + data.length)
          throw new Error('Incomplete local file.')
        for (let i = 0; i < data.length; i++) bytes[offset - start + i] = data.charCodeAt(i)
        offset = response.offset
      }
      return bytes
    }
  }
}

export async function exportSource(source: Source) {
  if (native) {
    const { path } = await call<{ path: string }>('export_source', { id: source.id })
    notify('Saved to ' + path)
    return
  }
  const file = sourceInput(source),
    parts: Blob[] = []
  for (let i = 0; i < source.size; i += chunkSize)
    parts.push(new Blob([await file.get(i, Math.min(i + chunkSize, file.size))]))
  await download(source.name, new Blob(parts, { type: 'application/octet-stream' }))
}

export const labelFor = (format: Source['format']) =>
  ({
    pdf: 'Page',
    pptx: 'Slide',
    epub: 'Chapter',
    png: 'Image',
    jpg: 'Image',
    txt: 'Section',
    md: 'Section',
    srt: 'Cue',
    vtt: 'Cue',
    transcript: 'Cue',
    url: 'Link',
    file: 'File'
  })[format]
export function pageFor(locator?: string) {
  const match = locator
    ?.trim()
    .match(/^(?:(?:page|p\.|slide|section|chapter|image|cue)\s+|page=)?(\d+)(?=\s|&|$)/i)
  return match ? Math.min(25000, Math.max(1, Number(match[1]))) : 1
}

// Use the normal chunked upload path so pasted material keeps the same
// immutable original, deduplication and offline indexing as a local file.
export async function uploadTranscript(text: string, title: string, projectId: string): Promise<Source> {
  if (!text.trim()) throw new Error('Paste a transcript first.')
  const name = title.trim() || 'Transcript'
  const file = new File([text], 'Transcript.transcript', { type: 'text/plain' })
  const saved = await uploadSource(file, projectId, () => {}, name)
  const { triggerSources } = await import('./tasks')
  triggerSources()
  return saved
}
