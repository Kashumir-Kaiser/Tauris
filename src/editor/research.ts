import type { SourceAnchor } from '../sources/files'
import { call, notify, native } from '../api'

export interface Note {
  id: string
  source_id?: string | null
  source_page?: number | null
  source_anchor?: SourceAnchor | null
  document_id?: string | null
  project_id?: string | null
  deadline_id: string | null
  title: string
  author: string
  published: string
  locator: string
  quote: string
  url: string
  body: string
  summary: string
  tags: string[]
  evidence_id: string
  revision: number
  actor: string
  created_at: string
  created_by?: string
  history?: { revision: number; updated_at: string; actor: string; evidence_id: string }[]
  updated_at: string
  attachment: { id: string; name: string } | null
  backlinks?: { document_id?: string | null; deadline_id: string | null; title: string; block_id: string }[]
}
export interface Trail {
  notes: Note[]
  citations: { block_id: string; evidence_id: string; passage: string; evidence: Note }[]
  activity: { created_at: string; action: string; actor: string }[]
}
export const timestamp = (value: string) =>
  new Date(value).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })

export const detail = (n: Note) => [n.author, n.published, n.locator].filter(Boolean).join(' · ')
export const label = (n: Note) => [n.author || n.title, n.locator].filter(Boolean).join(', ').slice(0, 80)
export const fail = (e: unknown) => notify(e instanceof Error ? e.message : String(e), true)

function encode(file: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })
}

export async function upload(file: File) {
  if (file.size > 32 * 1024 * 1024) throw new Error('Attachments must be 32 MB or smaller.')
  return call<{ id: string; name: string }>('load_file', { name: file.name, data: await encode(file) })
}

export async function download(name: string, blob: Blob) {
  // Reserve room for the timestamp added by the desktop export service.
  let safe = name.replace(/[\\/:*?"<>|]/g, '_').replace(/^\.+/, '_')
  const encoder = new TextEncoder()
  if (encoder.encode(safe).length > 230) {
    const extension = safe.match(/\.[a-z0-9]{1,12}$/i)?.[0] ?? ''
    const bytes = encoder.encode(safe)
    let end = 230 - extension.length
    while ((bytes[end] & 0xc0) === 0x80) end--
    safe = new TextDecoder().decode(bytes.subarray(0, end)) + extension
  }
  if (native) {
    const data = await encode(blob)
    const result = await call<{ path: string }>('save_file', { name: safe, data })
    notify('Saved to ' + result.path)
    return
  }
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = safe
  a.click()
  window.setTimeout(() => URL.revokeObjectURL(a.href), 30_000)
}

export async function downloadAttachment(file: NonNullable<Note['attachment']>) {
  const { data } = await call<{ data: string }>('read_file', { id: file.id })
  const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0))
  await download(file.name, new Blob([bytes], { type: 'application/octet-stream' }))
}

// The exported trail includes every distinct version used by the document,
// even when the current note belongs to a different research collection.
const quoted = (text: string) =>
  text
    .split('\n')
    .map((line) => '> ' + line)
    .join('\n')
const reference = (n: Note) => [n.title, detail(n), n.url, n.attachment?.name].filter(Boolean).join(' · ')
export function bibliography(trail: Trail) {
  const sources = new Map(trail.citations.map((c) => [c.evidence_id, c.evidence]))
  return sources.size
    ? '\n\n## References\n\n' + [...sources.values()].map((n) => '- ' + reference(n)).join('\n')
    : ''
}
export function exportTrail(title: string, trail: Trail) {
  const all = new Map(trail.notes.map((n) => [n.evidence_id, n]))
  for (const c of trail.citations) all.set(c.evidence_id, c.evidence)
  const lines = ['# Research trail — ' + title]
  for (const note of all.values()) {
    lines.push(
      '## ' + reference(note),
      'Revision ' + note.revision + ' · ' + note.actor + ' · ' + note.updated_at
    )
    if (note.quote) lines.push('**Excerpt**\n\n' + quoted(note.quote))
    if (note.body) lines.push('**Personal note**\n\n' + note.body)
    if (note.summary) lines.push('**AI summary**\n\n' + note.summary)
    if (note.tags.length) lines.push('Tags · ' + note.tags.join(', '))
    for (const c of trail.citations.filter((c) => c.evidence_id === note.evidence_id)) {
      lines.push('**Cited in passage**\n\n' + quoted(c.passage))
    }
  }
  lines.push('## Activity')
  for (const a of trail.activity)
    lines.push('- ' + [a.created_at, a.actor, a.action.replaceAll('_', ' ')].join(' · '))
  return lines.join('\n\n') + '\n'
}
