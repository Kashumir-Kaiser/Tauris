export const cardWidth = 184
export const cardHeight = 64
const dx = 236,
  dy = 116
export type Point = { x: number; y: number }
export type Frame = Point & { w: number; h: number; label: string }
export type PositionData = { key: string; group: string; x?: number | null; y?: number | null }
export type LayoutRequest = { nodes: PositionData[]; edges: [string, string][]; grouped: boolean }
export type Layout = { points: Map<string, Point>; frames: Frame[]; bounds: Frame }

function bounds(points: Point[]): Frame {
  if (!points.length) return { x: 0, y: 0, w: 1, h: 1, label: '' }
  let left = Infinity,
    top = Infinity,
    right = -Infinity,
    bottom = -Infinity
  for (const p of points) {
    left = Math.min(left, p.x)
    top = Math.min(top, p.y)
    right = Math.max(right, p.x)
    bottom = Math.max(bottom, p.y)
  }
  return {
    x: left - cardWidth / 2,
    y: top - cardHeight / 2,
    w: right - left + cardWidth,
    h: bottom - top + cardHeight,
    label: ''
  }
}

// Traverse from each component's busiest item, keeping neighbors near each other.
// A stable key ordering avoids reshuffling when only a title or timestamp changes.
function connected(nodes: PositionData[], edges: [string, string][]) {
  const adj = new Map<string, string[]>(nodes.map((n) => [n.key, []]))
  for (const [a, b] of edges) {
    if (!adj.has(a) || !adj.has(b)) continue
    adj.get(a)!.push(b)
    adj.get(b)!.push(a)
  }
  const sorted = [...adj.keys()].sort((a, b) => adj.get(b)!.length - adj.get(a)!.length || (a < b ? -1 : 1))
  const order: string[] = [],
    seen = new Set<string>()
  for (const key of sorted) {
    if (seen.has(key)) continue
    const queue = [key]
    seen.add(key)
    for (let i = 0; i < queue.length; i++) {
      const next = queue[i]
      order.push(next)
      for (const child of adj.get(next)!) {
        if (!seen.has(child)) {
          queue.push(child)
          seen.add(child)
        }
      }
    }
  }
  return order
}

// Build staggered rows around a fixed central hub. Rows with an even
// count sit half a card to one side, leaving clear diagonal approaches.
function centralSlots(size: number) {
  const counts = [
    [4, 3, 4],
    [1, 4, 3, 4, 1],
    [2, 4, 3, 4, 2],
    [3, 4, 3, 4, 3],
    [3, 4, 5, 4, 3],
    [4, 4, 5, 4, 4],
    [5, 4, 5, 4, 5],
    [5, 5, 5, 5, 5]
  ][Math.floor((size - 10) / 2)]
  const points = counts.flatMap((n, row) =>
    Array.from({ length: n }, (_, col) => ({
      x: (col - (n - 1) / 2) * dx,
      y: (row - (counts.length - 1) / 2) * dy * 1.14
    }))
  )
  const radius = (p: Point) => (p.x / dx) ** 2 + (p.y / dy) ** 2
  return points.sort((a, b) => radius(a) - radius(b)).slice(0, size)
}

// Only for small graphs. Cache the cost of each pair of slots, then
// swap neighbors to keep edges short and avoid unrelated cards.
function arrange(order: string[], edges: LayoutRequest['edges']) {
  const points = centralSlots(order.length)
  const cost = points.map((a) =>
    points.map((b) => {
      const u = (b.x - a.x) / dx,
        v = (b.y - a.y) / dy
      const length = u * u + v * v
      if (!length) return 0
      let score = length
      for (const p of points) {
        if (p === a || p === b) continue
        const x = (p.x - a.x) / dx,
          y = (p.y - a.y) / dy
        const t = (x * u + y * v) / length
        if (t > 0 && t < 1 && Math.abs(x - u * t) < 0.48 && Math.abs(y - v * t) < 0.41) score += 15
      }
      return score
    })
  )
  const ids = new Map(order.map((key, i) => [key, i]))
  const links = edges.map(([a, b]) => [ids.get(a), ids.get(b)])
  const slots = order.map((_, i) => i)
  function score() {
    let s = 0
    for (const [a, b] of links) if (a !== undefined && b !== undefined) s += cost[slots[a]][slots[b]]
    return s
  }
  let best = score()
  for (let pass = 0; pass < 4; pass++) {
    let improved = false
    for (let i = 1; i < slots.length; i++)
      for (let j = i + 1; j < slots.length; j++) {
        const a = slots[i],
          b = slots[j]
        slots[i] = b
        slots[j] = a
        const next = score()
        if (next < best - 1e-6) {
          best = next
          improved = true
        } else {
          slots[i] = a
          slots[j] = b
        }
      }
    if (!improved) break
  }
  return slots.map((i) => points[i])
}

