<script lang="ts">
  import ToolStrip from '../editor/ToolStrip.svelte'
  import type { Tool } from '../editor/actions'
  import { tick, onMount } from 'svelte'
  import { fail, notify } from '../api'
  import { Undo2, Redo2, Bold, Italic, ArrowDown, FileText } from '../icons'
  import ChartLine from '@lucide/svelte/icons/chart-line'
  import Target from '@lucide/svelte/icons/target'
  import Sigma from '@lucide/svelte/icons/sigma'
  import Sort from '@lucide/svelte/icons/arrow-down-up'
  import ImagePlus from '@lucide/svelte/icons/image-plus'
  import Dialog from '../Dialog.svelte'
  import FormulaDialog from './FormulaDialog.svelte'
  import Thumbnail from './Thumbnail.svelte'
  import {
    address,
    position,
    colNames,
    columns,
    rows,
    cellLimit,
    display,
    labels,
    type Point,
    type Cell,
    type Format,
    type Sheet
  } from './model'
  import {
    box,
    used,
    forRange,
    fill,
    changed,
    shifted,
    sortSelection,
    type Edits,
    type Patch
  } from './operations'
  import { functions } from './engine'
  import { snapshotValues } from './snapshot'
  import { parseDelimited } from './io'
  import MessageSquarePlus from '@lucide/svelte/icons/message-square-plus'
  import Keyboard from '@lucide/svelte/icons/keyboard'
  import SquareFunction from '@lucide/svelte/icons/square-function'
  import Network from '@lucide/svelte/icons/network'
  import type { Issue } from '../issues/model'
  import type { Figure } from './figure'

  let {
    sheet,
    onedit,
    issueRows,
    issueActive,
    onissue,
    onconnections,
    onsave,
    onsend
  }: {
    sheet: Sheet
    onedit: (patch: Edits) => void
    issueRows: Issue[]
    issueActive?: string
    onissue: (id?: string) => void
    onconnections: () => void
    onsave: () => Promise<void>
    onsend: (range: string, kind: Figure['kind']) => void
  } = $props()
  let cells = $derived(sheet.cells),
    values = $derived(snapshotValues(cells)),
    extent = $derived(used(cells))
  let start = $state<Point>({ row: 0, col: 0 }),
    end = $state<Point>({ row: 0, col: 0 })
  let selected = $derived(box(start, end)),
    active = $derived(address(start.row, start.col)),
    cell = $derived(cells[active])
  let editing = $state<'cell' | 'formula' | null>(null),
    draft = $state(''),
    moving = $state(false)
  let entry = $state<HTMLInputElement>(),
    view: HTMLDivElement
  let dialog = $state<'solve' | 'functions' | 'chart' | 'sort' | 'image' | 'shortcuts' | null>(null),
    hasHeader = $state(false)
  const rowHeight = 30,
    gutter = 48,
    baseWidth = 122
  let y = $state(0),
    x = $state(0),
    height = $state(0),
    width = $state(0)
  let resize = $state<{ col: number; start: number; initial: number; value: number }>()
  let offsets = $derived.by(() => {
    const list = [gutter]
    for (let c = 0; c < columns; c++)
      list.push(list[c] + (resize?.col === c ? resize.value : (sheet.widths[c] ?? baseWidth)))
    return list
  })
  function between(first: number, last: number) {
    return Array.from({ length: last - first + 1 }, (_, i) => first + i)
  }
  let visibleRows = $derived(
    between(
      Math.max(0, Math.floor(y / rowHeight) - 4),
      Math.min(rows - 1, Math.ceil((y + height) / rowHeight) + 4)
    )
  )
  let visibleCols = $derived(
    between(
      Math.max(0, offsets.findIndex((n) => n > x) - 2),
      Math.min(columns - 1, Math.max(0, offsets.findLastIndex((n) => n < x + width) + 1))
    )
  )
  // Keep an offscreen selection anchor in the accessibility tree without
  // rendering all the cells between the viewport and its original position.
  function includeAnchor(indices: number[], anchor: number) {
    if (anchor < indices[0]) return [anchor, ...indices]
    if (anchor > indices[indices.length - 1]) return [...indices, anchor]
    return indices
  }
  const mountedRows = $derived(includeAnchor(visibleRows, start.row))
  const mountedCols = $derived(includeAnchor(visibleCols, start.col))
  // Restrict overlays to the mounted grid window, even for broad ranges.
  let issueRanges = $derived(
    issueRows.flatMap((i) => {
      if (!i.range) return []
      const [from, to = from] = i.range.split(':').map(position)
      return [{ ...box(from, to), issue: i }]
    })
  )
  let highlights = $derived.by(() => {
    const marks = new Map<string, Issue>()
    for (const area of issueRanges) {
      const top = Math.max(area.top, visibleRows[0]),
        bottom = Math.min(area.bottom, visibleRows.at(-1)!)
      const left = Math.max(area.left, visibleCols[0]),
        right = Math.min(area.right, visibleCols.at(-1)!)
      for (let r = top; r <= bottom; r++)
        for (let c = left; c <= right; c++) {
          const key = address(r, c)
          if (!marks.has(key) || area.issue.id === issueActive) marks.set(key, area.issue)
        }
    }
    if (!marks.has(active)) {
      const anchor = issueRanges.find(
        (r) => start.row >= r.top && start.row <= r.bottom && start.col >= r.left && start.col <= r.right
      )
      if (anchor) marks.set(active, anchor.issue)
    }
    return marks
  })
  export function selectedRange() {
    return selected.range
  }
  let formulaText = $derived(editing ? draft : (cell?.raw ?? ''))
  let hint = $derived(
    editing && draft.startsWith('=')
      ? functions.find((f) => f.name === draft.slice(1).trim().replace(/^-/, '').split('(')[0].toUpperCase())
          ?.syntax
      : null
  )
  let metrics = $derived.by(() => {
    let sum = 0,
      count = 0
    // Keep small drag selections independent of workbook size. Large,
    // potentially sparse selections only need the populated cells.
    if (selected.size > 1 && selected.size <= 1024) {
      forRange(selected, (id) => {
        const value = values[id]
        if (typeof value === 'number') {
          sum += value
          count++
        }
      })
    } else if (selected.size > 1) {
      for (const id in values) {
        const v = values[id]
        if (typeof v !== 'number') continue
        const { row, col } = position(id)
        if (inBox(row, col)) {
          sum += v
          count++
        }
      }
    }
    return { sum, count }
  })
  function inBox(r: number, c: number) {
    return r >= selected.top && r <= selected.bottom && c >= selected.left && c <= selected.right
  }
  type Item = { before: Patch; after: Patch; point: Point; size: number }
  let history = $state.raw<Item[]>([]),
    redo = $state.raw<Item[]>([])
  export function resetHistory() {
    history = []
    redo = []
  }
  function edit(patch: Patch) {
    const before: Patch = {},
      after: Patch = {}
    let size = 0
    for (const [key, v] of Object.entries(patch)) {
      const old = cells[key]
      if (JSON.stringify(old) === JSON.stringify(v)) continue
      before[key] = old
      after[key] = v
      size += 1 + (old?.raw?.length ?? 0) + (v?.raw?.length ?? 0)
    }
    if (!size) return
    const updated = changed(cells, after)
    const item = { before, after, point: { ...start }, size }
    let remaining = 4000000 - size
    let first = history.length
    while (first > 0 && first > history.length - 79 && (remaining -= history[first - 1].size) >= 0) first--
    history = [...history.slice(first), item]
    redo = []
    onedit({ cells: updated })
  }
  function undo(reverse = false) {
    commit()
    const item = (reverse ? redo : history).at(-1)
    if (!item) return
    onedit({ cells: changed(cells, reverse ? item.after : item.before) })
    if (reverse) {
      history = [...history, item]
      redo = redo.slice(0, -1)
    } else {
      redo = [...redo, item]
      history = history.slice(0, -1)
    }
    select(item.point)
  }
  function map(fn: (v: Cell) => Cell | undefined) {
    try {
      commit()
      const patch: Patch = {}
      forRange(selected, (k) => (patch[k] = fn(cells[k] ?? { raw: '' })))
      edit(patch)
      view.focus()
    } catch (e) {
      fail(e)
    }
  }
  function format(f: Format) {
    map((c) => ({ ...c, format: f }))
  }
  function decorate(key: 'bold' | 'italic') {
    const value = !cell?.[key]
    map((c) => ({ ...c, [key]: value }))
  }
  function fillDown(down = true) {
    try {
      commit()
      if (down ? selected.bottom === selected.top : selected.left === selected.right)
        return notify('Select the source and destination cells together.')
      edit(fill(cells, selected, down))
      view.focus()
    } catch (e) {
      fail(e)
    }
  }
  function sort(asc: boolean) {
    try {
      edit(sortSelection(cells, values, selected, asc, hasHeader))
      close()
    } catch (e) {
      fail(e)
    }
  }
  function reveal(p: Point) {
    if (!view) return
    if (offsets[p.col] < view.scrollLeft + gutter) view.scrollLeft = offsets[p.col] - gutter
    else if (offsets[p.col + 1] > view.scrollLeft + width) view.scrollLeft = offsets[p.col + 1] - width
    if (p.row * rowHeight < view.scrollTop) view.scrollTop = p.row * rowHeight
    else if ((p.row + 2) * rowHeight > view.scrollTop + height)
      view.scrollTop = (p.row + 2) * rowHeight - height
  }
  function select(point: Point, extend = false) {
    const p = {
      col: Math.max(0, Math.min(columns - 1, point.col)),
      row: Math.max(0, Math.min(rows - 1, point.row))
    }
    end = p
    if (!extend) start = p
    view?.focus({ preventScroll: true })
    reveal(p)
  }
  function pickHeader(col: number, row?: number) {
    commit()
    start = row === undefined ? { row: 0, col } : { row, col: 0 }
    end = row === undefined ? { row: extent.row, col } : { row, col: extent.col }
    view.focus()
  }
  export function goTo(text: string) {
    try {
      const points = text.split(':').map(position)
      if (points.length > 2) throw new Error('Use a cell address or a range, such as A1:C5.')
      commit()
      select(points[0])
      if (points[1]) select(points[1], true)
    } catch (e) {
      fail(e)
    }
  }
  function move(dr: number, dc: number, extend = false) {
    const from = extend ? end : start
    commit()
    select({ row: from.row + dr, col: from.col + dc }, extend)
  }
  export function isEditing() {
    return !!editing && draft !== (cell?.raw ?? '')
  }
  export function pendingCell() {
    return isEditing() ? { key: active, raw: draft } : undefined
  }
  export function commit() {
    if (!editing) return
    if (isEditing()) edit({ [active]: { ...cell, raw: draft } })
    editing = null
  }
  async function begin(text = cell?.raw ?? '') {
    draft = text
    editing = 'cell'
    reveal(start)
    await tick()
    entry?.focus({ preventScroll: true })
    entry?.setSelectionRange(text.length, text.length)
  }
  function insert(raw: string) {
    try {
      if (selected.size > 1 && raw.endsWith(')')) {
        const possibilities = [
          { row: selected.bottom + 1, col: selected.left },
          { row: selected.top, col: selected.right + 1 }
        ]
        const spot = possibilities.find(
          (p) => p.row < rows && p.col < columns && !cells[address(p.row, p.col)]
        )
        if (!spot) throw new Error('Leave a blank cell below or to the right of the selection.')
        select(spot)
        edit({ [address(spot.row, spot.col)]: { raw } })
      } else void begin(raw)
    } catch (e) {
      fail(e)
    }
  }
  function applySolution(key: string, value: number) {
    select(position(key))
    edit({ [key]: { ...cells[key], raw: String(value) } })
  }
  function show(mode: typeof dialog) {
    commit()
    moving = false
    dialog = mode
  }
  function close() {
    dialog = null
    void tick().then(() => {
      if (!editing && !document.querySelector('dialog[open]')) view?.focus({ preventScroll: true })
    })
  }
  function attach(image?: Cell['image']) {
    const next = { ...cell, raw: cell?.raw ?? '' }
    if (image) next.image = image
    else delete next.image
    edit({ [active]: next })
    close()
  }
  function send(range: string, kind: Figure['kind']) {
    dialog = null
    onsend(range, kind)
  }
  let referencing: { point: Point; prefix: string } | undefined
  function pointer(e: PointerEvent, r: number, c: number) {
    if (e.button !== 0 || e.target === entry) return
    if (e.pointerType === 'touch') return
    e.preventDefault()
    const point = { row: r, col: c }
    if (editing && draft.trimStart().startsWith('=') && /[=+*\-/^,;(:<>]\s*$/.test(draft)) {
      referencing = { point, prefix: draft }
      draft += address(r, c)
    } else {
      commit()
      select(point, e.shiftKey)
      moving = true
    }
  }
  let lastTouch = 0
  function tap(e: PointerEvent, r: number, c: number) {
    if (e.pointerType !== 'touch' || e.target === entry) return
    const key = address(r, c)
    const reopen = active === key && performance.now() - lastTouch < 500
    commit()
    select({ row: r, col: c })
    if (reopen) void begin()
    lastTouch = performance.now()
  }
  function extend(r: number, c: number) {
    if (moving) end = { row: r, col: c }
    if (referencing) draft = referencing.prefix + box(referencing.point, { row: r, col: c }).range
  }
  function release() {
    moving = false
    referencing = undefined
    if (resize) {
      onedit({ widths: { ...sheet.widths, [resize.col]: resize.value } })
      resize = undefined
    }
  }
  function resizeStart(e: PointerEvent, col: number) {
    e.preventDefault()
    const w = offsets[col + 1] - offsets[col]
    resize = { col, start: e.clientX, initial: w, value: w }
  }
  function resizing(e: PointerEvent) {
    if (resize)
      resize.value = Math.round(Math.max(56, Math.min(480, resize.initial + e.clientX - resize.start)))
  }
  function keys(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey,
      key = e.key.toLowerCase()
    if (e.isComposing || (e.target !== view && e.currentTarget === view && e.target !== entry)) return
    if (mod && key === 's') {
      e.preventDefault()
      void onsave()
        .then(() => notify('Sheet saved'))
        .catch(fail)
      return
    }
    // A spreadsheet is one Tab stop. Only a live in-cell editor consumes
    // Tab to commit and advance. Formula-bar Tab follows normal focus order.
    if (key === 'tab' && editing !== 'cell') return
    if (!editing && key === 'enter' && e.altKey && highlights.has(active)) {
      e.preventDefault()
      onissue(highlights.get(active)?.id)
    } else if (!editing && key === ' ' && (mod || e.shiftKey)) {
      e.preventDefault()
      if (mod) pickHeader(start.col)
      else pickHeader(0, start.row)
    } else if (!editing && e.altKey && e.shiftKey && (key === 'arrowleft' || key === 'arrowright')) {
      e.preventDefault()
      const w = offsets[start.col + 1] - offsets[start.col]
      const value = Math.max(56, Math.min(480, w + (key === 'arrowleft' ? -8 : 8)))
      onedit({ widths: { ...sheet.widths, [start.col]: value } })
    } else if (key === 'escape') {
      e.preventDefault()
      editing = null
      select(start)
    } else if (key === 'enter' || key === 'tab') {
      e.preventDefault()
      const step = e.shiftKey ? -1 : 1
      move(key === 'enter' ? step : 0, key === 'tab' ? step : 0)
    } else if (editing) return
    else if (mod) {
      switch (key) {
        case 'z':
          undo(e.shiftKey)
          break
        case 'y':
          undo(true)
          break
        case 'b':
          decorate('bold')
          break
        case 'i':
          decorate('italic')
          break
        case 'd':
          fillDown()
          break
        case 'r':
          fillDown(false)
          break
        case 'a':
          start = { row: 0, col: 0 }
          end = extent
          break
        case 'home':
          select({ row: 0, col: 0 }, e.shiftKey)
          break
        case 'end':
          select(extent, e.shiftKey)
          break
        default:
          return
      }
      e.preventDefault()
    } else if (!e.altKey) {
      switch (key) {
        case 'arrowup':
          move(-1, 0, e.shiftKey)
          break
        case 'arrowdown':
          move(1, 0, e.shiftKey)
          break
        case 'arrowleft':
          move(0, -1, e.shiftKey)
          break
        case 'arrowright':
          move(0, 1, e.shiftKey)
          break
        case 'home':
          select({ row: start.row, col: 0 }, e.shiftKey)
          break
        case 'end':
          select({ row: start.row, col: extent.col }, e.shiftKey)
          break
        case 'pageup':
        case 'pagedown':
          move((key === 'pageup' ? -1 : 1) * Math.floor(height / rowHeight), 0, e.shiftKey)
          break
        case 'backspace':
        case 'delete':
          map((c) => ({ ...c, raw: '' }))
          break
        case 'f2':
          void begin()
          break
        default:
          if (e.key.length !== 1) return
          void begin(e.key)
      }
      e.preventDefault()
    }
  }
  let clipboard:
    { text: string; row: number; col: number; data: (Cell | undefined)[][]; cut: boolean } | undefined
  function copy(e: ClipboardEvent, cut = false) {
    if (!e.clipboardData || editing) return
    try {
      if (selected.size > cellLimit) throw new Error('Copy up to 50,000 cells at a time.')
      const data = between(selected.top, selected.bottom).map((r) =>
        between(selected.left, selected.right).map((c) => cells[address(r, c)])
      )
      const text = data
        .map((row, i) =>
          row
            .map((_, j) => {
              const v = values[address(selected.top + i, selected.left + j)]
              let s = String(v ?? '')
              if (typeof v === 'string' && /^\s*[=+@-]/.test(s)) s = "'" + s
              return /[\t\n\r"]/.test(s) ? '"' + s.replaceAll('"', '""') + '"' : s
            })
            .join('\t')
        )
        .join('\n')
      clipboard = { text, data, row: selected.top, col: selected.left, cut }
      e.preventDefault()
      e.clipboardData.setData('text/plain', text)
      e.clipboardData.setData('application/x-tauris-cells', 'local')
      if (cut) map(() => undefined)
    } catch (error) {
      fail(error)
    }
  }
  function paste(e: ClipboardEvent) {
    if (editing || !e.clipboardData) return
    e.preventDefault()
    try {
      const text = e.clipboardData.getData('text/plain').replaceAll('\r\n', '\n')
      const patch: Patch = {}
      let h = 0,
        w = 0
      if (
        clipboard &&
        clipboard.text === text &&
        e.clipboardData.getData('application/x-tauris-cells') === 'local'
      ) {
        const source = clipboard
        h = source.data.length
        w = source.data[0].length
        source.data.forEach((row, i) =>
          row.forEach((c, j) => {
            patch[address(start.row + i, start.col + j)] = source.cut
              ? c
              : shifted(c, start.row - source.row, start.col - source.col)
          })
        )
      } else {
        if (!text) return
        const table = parseDelimited(text, '\t')
        h = table.length
        table.forEach((row, i) => {
          w = Math.max(w, row.length)
          if (w * h > cellLimit) throw new Error('Paste up to 50,000 cells at a time.')
          row.forEach((raw, j) => {
            const k = address(start.row + i, start.col + j)
            patch[k] = { ...cells[k], raw }
          })
        })
      }
      edit(patch)
      end = { row: start.row + h - 1, col: start.col + w - 1 }
    } catch (error) {
      fail(error)
    }
  }
  onMount(() => {
    if (matchMedia('(pointer:fine)').matches) view.focus({ preventScroll: true })
  })

  let tools: Tool[] = $derived([
    {
      name: 'Undo',
      icon: Undo2,
      group: 'history',
      shortcut: 'Ctrl+Z',
      disabled: !history.length,
      priority: 1,
      run: () => undo()
    },
    {
      name: 'Redo',
      icon: Redo2,
      group: 'history',
      shortcut: 'Ctrl+Y',
      disabled: !redo.length,
      priority: 7,
      run: () => undo(true)
    },
    {
      name: 'Bold',
      icon: Bold,
      group: 'marks',
      pressed: !!cell?.bold,
      priority: 2,
      run: () => decorate('bold')
    },
    {
      name: 'Italic',
      icon: Italic,
      group: 'marks',
      pressed: !!cell?.italic,
      priority: 6,
      run: () => decorate('italic')
    },
    {
      name: 'Functions',
      icon: Sigma,
      group: 'tools',
      priority: 3,
      captionWidth: 96,
      run: () => show('functions')
    },
    { name: 'Find X', icon: Target, group: 'tools', priority: 8, captionWidth: 78, run: () => show('solve') },
    {
      name: 'Chart',
      icon: ChartLine,
      group: 'tools',
      priority: 4,
      captionWidth: 72,
      run: () => show('chart')
    },
    {
      name: 'Picture',
      icon: ImagePlus,
      title: 'Insert or view a picture',
      group: 'tools',
      priority: 9,
      captionWidth: 83,
      run: () => show('image')
    },
    {
      name: 'Send to doc',
      icon: FileText,
      title: 'Send selection to a document',
      group: 'tools',
      priority: 10,
      captionWidth: 111,
      run: () => {
        commit()
        send(selected.range, selected.size === 1 && cell?.image ? 'image' : 'table')
      }
    },
    {
      name: 'Sort',
      icon: Sort,
      title: 'Sort selected rows',
      group: 'cells',
      priority: 11,
      captionWidth: 65,
      run: () => show('sort')
    },
    {
      name: 'Fill down',
      icon: ArrowDown,
      title: 'Fill selection down (Ctrl+D)',
      shortcut: 'Ctrl+D',
      group: 'cells',
      priority: 12,
      captionWidth: 89,
      run: () => fillDown()
    },
    {
      name: 'Add issue',
      group: 'workspace',
      icon: MessageSquarePlus,
      shortcut: 'Ctrl+Alt+M',
      priority: 5,
      caption: 'Issue',
      captionWidth: 69,
      run: () => onissue()
    },
    {
      name: 'Connections',
      title: 'Connections and backlinks',
      group: 'workspace',
      icon: Network,
      priority: 13,
      run: onconnections
    }
  ])
</script>

<svelte:window onpointerup={release} onpointercancel={release} onpointermove={resizing} onblur={release} />
<ToolStrip
  label="Sheet tools"
  {tools}
  formatLabel="Number format"
  formats={labels}
  value={cell?.format ?? 'general'}
  onformat={(value) => format(value as Format)}
/>
<div class="formula">
  <input
    class="address"
    aria-label="Cell address"
    value={selected.range}
    onfocus={(e) => e.currentTarget.select()}
    onblur={(e) => (e.currentTarget.value = selected.range)}
    onkeydown={(e) => {
      if (e.key === 'Enter') {
        e.preventDefault()
        goTo(e.currentTarget.value)
      }
      if (e.key === 'Escape') view.focus()
    }}
  />
  <button title="Insert function" aria-label="Insert function" onclick={() => show('functions')}>
    <SquareFunction size={17} />
  </button>
  <input
    spellcheck="false"
    aria-label="Formula bar"
    placeholder="Enter a value or formula"
    value={formulaText}
    maxlength="4096"
    onfocus={() => {
      draft = formulaText
      editing = 'formula'
    }}
    oninput={(e) => {
      editing = 'formula'
      draft = e.currentTarget.value
    }}
    onkeydown={keys}
    onblur={commit}
  />
</div>
<div
  class="viewport"
  role="grid"
  aria-label="Spreadsheet"
  aria-activedescendant={'cell-' + active}
  tabindex="0"
  aria-rowcount={rows + 1}
  aria-colcount={columns + 1}
  aria-describedby="sheet-selection"
  aria-multiselectable="true"
  bind:this={view}
  bind:clientHeight={height}
  bind:clientWidth={width}
  onscroll={() => {
    x = view.scrollLeft
    y = view.scrollTop
  }}
  onfocus={() => reveal(start)}
  onkeydown={keys}
  oncopy={(e) => copy(e)}
  oncut={(e) => copy(e, true)}
  onpaste={paste}
>
  <div class="world" style:width={offsets[columns] + 'px'} style:height={(rows + 1) * rowHeight + 'px'}>
    <div class="head" role="row" aria-rowindex={1}>
      <div class="corner" role="columnheader" aria-colindex={1}>
        <button
          tabindex="-1"
          title="Select used range"
          aria-label="Select used range"
          onclick={() => {
            commit()
            start = { row: 0, col: 0 }
            end = extent
            view.focus()
          }}
        ></button>
      </div>
      {#each mountedCols as c (c)}
        <div
          class={['col', { lit: c >= selected.left && c <= selected.right }]}
          role="columnheader"
          aria-colindex={c + 2}
          style:left={offsets[c] + 'px'}
          style:width={offsets[c + 1] - offsets[c] + 'px'}
        >
          <button tabindex="-1" onclick={() => pickHeader(c)}>{colNames[c]}</button>
          <button
            tabindex="-1"
            class="resizer"
            title="Drag to resize"
            aria-label={'Resize column ' + colNames[c]}
            onpointerdown={(e) => resizeStart(e, c)}
          ></button>
        </div>
      {/each}
    </div>
    {#each mountedRows as r (r)}
      <div class="row" role="row" aria-rowindex={r + 2} style:top={(r + 1) * rowHeight + 'px'}>
        <div
          class={['num', { lit: r >= selected.top && r <= selected.bottom }]}
          role="rowheader"
          aria-colindex={1}
        >
          <button tabindex="-1" onclick={() => pickHeader(0, r)}>{r + 1}</button>
        </div>
        {#each r === start.row ? mountedCols : visibleCols as c (c)}
          {const k = $derived(address(r, c))}
          {const v = $derived(values[k])}
          {const item = $derived(cells[k])}
          {const highlight = $derived(highlights.get(k))}
          {const selectedCell = $derived(inBox(r, c))}
          {const formatted = $derived(display(v, item))}
          <div
            class={[
              'cell',
              {
                active: k === active,
                editing: k === active && editing === 'cell',
                highlighted: !!highlight,
                current: !!highlight && highlight.id === issueActive,
                numeric: typeof v === 'number',
                bold: item?.bold,
                italic: item?.italic,
                fault: typeof v === 'string' && v.startsWith('#') && item?.raw.startsWith('=')
              }
            ]}
            id={'cell-' + k}
            tabindex="-1"
            role="gridcell"
            data-cell={k}
            aria-label={[
              k,
              formatted || (item?.image ? '' : 'Blank'),
              item?.image?.name,
              highlight && 'Issue, Alt+Enter'
            ]
              .filter(Boolean)
              .join(', ')}
            aria-selected={selectedCell}
            aria-colindex={c + 2}
            title={item?.raw ?? ''}
            style:left={offsets[c] + 'px'}
            style:width={offsets[c + 1] - offsets[c] + 'px'}
            onpointerdown={(e) => pointer(e, r, c)}
            onpointerup={(e) => tap(e, r, c)}
            onpointerenter={() => extend(r, c)}
            ondblclick={(e) => {
              if (e.target !== entry) void begin()
            }}
          >
            {#if highlight}
              <button
                class="issue-dot"
                tabindex="-1"
                title={highlight.body.slice(0, 160)}
                aria-label={'Open issue at ' + k}
                onpointerdown={(e) => e.stopPropagation()}
                onpointerup={(e) => e.stopPropagation()}
                onclick={(e) => {
                  e.stopPropagation()
                  onissue(highlight?.id)
                }}
              ></button>
            {/if}
            {#if k === active && editing === 'cell'}
              <input
                class="entry"
                bind:this={entry}
                bind:value={draft}
                spellcheck="false"
                maxlength="4096"
                aria-label={'Edit ' + active}
                style:width={Math.max(
                  offsets[start.col + 1] - offsets[start.col],
                  Math.min(540, 12 + draft.length * 8, width - gutter)
                ) + 'px'}
                onblur={commit}
              />
            {:else}
              {#if item?.image}<Thumbnail image={item.image} />{/if}
              {formatted}
            {/if}
          </div>
        {/each}
      </div>
    {/each}
  </div>
</div>
<footer>
  <span id="sheet-selection" class="address" aria-live="polite" aria-atomic="true">{selected.range}</span>
  {#if hint}<span class="clip">{hint}</span>
  {:else if cell?.image}<button onclick={() => show('image')} class="clip">
      View picture · {cell.image.name}
    </button>
  {:else if selected.size === 1}
    <span class="clip">
      Type to enter a value · Double-click to edit<span class="hint-extra"> · Drag to select a range</span>
    </span>
  {:else}
    <span class="clip">{selected.size.toLocaleString()} cells</span>
    {#if metrics.count}
      <span class="spacer"></span>
      <span class="clip">
        Average <strong>{display(metrics.sum / metrics.count, { raw: '', format: 'number' })}</strong>
      </span>
      <span class="clip">Sum <strong>{display(metrics.sum, { raw: '', format: 'number' })}</strong></span>
    {/if}
  {/if}
  <button
    class="shortcuts"
    title="Keyboard shortcuts"
    aria-label="Keyboard shortcuts"
    onclick={() => show('shortcuts')}
  >
    <Keyboard size={16} /><span class="hint-extra">Shortcuts</span>
  </button>
</footer>
{#if dialog === 'shortcuts'}
  <Dialog title="Keyboard shortcuts" {close}>
    <dl class="keys">
      <dt>Arrow keys</dt>
      <dd>Move between cells</dd>
      <dt>Shift + arrows</dt>
      <dd>Extend selection</dd>
      <dt>Tab / Shift + Tab</dt>
      <dd>Leave the grid, or save an in-cell edit and move across</dd>
      <dt>Enter / Shift + Enter</dt>
      <dd>Save and move down or up</dd>
      <dt>F2 / Escape</dt>
      <dd>Edit cell or cancel editing</dd>
      <dt>Shift + Space</dt>
      <dd>Select row</dd>
      <dt>Ctrl + Space</dt>
      <dd>Select column</dd>
      <dt>Alt + Shift + ← / →</dt>
      <dd>Resize column</dd>
      <dt>Alt + Enter</dt>
      <dd>Open the issue at this cell</dd>
      <dt>Ctrl + Alt + M</dt>
      <dd>Add an issue</dd>
    </dl>
  </Dialog>
{:else if dialog === 'functions' || dialog === 'solve'}
  <FormulaDialog
    mode={dialog}
    {cells}
    {active}
    range={selected.range}
    oninsert={insert}
    onapply={applySolution}
    {close}
  />
{:else if dialog === 'chart'}
  {#await import('./Chart.svelte') then { default: Chart }}
    <Chart
      {cells}
      {values}
      range={selected.size > 1 ? selected.range : box({ row: 0, col: 0 }, extent).range}
      onsend={send}
      {close}
    />
  {/await}
{:else if dialog === 'image'}
  {#await import('./Picture.svelte') then { default: Picture }}
    <Picture {active} image={cell?.image} onchange={attach} onsend={() => send(active, 'image')} {close} />
  {/await}
{:else if dialog === 'sort'}
  <Dialog title="Sort selection" {close}>
    <p>
      Sort rows in <strong>{selected.range}</strong> by column {colNames[selected.left]}. Only selected cells
      will move.
    </p>
    <label class="header-check">
      <input type="checkbox" bind:checked={hasHeader} />Keep the first row as a header
    </label>
    <div class="actions">
      <button class="secondary" onclick={() => sort(false)}>Descending</button><button
        class="primary"
        onclick={() => sort(true)}
      >
        Ascending
      </button>
    </div>
  </Dialog>
{/if}

<style>
  .formula,
  footer {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .formula button:hover {
    background: var(--tint);
    color: var(--accent);
  }
  .formula input:focus-visible {
    outline-offset: -2px;
  }
  .formula {
    font-size: 13px;
    height: 34px;
    flex: none;
    border-bottom: 1px solid var(--line);
  }
  .formula input,
  .entry {
    background: var(--surface);
    min-width: 0;
    outline-offset: -2px;
    outline-width: 1px;
    color: var(--ink);
    border: 0;
    padding: 5px 8px;
    height: 100%;
    flex: 1;
  }
  .formula .address {
    width: 91px;
    flex: none;
    text-align: center;
    border-right: 1px solid var(--line);
  }
  .formula button {
    width: 32px;
    color: var(--muted);
    height: 27px;
    border-radius: 5px;
  }
  .viewport {
    flex: 1;
    min-height: 0;
    overflow: auto;
    position: relative;
    user-select: none;
    outline: none;
    overscroll-behavior: contain;
    scrollbar-color: var(--control-border) var(--paper);
    font-variant-numeric: tabular-nums;
  }
  .world {
    position: relative;
    isolation: isolate;
  }
  .head,
  .row {
    height: 30px;
    position: absolute;
    left: 0;
    width: 100%;
  }
  .head {
    position: sticky;
    top: 0;
    z-index: 6;
  }
  .cell,
  .col,
  .corner,
  .num,
  .entry {
    position: absolute;
    top: 0;
    height: 30px;
    border-right: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
  }
  .col,
  .corner,
  .num {
    background: var(--paper);
    font-size: 11px;
    font-weight: 550;
    color: var(--muted);
  }
  .corner,
  .num {
    width: 48px;
    left: 0;
    position: sticky;
    z-index: 5;
    display: block;
  }
  .corner::after {
    pointer-events: none;
    content: '';
    position: absolute;
    right: 5px;
    bottom: 5px;
    border-style: solid;
    border-width: 0 0 9px 9px;
    border-color: transparent transparent var(--control-border) transparent;
  }
  .corner button,
  .col button,
  .num button {
    width: 100%;
    height: 100%;
    border-radius: 0;
  }
  .col .resizer {
    position: absolute;
    right: 0;
    top: 0;
    width: 24px;
    z-index: 1;
    cursor: col-resize;
    touch-action: none;
  }
  .resizer:hover {
    box-shadow: inset -3px 0 var(--accent);
  }
  .lit,
  .col:hover,
  .num:hover {
    background: var(--tint);
    color: var(--accent);
  }
  .cell {
    font-size: 13px;
    line-height: 29px;
    padding: 0 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre;
    cursor: cell;
    touch-action: pan-x pan-y;
  }
  .cell :global(img) {
    vertical-align: middle;
    max-height: 26px;
    max-width: 80%;
    margin-right: 4px;
    pointer-events: none;
  }
  .cell[aria-selected='true'] {
    background: color-mix(in srgb, var(--accent) 10%, var(--surface));
  }
  .cell.active {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    background: var(--surface);
    z-index: 2;
  }
  .cell.highlighted {
    padding-right: 16px;
    background: color-mix(in srgb, #e8b549 23%, var(--surface));
  }
  .cell.current {
    background: color-mix(in srgb, #e8b549 39%, var(--surface));
  }
  .cell.highlighted[aria-selected='true'] {
    box-shadow: inset 0 -2px var(--accent);
    background: color-mix(in srgb, #e8b549 25%, var(--tint));
  }
  .issue-dot {
    position: absolute;
    right: 1px;
    top: 1px;
    width: 24px;
    height: 24px;
    padding: 0;
    align-items: flex-start;
    justify-content: flex-end;
  }
  .issue-dot::before {
    content: '';
    display: block;
    border-top: 10px solid var(--warning);
    border-left: 10px solid transparent;
  }
  .issue-dot:hover::before,
  .issue-dot:focus-visible::before {
    border-width: 14px;
  }
  .cell.active::after {
    content: '';
    position: absolute;
    right: 0;
    bottom: 0;
    width: 5px;
    height: 5px;
    background: var(--accent);
  }
  .numeric {
    text-align: right;
  }
  .italic {
    font-style: italic;
    font-synthesis: style;
    color: var(--accent);
  }
  .bold {
    font-weight: 640;
    color: var(--heading);
  }
  .fault {
    color: var(--danger);
  }
  .cell.editing {
    overflow: visible;
  }
  .entry {
    left: 0;
    z-index: 4;
    font-size: 13px;
    border-radius: 0;
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  footer {
    background: var(--paper);
    padding: 0 var(--page-gutter);
    font-size: 11.5px;
    color: var(--muted);
    border-top: 1px solid var(--line);
    min-height: 32px;
    gap: 16px;
  }
  .shortcuts {
    margin-left: auto;
    min-height: 24px;
    padding-inline: 5px;
    flex: none;
  }
  .shortcuts:hover {
    color: var(--accent);
  }
  .keys {
    display: grid;
    grid-template-columns: minmax(100px, auto) 1fr;
    gap: 8px 16px;
    font-size: 13px;
  }
  .keys dd {
    margin: 0;
    color: var(--muted);
  }
  .keys dt {
    font-weight: 570;
  }
  .address,
  footer strong {
    color: var(--accent);
    font-weight: 590;
  }
  .header-check {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 16px 0;
  }
  @media (max-width: 620px) {
    .hint-extra {
      display: none;
    }
    footer {
      gap: 8px;
      padding: 0 7px;
    }
  }
</style>
