import { describe, expect, it } from 'vitest'
import { decodeAnchor, encodeAnchor } from './api'

describe('source locations', () => {
  it('preserves explicit offsets, paragraphs and time ranges through a route', () => {
    const item = { page: 2, paragraph: 4, start: 0, end: 29, start_ms: 0, end_ms: 500 }
    const query = encodeAnchor({ ...item, speaker: 'A. Speaker', status: 'moved' })
    expect(query).toBe('page=2&start=0&end=29&paragraph=4&start_ms=0&end_ms=500')
    expect(decodeAnchor(query)).toEqual(item)
  })
  it('understands legacy source labels', () => {
    expect(decodeAnchor('Page 12 · ¶2')).toEqual({ page: 12, paragraph: 2 })
    expect(decodeAnchor('Slide 6')?.page).toBe(6)
  })
  it('rejects unknown fields, duplicate offsets and impossible ranges', () => {
    for (const query of [
      'page=1&start=-1',
      'page=0',
      'page=2&end=1&start=3',
      'page=1&page=2',
      'page=1&action=delete'
    ])
      expect(decodeAnchor(query)).toBeUndefined()
  })
})
