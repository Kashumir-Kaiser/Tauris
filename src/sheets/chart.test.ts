import { describe, expect, it } from 'vitest'
import { chartData, chartGeometry } from './chart'
import { renderChart } from './chartSvg'

describe('worksheet charts', () => {
  it('detects series names, categories and missing values in a reversed range', () => {
    const data = chartData(
      '$C$4:a1',
      {
        A1: 'Month',
        B1: 'Sales',
        C1: 'Costs',
        A2: 'Jan',
        B2: 12,
        C2: 9,
        A3: 'Feb',
        C3: 5,
        A4: 'Mar',
        B4: 0,
        C4: -2
      },
      {}
    )
    expect(data.categories).toEqual(['Jan', 'Feb', 'Mar'])
    expect(data.series.map((series) => series.label)).toEqual(['Sales', 'Costs'])
    expect(data.series[0].points.map((p) => p?.value)).toEqual([12, undefined, 0])
    const line = chartGeometry(data, 680, false, () => 'green')
    expect(line.series[0].path.match(/M/g)).toHaveLength(2)
    const bars = chartGeometry(data, 680, true, () => 'green')
    expect(bars.y(-2)).toBeGreaterThan(bars.y(0))
    expect(bars.y(0)).toBeGreaterThan(bars.y(9))
  })

  it('plots a single row or column as one series, retaining standalone numbers', () => {
    const row = chartData('A1:D1', { A1: 'Net', B1: 2, C1: -4, D1: 9 }, {})
    expect(row.series).toHaveLength(1)
    expect(row.series[0].label).toBe('Net')
    expect(row.categories).toEqual(['Column B', 'Column C', 'Column D'])
    const col = chartData('B3:B5', { B3: 4, B4: 5, B5: 6 }, {})
    expect(col.series[0].points.map((p) => p?.value)).toEqual([4, 5, 6])
    expect(col.categories).toEqual(['Row 3', 'Row 4', 'Row 5'])
    const one = chartData('A2', { A2: 0 }, {})
    const chart = chartGeometry(one, 320, false, () => 'purple')
    expect(chart.series[0].path).not.toMatch(/NaN|Infinity/)
  })

  it('uses formatted dates as category labels and recognizes percent series', () => {
    const plot = chartData(
      'A1:B2',
      { A1: 45292, B1: 0.2, A2: 45293, B2: 0.5 },
      {
        A1: { raw: '45292', format: 'date' },
        A2: { raw: '45293', format: 'date' },
        B1: { raw: '0.2', format: 'percent' },
        B2: { raw: '50%' }
      }
    )
    expect(plot.categories).toEqual(['2024-01-01', '2024-01-02'])
    expect(plot.unit).toBe('percent')
  })

  it('explains invalid selections and ranges without numbers', () => {
    expect(() => chartData('A1:C2', { A1: 'Title', B1: false, C2: '#VALUE!' }, {})).toThrow('No numbers')
    expect(() => chartData('A1:foo', {}, {})).toThrow('Enter a cell')
    expect(() => chartData('A1:CV10000', {}, {})).toThrow('50,000')
  })

  it('retains worksheet coordinates and reads saved dates without re-evaluating formulas', () => {
    const data = [
      [45292, 10],
      [45293, 50]
    ]
    const svg = renderChart({
      title: 'January',
      kind: 'line',
      range: 'G10:H11',
      data,
      formulas: [
        ['=DATE(2024,1,1)', '10'],
        ['=TODAY()', '50']
      ]
    })
    expect(svg).toContain('2024-01-01')
    expect(svg).toContain('2024-01-02')
    expect(svg).toContain('Column H')
    expect(data[0][0]).toBe(45292)
  })

  it.each(['bar', 'line'] as const)('exports a light standalone %s SVG with escaped text', (kind) => {
    const output = renderChart({
      kind,
      title: 'Sales & "costs" <q>\u0000',
      data: [
        ['Month', 'A&B'],
        ['<Jan>', 10],
        ['Feb', -3],
        ['Mar', 8]
      ]
    })
    expect(output).toMatch(/<svg [^>]*width="760" height="\d+" viewBox="0 0 760 \d+"/)
    expect(output).toContain('Sales &amp; &quot;costs&quot; &lt;q&gt;')
    expect(output).toContain('&lt;Jan&gt;')
    expect(output).toContain('A&amp;B')
    expect(output).not.toMatch(/<Jan>|<q>|\u0000|NaN|Infinity/)
    expect(output).toContain('<path')
  })
})
