import type { Input, Passage } from './files'

const stamp =
  /^(?:\[|\()?((?:\d{1,3}:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?)(?:\s*(?:-->|–|-)\s*((?:\d{1,3}:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?))?(?:\]|\))?(?=\s|$)/
export function timedText(text: string) {
  return /^WEBVTT\b/.test(text.trimStart()) || text.split('\n', 8).some((line) => stamp.test(line.trim()))
}
function time(value: string) {
  const fields = value.replace(',', '.').split(':').map(Number)
  const seconds = fields.pop()!
  const minutes = fields.pop()!
  if (seconds >= 60 || (fields.length > 0 && minutes >= 60)) throw new Error('Invalid transcript timestamp.')
  return Math.round(((fields[0] ?? 0) * 3600 + minutes * 60 + seconds) * 1000)
}
function clock(value: number) {
  const pad = (n: number) => String(Math.floor(n)).padStart(2, '0')
  return (
    pad(value / 3600000) +
    ':' +
    pad((value / 60000) % 60) +
    ':' +
    pad((value / 1000) % 60) +
    '.' +
    String(value % 1000).padStart(3, '0')
  )
}

async function* lines(input: Input) {
  const decoder = new TextDecoder('utf-8', { fatal: true })
  let rest = ''
  for (let start = 0; start < input.size; start += 65536) {
    const end = Math.min(input.size, start + 65536)
    const chunk = rest + decoder.decode(await input.get(start, end), { stream: end < input.size })
    if (chunk.includes('\0')) throw new Error('Choose a plain UTF-8 transcript.')
    const parts = chunk.split(/\r?\n/)
    rest = parts.pop()!
    if (rest.length > 262144) throw new Error('Transcript line exceeds the 256 KiB text limit.')
    yield* parts
  }
  yield rest
}

function speech(body: string, captions: boolean) {
  const voice = /^<v(?:\.[^\s>]+)?\s+([^>]{1,200})>/i.exec(body)
  if (captions)
    body = body
      .replace(/<\/?(?:c|i|b|u|lang|ruby|rt|v)(?:[ .][^>]*)?>|<\d[^>]*>/gi, '')
      .replaceAll('&lt;', '<')
      .replaceAll('&gt;', '>')
      .replaceAll('&amp;', '&')
  const named = /^([\p{L}\p{N}][\p{L}\p{N} .’'_-]{0,79}):[ \t]+/u.exec(body)
  const speaker = voice?.[1]?.trim() || named?.[1]?.trim()
  return { speaker, text: (!voice && named ? body.slice(named[0].length) : body).trim() }
}

// Emit one page per cue. Keep the original file intact and separate the
// timestamp and speaker from the text used for verbatim quotation.
export async function indexTranscript(
  input: Input,
  format: string,
  save: (batch: Passage[], done: boolean) => Promise<void>
) {
  let batch: Passage[] = []
  let n = 0,
    bytes = 0,
    start: number | undefined,
    end: number | undefined,
    body = '',
    skip = false,
    afterBlank = true
  let captions = format === 'srt' || format === 'vtt'
  function flush() {
    if (!body.trim()) {
      body = ''
      return
    }
    const { text, speaker } = speech(body.trim(), captions)
    body = ''
    if (!text) return
    if (++n > 25000) throw new Error('Split the transcript into files of at most 25,000 cues.')
    if (captions && start == null) throw new Error('A caption is missing its timestamp.')
    const locator = start == null ? 'Cue ' + n : clock(start) + (end == null ? '' : ' – ' + clock(end))
    batch.push({ page: n, locator, text, speaker, start_ms: start, end_ms: end })
    bytes += text.length
    start = end = undefined
  }
  for await (const raw of lines(input)) {
    const line = raw.trim()
    if (!line) {
      flush()
      skip = false
      afterBlank = true
    } else if (skip) continue
    else if (/^WEBVTT(?:\s|$)/.test(line) && n === 0 && !body) {
      captions = true
      skip = true
    } else if (afterBlank && captions && /^(NOTE(?:\s|$)|STYLE$|REGION$)/.test(line)) skip = true
    else {
      const match = stamp.exec(line)
      if (match) {
        if (start == null && (captions || (line.includes('-->') && /^\d+$/.test(body)))) body = '' // Optional VTT or SRT cue identifier.
        flush()
        start = time(match[1])
        end = match[2] ? time(match[2]) : undefined
        if (end != null && end <= start) throw new Error('A transcript cue ends before it starts.')
        if (line.includes('-->')) captions = true
        if (captions && end == null) throw new Error('A caption is missing its end time.')
        body = captions ? '' : line.slice(match[0].length).trim()
      } else if (afterBlank && /^\d+$/.test(line) && captions) continue
      else {
        if (line.includes('-->') && captions) throw new Error('Invalid caption timestamp.')
        if (!captions && body && /^\p{L}[\p{L}\p{N} .’'_-]{0,79}:\s/u.test(line)) flush()
        body += (body ? '\n' : '') + line
        if (body.length > 262144) throw new Error('One transcript cue exceeds 256 KiB.')
      }
      afterBlank = false
    }
    if (batch.length >= 80 || bytes > 192 * 1024) {
      await save(batch, false)
      batch = []
      bytes = 0
    }
  }
  flush()
  if (!n) throw new Error('No readable transcript cues found.')
  await save(batch, true)
}
