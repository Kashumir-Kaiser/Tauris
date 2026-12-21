import { describe, it, expect } from 'vitest'
import { anchorRange, clipFor, highlighted } from './notebook'
import type { Note } from '../editor/research'
import type { Passage } from './files'

const passage: Passage = {
  page: 4,
  text: '📈 Stocks rose.\nStocks rose.',
  locator: 'Section 4',
  paragraphs: [
    { number: 1, start: 0, end: 15 },
    { number: 2, start: 16, end: 28 }
  ]
}
const note = (start: number, end: number) =>
  ({ quote: passage.text.slice(start, end), source_anchor: { page: 4, start, end } }) as Note

describe('research passages', () => {
  it('retains typed cue metadata and exact UTF-16 boundaries even for repeated text', () => {
    const clip = clipFor({ ...passage, speaker: 'CFO', start_ms: 6000 }, 15, 28)
    expect(clip.quote).toBe('Stocks rose.')
    expect(clip.anchor).toMatchObject({
      speaker: 'CFO',
      start_ms: 6000,
      page: 4,
      paragraph: 2,
      start: 16,
      end: 28
    })
    expect(anchorRange(passage, { page: 4, paragraph: 2 })).toEqual({ start: 16, end: 28 })
  })
  it('displays overlapping highlights once without changing the selection text', () => {
    const spans = highlighted(passage, [note(3, 12), note(9, 15)], { page: 4, start: 8, end: 13 })
    expect(spans.map((s) => s.text).join('')).toEqual(passage.text)
    expect(
      spans
        .filter((s) => s.note)
        .map((s) => s.text)
        .join('')
    ).toBe('Stocks rose.')
    expect(
      spans
        .filter((s) => s.active)
        .map((s) => s.text)
        .join('')
    ).toBe(passage.text.slice(8, 13))
  })
  it('never highlights unrelated, ambiguous or stale words', () => {
    expect(anchorRange(passage, { page: 4, start: 3, end: 9 }, 'Shares')).toBeUndefined()
    expect(anchorRange(passage, { page: 4, start: 3, end: 9, status: 'ambiguous' })).toBeUndefined()
    expect(anchorRange(passage, { page: 3, start: 3, end: 9 })).toBeUndefined()
  })
})
