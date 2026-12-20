import { expect, it } from 'vitest'
import { layout, neighborhood, cardHeight, cardWidth, type LayoutRequest, type PositionData } from './layout'

function nodes(n: number): PositionData[] {
  return Array.from({ length: n }, (_, i) => ({ key: String(i), group: i % 2 ? 'Sources' : 'Drafts' }))
}
const edges: LayoutRequest['edges'] = [
  ['0', '1'],
  ['2', '1'],
  ['2', '3'],
  ['4', '1']
]
it('keeps one and two-step neighborhoods undirected and bounded', () => {
  expect(neighborhood('0', edges, 1)).toEqual(new Set(['0', '1']))
  expect(neighborhood('0', edges, 2)).toEqual(new Set(['0', '1', '2', '4']))
  expect(neighborhood('7', edges, 2)).toEqual(new Set(['7']))
})
it('puts the hub in the center and keeps layout stable as recent items change', () => {
  const input = { nodes: nodes(5), edges, grouped: false }
  const first = layout(input)
  expect(first.points.get('1')).toEqual({ x: 0, y: 0 })
  input.nodes.reverse()
  expect(layout(input)).toEqual(first)
})
it('keeps the rest of the map still during a drag', () => {
  const input = { nodes: nodes(9), edges, grouped: false }
  const { points } = layout(input)
  input.nodes[1].x = 800
  input.nodes[1].y = 40
  const after = layout(input)
  for (const [id, point] of points) if (id !== '1') expect(after.points.get(id)).toEqual(point)
})
it('respects manual locations and keeps automatically placed items apart', () => {
  for (const size of [2, 6, 9, 10, 11, 13, 16, 19, 24, 25, 26, 123]) {
    const input = nodes(size)
    input[0] = { ...input[0], x: 42, y: 4 }
    const { points } = layout({ nodes: input, edges, grouped: false })
    expect(points.get('0')).toEqual({ x: 42, y: 4 })
    const positions = [...points.values()]
    expect(positions).toHaveLength(size)
    let touching = false
    positions.forEach((p, i) => {
      touching ||= positions
        .slice(i + 1)
        .some((q) => Math.abs(p.x - q.x) < cardWidth && Math.abs(p.y - q.y) < cardHeight)
    })
    expect(touching).toBe(false)
  }
})
it('places grouped items inside their frames without changing saved locations', () => {
  const input = nodes(35)
  input[0].x = -600
  input[0].y = 900
  const { points, frames } = layout({ nodes: input, edges, grouped: true })
  expect(frames).toHaveLength(2)
  for (const { key, group } of input) {
    const frame = frames.find((f) => f.label === group)!
    const point = points.get(key)!
    expect(point.x).toBeGreaterThan(frame.x)
    expect(point.y).toBeGreaterThan(frame.y)
    expect(point.x).toBeLessThan(frame.x + frame.w)
    expect(point.y).toBeLessThan(frame.y + frame.h)
  }
  expect(input[0]).toMatchObject({ x: -600, y: 900 })
})
it('lays out 10,000 items and 50,000 links without recursion or duplicate slots', () => {
  const links: LayoutRequest['edges'] = Array.from({ length: 50000 }, (_, i) => [
    String(i % 10000),
    String((i + 1 + Math.floor(i / 10000)) % 10000)
  ])
  const result = layout({ nodes: nodes(10000), edges: links, grouped: false })
  expect(new Set([...result.points.values()].map((p) => p.x + ':' + p.y)).size).toBe(10000)
})

it('centers the hub and balances staggered rows in medium projects', () => {
  for (let size = 10; size <= 25; size++) {
    const input = nodes(size)
    const result = layout({ nodes: input, edges, grouped: false })
    expect(result.points.get('1')).toEqual({ x: 0, y: 0 })
    const positions = [...result.points.values()]
    expect(positions.some((p) => p.y < 0)).toBe(true)
    expect(positions.some((p) => p.y > 0)).toBe(true)
    expect(positions.some((p) => p.x < 0)).toBe(true)
    expect(positions.some((p) => p.x > 0)).toBe(true)
  }
})
