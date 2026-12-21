import type { Item, Kind } from '../project'
import { kinds, keyOf } from './items'
import { cardWidth, cardHeight, type Layout, type Point } from './layout'

export type Relation = { a: string; b: string; label: string; manual: boolean }
export type Camera = Point & { z: number }
export type Marker = Point & { id: string; item: Item }
export type Drag = Point & { id: string }

export function palette(root: HTMLElement) {
  const css = getComputedStyle(root)
  const token = (name: string) => css.getPropertyValue('--' + name).trim()
  const tones = ['accent', 'violet', 'warning', 'success', 'muted', 'danger', 'accent']
  return {
    ink: token('ink'),
    muted: token('muted'),
    line: token('control-border'),
    surface: token('surface'),
    accent: token('accent'),
    violet: token('violet'),
    tint: token('tint'),
    tone: Object.fromEntries(kinds.map((kind, i) => [kind, token(tones[i])])) as Record<Kind, string>
  }
}

export function scene(items: Item[], links: Relation[], layout: Layout) {
  const markers = items.flatMap((item) => {
    const id = keyOf(item),
      point = layout.points.get(id)
    return point ? [{ item, id, ...point }] : []
  })
  const lookup = new Map(markers.map((m) => [m.id, m]))
  const edges = links.flatMap((link) => {
    const start = lookup.get(link.a),
      end = lookup.get(link.b)
    return start && end ? [{ start, end, manual: link.manual, label: link.label }] : []
  })
  return { markers, lookup, edges, layout }
}
export type Scene = ReturnType<typeof scene>

// Try shallow bends only if a straight link would disappear behind a card.
// Coordinates here are in project units, independent of the current zoom.
function bend(a: Drag, b: Drag, markers: Marker[], moving?: Drag) {
  const dx = b.x - a.x,
    dy = b.y - a.y
  const len = Math.hypot(dx, dy)
  if (len < 220) return
  const midX = (a.x + b.x) / 2,
    midY = (a.y + b.y) / 2
  for (const offset of [0, 112, -112, 185, -185]) {
    const x = midX - (offset * dy) / len,
      y = midY + (offset * dx) / len
    const blocked = markers.some((node) => {
      if (node.id === a.id || node.id === b.id) return false
      const p = moving?.id === node.id ? moving : node
      const steps = Math.min(40, Math.ceil(len / 23))
      for (let j = 1; j < steps; j++) {
        const t = j / steps,
          r = 1 - t
        const u = r * r * a.x + 2 * t * r * x + t * t * b.x
        const v = r * r * a.y + 2 * t * r * y + t * t * b.y
        if (Math.abs(u - p.x) < cardWidth / 2 + 9 && Math.abs(v - p.y) < cardHeight / 2 + 9) return true
      }
      return false
    })
    if (!blocked) return offset ? { x, y } : undefined
  }
}