function slot(index: number, size: number): Point {
  if (size <= 9 && index < 9) {
    const ring = [
      [0, 0],
      [-1, -0.45],
      [1, 0.45],
      [0.1, -1],
      [-0.1, 1],
      [-1, 0.55],
      [1, -0.55],
      [-1, -1.45],
      [1, 1.45]
    ]
    const [x, y] = ring[index]
    return { x: x * dx, y: y * dy }
  }
  if (size <= 9) return { x: (((index - 9) % 3) - 1) * dx, y: (2.6 + Math.floor((index - 9) / 3)) * dy }
  const cols = Math.ceil(Math.sqrt(size * 0.92))
  const row = Math.floor(index / cols)
  const col = row % 2 ? cols - 1 - (index % cols) : index % cols
  return {
    x: (col - (cols - 1) / 2 + (row % 2) * 0.15) * dx,
    y: (row - (Math.ceil(size / cols) - 1) / 2) * dy
  }
}

// Saved locations belong to the free layout only. Grouped views never overwrite them.
export function layout({ nodes, edges, grouped }: LayoutRequest): Layout {
  const order = connected(nodes, edges)
  const points = new Map<string, Point>()
  const frames: Frame[] = []
  if (grouped) {
    const labels = new Map(nodes.map((n) => [n.key, n.group]))
    const groups = new Map<string, string[]>()
    for (const id of order) {
      const key = labels.get(id)!
      if (!groups.has(key)) groups.set(key, [])
      groups.get(key)!.push(id)
    }
    let left = 0,
      top = 0,
      rowHeight = 0
    const maxWidth = Math.max(580, Math.sqrt(nodes.length) * dx * 1.25)
    for (const [label, items] of [...groups.entries()].sort(([a], [b]) => a.localeCompare(b))) {
      const columns = Math.ceil(Math.sqrt(items.length)),
        rows = Math.ceil(items.length / columns)
      const w = columns * dx,
        h = rows * dy + 34
      if (left && left + w > maxWidth) {
        top += rowHeight + 25
        rowHeight = 0
        left = 0
      }
      frames.push({ x: left, y: top, w, h, label })
      items.forEach((id, i) =>
        points.set(id, {
          x: left + ((i % columns) + 0.5) * dx,
          y: top + 34 + (Math.floor(i / columns) + 0.5) * dy
        })
      )
      left += w + 25
      rowHeight = Math.max(rowHeight, h)
    }
  } else {
    const occupied = new Map<string, Point[]>()
    const bucket = (x: number, y: number) => x + ':' + y
    for (const n of nodes) {
      if (n.x == null || n.y == null || !Number.isFinite(n.x) || !Number.isFinite(n.y)) continue
      const pos = { x: n.x, y: n.y }
      points.set(n.key, pos)
      const id = bucket(Math.floor(pos.x / dx), Math.floor(pos.y / dy))
      if (!occupied.has(id)) occupied.set(id, [])
      occupied.get(id)!.push(pos)
    }
    function blocked(p: Point) {
      if (!occupied.size) return false
      const a = Math.floor(p.x / dx),
        b = Math.floor(p.y / dy)
      for (let x = a - 1; x <= a + 1; x++)
        for (let y = b - 1; y <= b + 1; y++) {
          const group = occupied.get(bucket(x, y))
          if (
            group?.some((q) => Math.abs(p.x - q.x) < cardWidth + 10 && Math.abs(p.y - q.y) < cardHeight + 10)
          )
            return true
        }
      return false
    }
    // Keep each automatic slot stable when another item moves. Only displace
    // items directly obstructed by saved positions.
    const centered =
      order.length >= 10 && order.length <= 25 ? arrange(order, edges.slice(0, 300)) : undefined
    let overflow = order.length
    for (const [i, id] of order.entries()) {
      if (points.has(id)) continue
      let p = centered?.[i] ?? slot(i, nodes.length)
      while (blocked(p)) {
        const offset = overflow++ - order.length
        p = centered
          ? { x: ((offset % 4) - 1.5) * dx, y: (3.4 + Math.floor(offset / 4)) * dy }
          : slot(order.length + offset, nodes.length)
      }
      points.set(id, p)
    }
  }
  const box = bounds([...points.values()])
  if (grouped) {
    box.x -= 26
    box.y -= 60
    box.w += 52
    box.h += 86
  }
  return { points, frames, bounds: box }
}

export function neighborhood(start: string, edges: [string, string][], depth: number) {
  const reached = new Set([start])
  for (let i = 0; i < depth; i++) {
    const next = new Set<string>()
    for (const [a, b] of edges) {
      if (reached.has(a)) next.add(b)
      if (reached.has(b)) next.add(a)
    }
    for (const key of next) reached.add(key)
  }
  return reached
}
