import { describe, expect, it } from 'vitest'
import { moveMonth, organize, shift, toInstant, visibleDays, type SessionDetail } from './dates'

describe('calendar boundaries', () => {
  it('keeps weekdays aligned when the month crosses years', () => {
    expect(visibleDays('2026-01-01', 'Week')).toEqual([
      '2025-12-29',
      '2025-12-30',
      '2025-12-31',
      '2026-01-01',
      '2026-01-02',
      '2026-01-03',
      '2026-01-04'
    ])
    expect(visibleDays('2026-03-18', 'Month')).toHaveLength(42)
    expect(visibleDays('2021-02-28', 'Month')).toHaveLength(28)
  })

  it('clamps the selected day and includes leap days', () => {
    expect(moveMonth('2024-01-31', 1)).toEqual('2024-02-29')
    expect(moveMonth('2025-03-31', -1)).toEqual('2025-02-28')
    expect(visibleDays('2024-02-28', 'Agenda')).toHaveLength(29)
    expect(shift('2026-03-08T05:30', 1)).toEqual('2026-03-09')
    expect(shift('2026-11-01T18:45', 1)).toEqual('2026-11-02')
    expect(() => toInstant('2026-02-30T12:00')).toThrow()
  })
})

describe('work session placement', () => {
  const days = ['2026-04-06', '2026-04-07']
  function block(id: string, start: string, end: string): SessionDetail {
    return {
      id,
      title: 'Research',
      deadline_id: 'a',
      status: 'open',
      color: '#205846',
      project: 'Personal',
      start: toInstant(start),
      end: toInstant(end)
    }
  }
  it('splits overnight work, clips it to the view, and avoids duplicate midnight entries', () => {
    const byDay = organize(
      days,
      [],
      [block('a', '2026-04-06T23:00', '2026-04-07T01:00'), block('b', '2026-04-05T20:00', '2026-04-07T00:00')]
    )
    expect(byDay.get(days[0])?.map((item) => item.time)).toEqual(['00:00–24:00', '23:00–24:00'])
    expect(byDay.get(days[1])?.map((item) => item.time)).toEqual(['00:00–01:00'])
  })
  it('reuses a column when adjoining sessions touch and resets after each overlap group', () => {
    const byDay = organize(
      days,
      [],
      [
        block('a', '2026-04-06T10:00', '2026-04-06T12:00'),
        block('b', '2026-04-06T10:00', '2026-04-06T11:00'),
        block('c', '2026-04-06T11:00', '2026-04-06T12:00'),
        block('d', '2026-04-06T12:00', '2026-04-06T13:00')
      ]
    )
    expect(byDay.get(days[0])?.map((item) => [item.column, item.columns])).toEqual([
      [0, 2],
      [1, 2],
      [1, 2],
      [0, 1]
    ])
  })
})
