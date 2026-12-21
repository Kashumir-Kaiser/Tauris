import { describe, expect, it } from 'vitest'
import { mentionQuery, splitMentions, deadlineGroups, type Entity, type Reference } from './model'
const stock = {
  id: 's',
  kind: 'ticker',
  name: 'Apple Inc.',
  symbol: 'AAPL',
  exchange: 'NASDAQ',
  token: '$NASDAQ:AAPL',
  aliases: ['Apple']
} as Entity
const macro = {
  id: 'm',
  kind: 'macro_indicator',
  name: 'Federal funds rate',
  token: '@{Federal funds rate}',
  aliases: ['FedRate']
} as Entity

describe('financial references', () => {
  it('completes symbols, qualified symbols and topics at insertion boundaries', () => {
    expect(mentionQuery('Compare $BRK.B')).toEqual({ query: '$BRK.B', start: 8 })
    expect(mentionQuery('$NASDAQ:AA')?.query).toBe('$NASDAQ:AA')
    expect(mentionQuery('Rate (@Fed')?.query).toBe('@Fed')
    expect(mentionQuery('@{Federal f')?.query).toBe('@{Federal f')
    for (const value of ['$', 'Revenue $2.90', 'hi@Apple', 'https://site/$AAPL', '$$ABC', 'and $AAPL '])
      expect(mentionQuery(value)).toBeNull()
  })
  it('renders only recognized tokens, preserving original punctuation and whitespace', () => {
    const text =
      'Stock $AAPL, $NASDAQ:AAPL. @FedRate and @{Federal funds rate} (see @Federal funds rate today).'
    const parts = splitMentions(text, [stock, macro])
    expect(parts.map((p) => p.text).join('')).toBe(text)
    expect(parts.filter((p) => p.entity).map((p) => p.entity?.id)).toEqual(['s', 's', 'm', 'm', 'm'])
  })
  it('ends an unbraced alias at sentence punctuation', () => {
    const parts = splitMentions('See @FedRate. Watch @Apple: earnings.', [stock, macro])
    expect(parts.filter((p) => p.entity).map((p) => p.text)).toEqual(['@FedRate', '@Apple'])
  })
  it('never chooses between ambiguous symbols or matches URLs, dollars or email addresses', () => {
    const other = { ...stock, id: 'o', exchange: 'ALT', token: '$ALT:AAPL' }
    const text = 'Contact joe@Apple about $AAPL. https://site/$NASDAQ:AAPL $123.50 $ALT:AAPL.'
    const parts = splitMentions(text, [stock, other])
    expect(parts.filter((p) => p.entity).map((p) => p.text)).toEqual(['$ALT:AAPL'])
  })
  it('keeps today active until midnight and orders upcoming and past deadlines', () => {
    const d = (due_local: string, status = 'open') => ({ kind: 'deadline', due_local, status }) as Reference
    const groups = deadlineGroups(
      [d('2031-01-10'), d('2031-01-08'), d('2031-01-08T08:00'), d('2031-01-09', 'completed')],
      new Date('2031-01-08T09:00')
    )
    expect(groups.map((g) => g.items.map((i) => i.due_local))).toEqual([
      ['2031-01-08', '2031-01-10'],
      ['2031-01-09', '2031-01-08T08:00']
    ])
  })
})