export function draw(
  canvas: HTMLCanvasElement,
  graph: Scene,
  cam: Camera,
  theme: ReturnType<typeof palette>,
  width: number,
  height: number,
  active: string,
  moving?: Drag
) {
  const ctx = canvas.getContext('2d')
  if (!ctx || !width || !height) return []
  const pixel = Math.min(window.devicePixelRatio || 1, 2)
  if (canvas.width !== Math.round(width * pixel)) canvas.width = Math.round(width * pixel)
  if (canvas.height !== Math.round(height * pixel)) canvas.height = Math.round(height * pixel)
  const { x, y, z } = cam
  ctx.setTransform(pixel, 0, 0, pixel, 0, 0)
  ctx.clearRect(0, 0, width, height)
  const left = -x / z,
    right = (width - x) / z,
    top = -y / z,
    bottom = (height - y) / z
  const dots = z < 0.58
  const radius = Math.max(3, 13 * z)
  for (const frame of graph.layout.frames) {
    const a = x + frame.x * z,
      b = y + frame.y * z,
      w = frame.w * z,
      h = frame.h * z
    if (a + w < 0 || b + h < 0 || a > width || b > height) continue
    ctx.fillStyle = theme.tint
    ctx.globalAlpha = 0.52
    ctx.beginPath()
    ctx.roundRect(a, b, w, h, 16 * z)
    ctx.fill()
    ctx.globalAlpha = 1
    if (w > 40) {
      ctx.fillStyle = theme.ink
      ctx.font = '600 ' + Math.min(16, Math.max(10, 13 * z)) + 'px Inter, sans-serif'
      ctx.fillText(frame.label, a + Math.min(18, 14 * z), b + Math.max(13, 27 * z), Math.max(20, w - 25))
    }
  }
  // Only on-screen cards can block a label. Cull first so dragging in a
  // large project never checks every label against every stored item.
  const cards: Marker[] = []
  if (!dots)
    for (const node of graph.markers) {
      const p = moving?.id === node.id ? moving : node
      const a = x + p.x * z,
        b = y + p.y * z
      if (a >= -cardWidth && a <= width + cardWidth && b >= -cardHeight && b <= height + cardHeight)
        cards.push({ ...node, x: a, y: b })
    }
  const dense = graph.edges.length > 2500
  const route = !dots && graph.markers.length <= 32 && graph.edges.length <= 100
  const labels: { x: number; y: number; span: number; text: string }[] = []
  let attempts = 0
  // Batch distant links by style, with a separate final pass for the active neighborhood.
  for (const mode of active ? [0, 1, 2] : [0, 1]) {
    const highlighted = mode === 2
    ctx.globalAlpha = highlighted ? 1 : active ? 0.17 : dense ? 0.23 : 0.67
    ctx.strokeStyle = highlighted ? theme.accent : mode === 1 ? theme.violet : theme.line
    ctx.lineWidth = highlighted ? 2 : mode === 1 ? 1.55 : dense ? 0.7 : 1.2
    ctx.setLineDash(mode === 1 && !dense ? [5, 4] : [])
    ctx.beginPath()
    for (const { start, end, manual, label } of graph.edges) {
      const selected = active === start.id || active === end.id
      if (mode !== (selected ? 2 : manual ? 1 : 0)) continue
      const a = moving?.id === start.id ? moving : start,
        b = moving?.id === end.id ? moving : end
      if (
        (a.x < left && b.x < left) ||
        (a.x > right && b.x > right) ||
        (a.y < top && b.y < top) ||
        (a.y > bottom && b.y > bottom)
      )
        continue
      const ax = x + a.x * z,
        ay = y + a.y * z,
        bx = x + b.x * z,
        by = y + b.y * z
      const control = route ? bend(a, b, graph.markers, moving) : undefined
      const cx = control ? x + control.x * z : (ax + bx) / 2,
        cy = control ? y + control.y * z : (ay + by) / 2
      ctx.moveTo(ax, ay)
      if (control) ctx.quadraticCurveTo(cx, cy, bx, by)
      else ctx.lineTo(bx, by)
      if (highlighted && !dots) {
        const dx = bx - ax,
          dy = by - ay
        const len = Math.hypot(dx, dy)
        if (len < 1) continue
        // Locate the entry point on the destination rectangle. A curved link
        // needs its tangent at this point for the arrowhead orientation.
        let t = 1 - Math.min((cardWidth * z) / 2 / Math.abs(dx), (cardHeight * z) / 2 / Math.abs(dy))
        if (control) {
          let lo = 0,
            hi = 1
          for (let i = 0; i < 11; i++) {
            const u = (lo + hi) / 2,
              r = 1 - u
            const inside =
              Math.abs(r * r * (ax - bx) + 2 * r * u * (cx - bx)) < (cardWidth * z) / 2 &&
              Math.abs(r * r * (ay - by) + 2 * r * u * (cy - by)) < (cardHeight * z) / 2
            if (inside) hi = u
            else lo = u
          }
          t = lo
        }
        const r = 1 - t
        const tipX = r * r * ax + 2 * r * t * cx + t * t * bx,
          tipY = r * r * ay + 2 * r * t * cy + t * t * by
        const vx = r * (cx - ax) + t * (bx - cx),
          vy = r * (cy - ay) + t * (by - cy),
          length = Math.hypot(vx, vy) || 1
        const ux = vx / length,
          uy = vy / length
        ctx.moveTo(tipX - ux * 8 - uy * 4, tipY - uy * 8 + ux * 4)
        ctx.lineTo(tipX, tipY)
        ctx.lineTo(tipX - ux * 8 + uy * 4, tipY - uy * 8 - ux * 4)
        if (label && labels.length < 8 && attempts < 30 && len > 85) {
          attempts++
          ctx.font = '500 11px Inter, sans-serif'
          const text = label.length > 19 ? label.slice(0, 18) + '…' : label
          const span = ctx.measureText(text).width
          const u = (ax + 2 * cx + bx) / 4,
            v = (ay + 2 * cy + by) / 4
          if (u < span / 2 + 7 || u > width - span / 2 - 7) continue
          for (const center of [v - 14, v + 14]) {
            if (center < 10 || center > height - 10) continue
            if (
              labels.some((l) => Math.abs(l.x - u) < (span + l.span) / 2 + 12 && Math.abs(l.y - center) < 23)
            )
              continue
            if (
              cards.some(
                (p) =>
                  Math.abs(p.x - u) < (span + cardWidth * z) / 2 + 10 &&
                  Math.abs(p.y - center) < (cardHeight * z) / 2 + 14
              )
            )
              continue
            labels.push({ x: u, y: center, span, text })
            break
          }
        }
      }
    }
    ctx.stroke()
  }
  ctx.globalAlpha = 1
  ctx.setLineDash([])
  for (const label of labels) {
    const left = label.x - label.span / 2
    ctx.fillStyle = theme.surface
    ctx.fillRect(left - 4, label.y - 9, label.span + 8, 18)
    ctx.fillStyle = theme.accent
    ctx.fillText(label.text, left, label.y + 4)
  }
  if (dots)
    for (const node of graph.markers) {
      const p = moving?.id === node.id ? moving : node
      const a = x + p.x * z,
        b = y + p.y * z
      if (a < -cardWidth || a > width + cardWidth || b < -cardHeight || b > height + cardHeight) continue
      ctx.beginPath()
      ctx.arc(a, b, radius, 0, Math.PI * 2)
      ctx.fillStyle = theme.tone[node.item.kind]
      ctx.fill()
      if (active === node.id || node.item.pinned) {
        ctx.beginPath()
        ctx.arc(a, b, radius + 2, 0, Math.PI * 2)
        ctx.lineWidth = active === node.id ? 2.5 : 1
        ctx.strokeStyle = theme.ink
        ctx.stroke()
      }
    }
  return cards
}
