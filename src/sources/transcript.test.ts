import { describe, expect, it } from 'vitest'
import type { Passage } from './files'
import { indexTranscript, timedText } from './transcript'

async function parse(text: string, format = 'transcript') {
  const bytes = new TextEncoder().encode(text)
  const pages: Passage[] = []
  const batches: number[] = []
  let complete = false
  await indexTranscript(
    { size: bytes.length, get: async (a, b) => bytes.slice(a, b) },
    format,
    async (batch, done) => {
      pages.push(...batch)
      batches.push(batch.length)
      complete = done
    }
  )
  expect(complete).toBe(true)
  return { pages, batches }
}
describe('offline transcript import', () => {
  it('separates the voice, timestamp and exact words of a VTT cue', async () => {
    const text =
      '\uFEFFWEBVTT\n\nNOTE Example\nignore\n\nfirst\n01:03.005 --> 01:08.800 position:50%\n<v Ada>Revenue &amp; <i>cost</i>\nheld steady.</v>\n'
    expect(timedText(text)).toBe(true)
    const { pages } = await parse(text, 'vtt')
    expect(pages).toEqual([
      {
        page: 1,
        locator: '00:01:03.005 – 00:01:08.800',
        start_ms: 63005,
        end_ms: 68800,
        speaker: 'Ada',
        text: 'Revenue & cost\nheld steady.'
      }
    ])
  })
  it('reads repeated SRT quotations as distinct cues', async () => {
    const { pages } = await parse(
      '1\r\n00:00:01,400 --> 00:00:02,500\r\nAlex: Yes.\r\n\r\n2\r\n00:00:03,500 --> 00:00:04,000\r\nJo: Yes.',
      'srt'
    )
    expect(pages.map((p) => [p.speaker, p.start_ms, p.end_ms, p.text])).toEqual([
      ['Alex', 1400, 2500, 'Yes.'],
      ['Jo', 3500, 4000, 'Yes.']
    ])
  })
  it('keeps pasted voices and continuation lines separate without inventing timestamps', async () => {
    const { pages } = await parse(
      '[00:04] Sam: Third quarter.\nA further line.\n[1:02:03.5] Kim: Another point.\nElla: Closing remarks.'
    )
    expect(pages.map((p) => [p.speaker, p.start_ms, p.text])).toEqual([
      ['Sam', 4000, 'Third quarter.\nA further line.'],
      ['Kim', 3723500, 'Another point.'],
      ['Ella', undefined, 'Closing remarks.']
    ])
  })
  it('batches cues and decodes UTF-8 crossing input chunks', async () => {
    const { pages, batches } = await parse(('[01:00] Sam: ' + 'ä'.repeat(460) + '\n').repeat(175))
    expect(batches).toEqual([80, 80, 15])
    expect(pages.every((p) => p.text === 'ä'.repeat(460))).toBe(true)
  })
  it('rejects backwards timestamps and malformed subtitle files', async () => {
    await expect(parse('00:00:05,000 --> 00:00:04,000\nInvalid', 'srt')).rejects.toThrow(/ends before/)
    await expect(parse('hello', 'vtt')).rejects.toThrow(/timestamp/)
  })
})
