<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import type { Item } from '../project'
  import { Plus } from '../icons'
  import Pin from '@lucide/svelte/icons/pin'
  import Minus from '@lucide/svelte/icons/minus'
  import Scan from '@lucide/svelte/icons/scan'
  import { keyOf, names, open, type Place } from './items'
  import Glyph from './Glyph.svelte'
  import { cardWidth, cardHeight, layout, type Layout, type LayoutRequest } from './layout'
  import { draw, palette, scene, type Relation, type Camera, type Marker, type Drag } from './draw'

  let {
    items,
    links,
    active,
    select,
    place,
    mode,
    reset,
    projectId,
    jump
  }: {
    items: Item[]
    links: Relation[]
    active: string
    select: (id: string) => void
    place: Place
    mode: string
    reset: string
    projectId: string
    jump: number
  } = $props()

  let canvas: HTMLCanvasElement
  let host: HTMLDivElement
  let geometry = $state.raw<Layout>()
  let graph = $derived(geometry ? scene(items, links, geometry) : undefined)
  let colors = $state.raw<ReturnType<typeof palette>>()
  let camera = $state.raw<Camera>({ x: 0, y: 0, z: 1 })
  let cards = $state.raw<Marker[]>([])
  let width = $state(0),
    height = $state(0),
    busy = $state(false)
  let moving = $state.raw<Drag>()
  let held = $state(false)
  let previousReset = ''
  let previousJump = -1
  let pointer: { id: number; x: number; y: number; node?: Marker; cam: Camera; moved: boolean } | undefined
  const grouping = $derived(mode !== 'connections')
  const z = $derived(camera.z)

  onMount(() => {
    const update = () => {
      colors = palette(host)
    }
    update()
    const observer = new MutationObserver(update)
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] })
    host.addEventListener('wheel', wheel, { passive: false })
    return () => {
      observer.disconnect()
      host?.removeEventListener('wheel', wheel)
    }
  })

  $effect(() => {
    const request: LayoutRequest = {
      nodes: items.map((i) => ({
        key: keyOf(i),
        x: i.x,
        y: i.y,
        group: mode === 'kind' ? names[i.kind] + 's' : i.group || 'Ungrouped'
      })),
      edges: links.map((l) => [l.a, l.b]),
      grouped: grouping
    }
    if (items.length < 160 && links.length < 650) {
      geometry = layout(request)
      busy = false
      return
    }
    busy = true
    let worker: Worker | undefined
    try {
      worker = new Worker(new URL('./layout.worker.ts', import.meta.url), { type: 'module' })
      worker.onmessage = (e: MessageEvent<Layout>) => {
        geometry = e.data
        busy = false
        worker?.terminate()
      }
      worker.onerror = () => {
        geometry = layout(request)
        busy = false
        worker?.terminate()
      }
      worker.postMessage(request)
    } catch {
      geometry = layout(request)
      busy = false
      worker?.terminate()
    }
    return () => worker?.terminate()
  })

  function fit() {
    const box = geometry?.bounds
    if (!box || !width || !height) return
    const factor = Math.min(1.08, Math.max(1, width - 56) / box.w, Math.max(1, height - 70) / box.h)
    camera = {
      x: width / 2 - (box.x + box.w / 2) * factor,
      y: height / 2 - (box.y + box.h / 2) * factor,
      z: factor
    }
  }
  function center(id: string) {
    const p = geometry?.points.get(id)
    if (!p) return
    const factor = Math.max(0.92, Math.min(1.35, camera.z))
    camera = { x: width / 2 - p.x * factor, y: height / 2 - p.y * factor, z: factor }
  }
  $effect(() => {
    if (!geometry || busy || !width || !height) return
    // Include new memberships even when a batch arrives while the map is open.
    const stamp = reset + '|' + width + '|' + height + '|' + geometry.points.size
    if (stamp !== previousReset) {
      previousReset = stamp
      fit()
    }
    if (jump !== previousJump) {
      previousJump = jump
      if (active) untrack(() => center(active))
    }
  })
  $effect(() => {
    const frame = graph,
      cam = camera,
      theme = colors,
      w = width,
      h = height,
      selected = active,
      drag = moving
    if (!frame || !theme) return
    const id = requestAnimationFrame(() => {
      cards = draw(canvas, frame, cam, theme, w, h, selected, drag)
    })
    return () => cancelAnimationFrame(id)
  })

  function zoom(change: number, x = width / 2, y = height / 2) {
    const scale = Math.min(2.2, Math.max(0.002, z * change))
    camera = { x: x - ((x - camera.x) * scale) / z, y: y - ((y - camera.y) * scale) / z, z: scale }
  }
  function wheel(e: WheelEvent) {
    e.preventDefault()
    const r = host.getBoundingClientRect()
    zoom(Math.exp(Math.min(0.55, Math.max(-0.55, -e.deltaY * 0.0025))), e.clientX - r.left, e.clientY - r.top)
  }
  function hit(e: PointerEvent) {
    if (!graph) return
    const id = (e.target as Element).closest<HTMLElement>('[data-map-key]')?.dataset.mapKey
    if (id) return graph.lookup.get(id)
    if (z >= 0.58) return
    const r = host.getBoundingClientRect(),
      x = e.clientX - r.left,
      y = e.clientY - r.top
    let best: Marker | undefined,
      distance = 14
    for (const m of graph.markers) {
      const d = Math.hypot(camera.x + m.x * z - x, camera.y + m.y * z - y)
      if (d < distance) {
        distance = d
        best = m
      }
    }
    return best
  }
  function begin(e: PointerEvent) {
    if (e.button !== 0 || !e.isPrimary || pointer) return
    const node = hit(e)
    pointer = { id: e.pointerId, x: e.clientX, y: e.clientY, node, cam: camera, moved: false }
    host.setPointerCapture(e.pointerId)
    held = true
  }
  function track(e: PointerEvent) {
    if (!pointer || pointer.id !== e.pointerId) return
    const dx = e.clientX - pointer.x,
      dy = e.clientY - pointer.y
    if (!pointer.moved && Math.hypot(dx, dy) < 4) return
    pointer.moved = true
    const { node, cam } = pointer
    if (node && !grouping && cam.z >= 0.58)
      moving = { id: node.id, x: node.x + dx / cam.z, y: node.y + dy / cam.z }
    else camera = { x: cam.x + dx, y: cam.y + dy, z: cam.z }
  }
  function cancel() {
    pointer = undefined
    held = false
    moving = undefined
  }
  async function commit(node: Marker, x: number, y: number) {
    const pos = { x: Math.round(x), y: Math.round(y) }
    if (!geometry) return
    const prev = geometry
    const points = new Map(geometry.points)
    points.set(node.id, pos)
    geometry = { ...geometry, points }
    if (!(await place(node.item, pos))) geometry = prev
  }
  function end(e: PointerEvent) {
    if (!pointer || pointer.id !== e.pointerId) return
    const { node, moved } = pointer
    if (node && moving) void commit(node, moving.x, moving.y)
    else if (!moved) {
      if (node && z < 0.58) center(node.id)
      select(node?.id || '')
    }
    cancel()
  }
  function keyboard(e: KeyboardEvent, marker: Marker) {
    if (!e.shiftKey || grouping || !graph) return
    const node = graph.lookup.get(marker.id)
    const offsets: Record<string, [number, number]> = {
      ArrowLeft: [-24, 0],
      ArrowRight: [24, 0],
      ArrowUp: [0, -24],
      ArrowDown: [0, 24]
    }
    const shift = offsets[e.key]
    if (node && shift) {
      e.preventDefault()
      void commit(node, node.x + shift[0], node.y + shift[1])
    }
  }
