import { test, expect } from 'vitest'
import { unzipSync, strFromU8 } from 'fflate'
import type { JSONContent } from '@tiptap/core'
import { csv, documentBlob, exportBlocks, standalone } from './exports'
import type { Note, Trail } from './research'

const title = 'Growth & trade — Ελλάδα'
const evidence = {
  title: 'Annual Report',
  author: 'Central Bank',
  url: 'https://example.org/report',
  locator: 'p. 15',
  body: 'Private research'
} as Note
const citation = { block_id: 'A', evidence_id: 'E1', passage: 'GDP', evidence }
const trail: Trail = { citations: [citation, citation], notes: [{ title: 'Uncited' } as Note], activity: [] }
const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] })
const doc: JSONContent = {
  type: 'doc',
  content: [
    { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Summary' }] },
    {
      type: 'paragraph',
      content: [
        { type: 'text', text: 'Income', marks: [{ type: 'bold' }, { type: 'italic' }] },
        {
          type: 'text',
          text: ' growth ',
          marks: [{ type: 'underline' }, { type: 'link', attrs: { href: 'https://example.org/economy' } }]
        },
        { type: 'citation', attrs: { evidence_id: 'E1', label: 'Central Bank, p. 15' } },
        { type: 'hardBreak' },
        {
          type: 'text',
          text: '<img onerror="alert(1)">',
          marks: [{ type: 'link', attrs: { href: 'javascript:alert(1)' } }]
        }
      ]
    },
    {
      type: 'orderedList',
      attrs: { start: 3 },
      content: [
        { type: 'listItem', content: [paragraph('Monetary policy')] },
        { type: 'listItem', content: [paragraph('Fiscal policy')] }
      ]
    },
    {
      type: 'taskList',
      content: [{ type: 'taskItem', attrs: { checked: true }, content: [paragraph('Done')] }]
    },
    {
      type: 'table',
      content: [
        {
          type: 'tableRow',
          content: [
            { type: 'tableHeader', content: [paragraph('Indicator')] },
            { type: 'tableHeader', content: [paragraph('Change')] }
          ]
        },
        {
          type: 'tableRow',
          content: [
            { type: 'tableCell', content: [paragraph('=SUM(1,2)')] },
            { type: 'tableCell', content: [paragraph('-0.2')] }
          ]
        }
      ]
    }
  ]
}
const blocks = exportBlocks(title, doc, trail)

test('HTML preserves rich text, escapes content, filters unsafe links and includes only cited sources', () => {
  const html = standalone(title, blocks)
  expect(html).toContain('Growth &amp; trade — Ελλάδα')
  expect(html).toContain('&lt;img')
  expect(html).not.toMatch(/<img|javascript:|Uncited|Private research/)
  expect(html.match(/Annual Report/g)).toHaveLength(1)
  expect(html).toContain('<em><strong>Income</strong></em>')
  expect(html).toContain('href="https://example.org/economy"')
  expect(html).toContain('<ol start="3">')
  expect(html).toContain('<table>')
})
test('text includes Unicode and the cited version, CSV quotes data and avoids spreadsheet formula evaluation', async () => {
  const txt = await (await documentBlob('txt', title, doc, trail)).text()
  expect(txt).toContain(title)
  expect(txt).toContain('3. Monetary policy')
  expect(txt).toContain('4. Fiscal policy')
  expect(txt).toContain('[x] Done')
  expect(txt).toContain('[Central Bank, p. 15]')
  expect(txt).toContain('Annual Report')
  expect(csv(blocks)).toBe('"Indicator","Change"\r\n"\'=SUM(1,2)","-0.2"\r\n')
  expect(csv([paragraph('Line 1, "name"\nLine 2')])).toContain('"1","paragraph","Line 1, ""name""\nLine 2"')
})
test('DOCX includes real headings, numbering, tables, inline formatting and hyperlinks', async () => {
  const blob = await documentBlob('docx', title, doc, trail)
  const entries = unzipSync(new Uint8Array(await blob.arrayBuffer()))
  const xml = strFromU8(entries['word/document.xml'])
  expect(xml).toContain('Ελλάδα')
  expect(xml).toContain('Heading2')
  expect(xml).toContain('<w:numPr>')
  expect(xml).toContain('<w:tbl>')
  expect(xml).toContain('<w:b/>')
  expect(xml).toContain('<w:i/>')
  expect(xml).toContain('Annual Report')
  const rels = strFromU8(entries['word/_rels/document.xml.rels'])
  expect(rels).toContain('https://example.org/economy')
  expect(rels).not.toContain('javascript:')
})
test('PDF output is a complete binary PDF file', async () => {
  const blob = await documentBlob('pdf', title, doc, trail)
  expect(await blob.slice(0, 5).text()).toBe('%PDF-')
  expect(await blob.slice(-10).text()).toContain('%%EOF')
}, 15000)

test('snapshot exports preserve values separately from the recorded formulas', async () => {
  const { figureTrail } = await import('./figure-media')
  const attrs = {
    kind: 'table',
    sheet_id: 'S1',
    revision: 2,
    range: 'A1:B2',
    title: 'Results <2028>',
    formats: [
      [null, null],
      [null, 'percent']
    ],
    image: null,
    data: [
      ['Metric', 'Value'],
      ['Rate | (%)', 0.25]
    ],
    formulas: [
      ['Metric', 'Value'],
      ['Rate | (%)', '=1/4']
    ]
  }
  const snapshot = { type: 'doc', content: [{ type: 'figure', attrs }] }
  const html = await (await documentBlob('html', title, snapshot, trail)).text()
  expect(html).toContain('Results &lt;2028&gt; · A1:B2 · Revision 2')
  expect(html).toContain('<table>')
  expect(html).toContain('25.00%')
  expect(html).not.toContain('=1/4')
  const csv = await (await documentBlob('csv', title, snapshot, trail)).text()
  expect(csv).toBe('"Metric","Value"\r\n"Rate | (%)","0.25"\r\n')
  const proof = figureTrail(snapshot)
  expect(proof).toContain('Rate \\| (%)')
  expect(proof).toContain('=1/4')
  expect(proof).toContain('0.25')
  const graph = { type: 'doc', content: [{ type: 'figure', attrs: { ...attrs, kind: 'line' } }] }
  const chart = await (await documentBlob('html', title, graph, trail)).text()
  expect(chart).toContain('data:image/svg+xml')
  expect(chart).toContain('alt="Results &lt;2028&gt;"')
  expect(await (await documentBlob('csv', title, graph, trail)).text()).toBe(csv)
})