</script>

<div class="surface" role="region" aria-label="Project map" aria-busy={busy}>
  <div
    class={['host', { held }]}
    role="group"
    aria-label="Map items"
    bind:this={host}
    bind:clientWidth={width}
    bind:clientHeight={height}
    onpointerdown={begin}
    onpointermove={track}
    onpointerup={end}
    onpointercancel={cancel}
  >
    <canvas aria-hidden="true" bind:this={canvas}></canvas>
    {#each cards as card (card.id)}
      <button
        data-map-key={card.id}
        class={['card', { selected: active === card.id, pinned: !!card.item.pinned, movable: !grouping }]}
        aria-pressed={active === card.id}
        aria-keyshortcuts={grouping
          ? undefined
          : 'Shift+ArrowLeft Shift+ArrowRight Shift+ArrowUp Shift+ArrowDown'}
        aria-describedby={grouping ? undefined : 'map-move-help'}
        title={card.item.title}
        aria-label={names[card.item.kind] + ' · ' + (card.item.label || card.item.title)}
        style:width={cardWidth + 'px'}
        style:height={cardHeight + 'px'}
        style:transform={'translate(' +
          (card.x - (cardWidth * z) / 2) +
          'px,' +
          (card.y - (cardHeight * z) / 2) +
          'px) scale(' +
          z +
          ')'}
        onclick={(e) => {
          if (e.detail === 0) select(card.id)
        }}
        ondblclick={() => open(card.item, projectId)}
        onkeydown={(e) => keyboard(e, card)}
      >
        <Glyph kind={card.item.kind} size={16} />
        <span>
          <small>
            {names[card.item.kind]}{#if card.item.pinned}<Pin size={11} fill="currentColor" />{/if}
          </small>
          <strong>{card.item.label || card.item.title}</strong>
        </span>
      </button>
    {/each}
  </div>
  {#if busy}<span class="progress" role="status">Arranging items…</span>{/if}
  <div class="zoom">
    <button class="icon" aria-label="Zoom out" onclick={() => zoom(0.8)}><Minus size={16} /></button>
    <button class="percent" title="Actual size" onclick={() => zoom(1 / z)}>{Math.round(z * 100)}%</button>
    <button class="icon" aria-label="Zoom in" onclick={() => zoom(1.25)}><Plus size={16} /></button>
    <button class="icon" title="Fit to view" aria-label="Fit to view" onclick={fit}>
      <Scan size={16} />
    </button>
  </div>
  <span class="hint" id="map-move-help">
    {grouping
      ? 'Use Connections view to move items.'
      : z < 0.58
        ? 'Zoom in to see labels.'
        : 'Drag or use Shift + arrows to move · Scroll to zoom'}
  </span>
</div>

<style>
  .surface,
  .host {
    width: 100%;
    height: 100%;
    position: relative;
    min-width: 0;
    overflow: hidden;
    isolation: isolate;
  }
  .surface {
    background: var(--bg);
  }
  .host {
    background-image: radial-gradient(
      color-mix(in srgb, var(--muted) 24%, transparent) 0.8px,
      transparent 0.9px
    );
    background-size: 19px 19px;
    cursor: grab;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
  }
  .host.held,
  .host.held button {
    cursor: grabbing;
  }
  canvas {
    width: 100%;
    height: 100%;
    position: absolute;
    inset: 0;
  }
  .card {
    position: absolute;
    top: 0;
    left: 0;
    transform-origin: 0 0;
    border-radius: var(--radius);
    box-shadow: 0 2px 5px #15282b09;
    background: var(--surface);
    border: 1px solid var(--control-border);
    justify-content: start;
    text-align: left;
    gap: 7px;
    padding: 5px 8px;
  }
  .card.movable {
    cursor: grab;
  }
  .card:hover {
    border-color: var(--accent);
    box-shadow: 0 3px 10px #1429141c;
  }
  .card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent);
    z-index: 1;
  }
  .card span {
    min-width: 0;
  }
  small {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 5px;
    font-size: 10.5px;
    line-height: 1.2;
    color: var(--muted);
    letter-spacing: 0.035em;
    font-weight: 520;
  }
  .pinned small {
    color: var(--accent);
  }
  strong {
    font-size: 12px;
    line-height: 1.25;
    font-weight: 580;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .zoom,
  .progress,
  .hint {
    position: absolute;
    z-index: 2;
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 11px;
    color: var(--muted);
    border: 1px solid var(--line);
  }
  .zoom {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    left: var(--gap);
    bottom: 10px;
    box-shadow: 0 1px 4px #1226170b;
  }
  .percent {
    width: 49px;
    font-weight: 560;
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }
  .progress {
    top: 11px;
    left: 11px;
    padding: 6px 10px;
  }
  .hint {
    right: var(--gap);
    bottom: 10px;
    padding: 6px 9px;
    pointer-events: none;
  }
  @media (max-width: 1180px) {
    .hint {
      display: none;
    }
  }
</style>
