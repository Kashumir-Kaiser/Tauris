<script lang="ts">
  import { onMount, tick } from 'svelte'
  import Minus from '@lucide/svelte/icons/minus'
  import Plus from '@lucide/svelte/icons/plus'
  import ArrowRight from '@lucide/svelte/icons/arrow-right'
  import X from '@lucide/svelte/icons/x'
  import Search from '@lucide/svelte/icons/search'
  import { address, position, colNames, rows, columns, display } from '../src/sheets/model'
  import { imageURL, type Sheet } from './phone'
  import Picture from './Picture.svelte'

  let {
    sheet,
    zoom,
    resize,
    initial,
    jump,
    remember
  }: {
    sheet: Sheet
    zoom: number
    resize: (n: number) => void
    initial?: [number, number]
    jump?: string
    remember: (y: number, x: number) => void
  } = $props()
  let view: HTMLDivElement
  let chooser: HTMLDialogElement
  let field: HTMLInputElement
  let typed = $state('')
  let invalid = $state(false)
  let selected = $state('A1')
  let selectedCell = $derived(sheet.cells[selected])
  let active = $derived(position(selected))
  let x = $state(0),
    y = $state(0),
    width = $state(0),
    height = $state(0)
  let rowHeight = $derived(Math.round((40 * zoom) / 100))
  let offsets = $derived.by(() => {
    const xs = [0]
    for (let c = 0; c < columns; c++)
      xs.push(xs[c] + Math.max(56, Math.round(((sheet.widths[c] ?? 115) * zoom) / 100)))
    return xs
  })
  const top = 33,
    side = 49
  let visibleRows = $derived(
    range(Math.floor(y / rowHeight) - 3, Math.ceil((y + height) / rowHeight) + 3, rows)
  )
  let visibleCols = $derived(range(colAt(x) - 1, colAt(x + width) + 1, columns))
  function range(lo: number, hi: number, limit: number) {
    const first = Math.max(0, lo)
    return Array.from({ length: Math.min(limit, hi + 1) - first }, (_, i) => i + first)
  }
  function colAt(pixel: number) {
    let c = 0
    while (c < columns - 1 && offsets[c + 1] <= pixel) c++
    return c
  }
  function values(cell?: Sheet['cells'][string]) {
    if (!cell) return ''
    if (cell.value !== undefined) return display(cell.value, cell)
    // A financial result must belong to this exact saved revision.
    if (cell.raw.startsWith('=')) return 'Unavailable'
    const s = cell.raw.trim()
    if (cell.raw.startsWith("'")) return cell.raw.slice(1)
    if (/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?%?$/i.test(s)) {
      const n = s.endsWith('%') ? Number(s.slice(0, -1)) / 100 : Number(s)
      if (Number.isFinite(n)) return display(n, cell)
    }
    return cell.raw
  }
  function select(key: string) {
    const { row, col } = position(key)
    selected = address(row, col)
    const left = offsets[col],
      right = offsets[col + 1],
      start = row * rowHeight,
      end = start + rowHeight
    const w = view.clientWidth - side,
      h = view.clientHeight - top
    if (left < x || right > x + w) view.scrollLeft = left
    if (start < y || end > y + h) view.scrollTop = start
  }
  function keymove(e: KeyboardEvent) {
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(e.key)) return
    e.preventDefault()
    const dx = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0
    const dy = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0
    select(
      address(
        Math.min(rows - 1, Math.max(0, active.row + dy)),
        Math.min(columns - 1, Math.max(0, active.col + dx))
      )
    )
  }
  async function scale(n: number) {
    const row = y / rowHeight,
      col = colAt(x)
    const percent = (x - offsets[col]) / (offsets[col + 1] - offsets[col])
    resize(n)
    await tick()
    view.scrollTo(offsets[col] + percent * (offsets[col + 1] - offsets[col]), row * rowHeight)
  }
  onMount(() => {
    if (jump) {
      try {
        select(jump)
        return
      } catch {
        /* Keep the saved position for an invalid legacy range. */
      }
    }
    if (initial) view.scrollTo(initial[1], initial[0])
  })
</script>

<div class="bar">
  <button
    class="link go"
    aria-label={selected + ' · Go to cell'}
    onclick={() => {
      typed = selected
      invalid = false
      chooser.showModal()
      field.select()
    }}
  >
    <Search size={16} />{selected}
  </button>
  <span class="grow"></span>
  <button aria-label="Zoom out" disabled={zoom <= 70} onclick={() => scale(zoom - 10)}>
    <Minus size={18} />
  </button>
  <button aria-label={zoom + '% · Reset zoom'} onclick={() => scale(100)}><small>{zoom}%</small></button>
  <button aria-label="Zoom in" disabled={zoom >= 180} onclick={() => scale(zoom + 10)}>
    <Plus size={18} />
  </button>
</div>
<main>
  <div
    class="scroller"
    bind:this={view}
    bind:clientWidth={width}
    bind:clientHeight={height}
    onscroll={() => {
      x = view.scrollLeft
      y = view.scrollTop
      remember(y, x)
    }}
    onkeydown={keymove}
    role="grid"
    aria-label={sheet.title}
    aria-rowcount={rows + 1}
    aria-colcount={columns + 1}
    aria-activedescendant={visibleRows.includes(active.row) && visibleCols.includes(active.col)
      ? 'cell-' + selected
      : undefined}
    aria-readonly="true"
    tabindex="0"
  >
    <div
      class="canvas"
      style:width={side + offsets[columns] + 'px'}
      style:height={top + rowHeight * rows + 'px'}
      style:font-size={Math.max(12, (14 * zoom) / 100) + 'px'}
    >
      <div class="header" role="row" aria-rowindex={1}>
        <span class="corner" role="columnheader" aria-label="Row"></span>
        {#each visibleCols as col (col)}
          <span
            role="columnheader"
            class={{current:active.col === col}}
            style:left={side + offsets[col] + 'px'}
            style:width={offsets[col + 1] - offsets[col] + 'px'}
            aria-colindex={col + 2}
          >
            {colNames[col]}
          </span>
        {/each}
      </div>
      {#each visibleRows as row (row)}
        <div
          class="data"
          role="row"
          aria-rowindex={row + 2}
          style:top={top + row * rowHeight + 'px'}
          style:height={rowHeight + 'px'}
        >
          <span class={{current:active.row === row}} role="rowheader">{row + 1}</span>
          {#each visibleCols as col (col)}
            {const id = $derived(address(row, col))}
            {const c = $derived(sheet.cells[id])}
            {const value = $derived(values(c))}
            <button
              tabindex="-1"
              role="gridcell"
              aria-colindex={col + 2}
              id={'cell-' + id}
              aria-label={id + ', ' + (c?.image?.name || value || 'Empty')}
              aria-selected={id === selected}
              class={{bold:c?.bold,italic:c?.italic,number:typeof c?.value === 'number'}}
              style:left={side + offsets[col] + 'px'}
              style:width={offsets[col + 1] - offsets[col] + 'px'}
              onclick={() => {
                selected = id
                view.focus({ preventScroll: true })
              }}
            >
              {#if c?.image}<img src={imageURL(c.image.id)} alt={c.image.name} loading="lazy" />
              {:else}<span class="ellipsis">{value}</span>{/if}
            </button>
          {/each}
        </div>
      {/each}
    </div>
  </div>
  <div class="inspect" aria-live="polite">
    <strong>{selected}</strong>
    <div class="grow">
      {#if selectedCell?.image}<Picture
          small
          src={imageURL(selectedCell.image.id)}
          title={selectedCell.image.name}
        />
      {:else}
        <div>{values(selectedCell) || 'Empty'}</div>
        {#if selectedCell?.raw.startsWith('=')}
          <code>{selectedCell.raw}</code>
          {#if selectedCell.value === undefined}<p class="small">No saved result for this revision.</p>{/if}
        {:else if selectedCell && values(selectedCell) !== selectedCell.raw}
          <small>Original · {selectedCell.raw}</small>
        {/if}
      {/if}
    </div>
  </div>
</main>
<dialog bind:this={chooser} aria-labelledby="go">
  <div class="line">
    <h2 id="go" class="grow">Go to cell</h2>
    <button aria-label="Cancel" onclick={() => chooser.close()}><X size={22} /></button>
  </div>
  <form
    class="line"
    onsubmit={(e) => {
      e.preventDefault()
      try {
        select(typed)
        chooser.close()
      } catch {
        invalid = true
      }
    }}
  >
    <input
      bind:this={field}
      bind:value={typed}
      aria-label="Cell address"
      autocapitalize="characters"
      maxlength="7"
    />
    <button type="submit" class="primary" aria-label="Go"><ArrowRight size={18} /></button>
  </form>
  {#if invalid}<p role="alert" class="danger">Enter a cell from A1 to CV10000.</p>{/if}
</dialog>

<style>
  .bar {
    min-height: 46px;
    padding-block: 1px;
  }
  .go {
    padding-inline: 8px;
  }
  .scroller {
    position: relative;
    background: var(--surface);
    overflow-anchor: none;
    flex: 1;
  }
  .canvas {
    position: relative;
    font-variant-numeric: tabular-nums;
  }
  .header {
    position: sticky;
    top: 0;
    height: 33px;
    z-index: 3;
  }
  .header span,
  .data > span,
  .data button {
    position: absolute;
    top: 0;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 0;
    border-bottom: 1px solid var(--line);
    border-right: 1px solid var(--line);
  }
  .header span,
  .data > span {
    font-size: 12px;
    color: var(--muted);
    font-weight: 550;
    background: var(--paper);
  }
  .data {
    position: absolute;
    left: 0;
    width: 100%;
  }
  .header .corner,
  .data > span {
    position: sticky;
    left: 0;
    width: 49px;
    z-index: 2;
  }
  .header .current,
  .data .current {
    color: var(--accent);
    background: var(--tint);
  }
  .data button {
    min-width: 0;
    min-height: 0;
    justify-content: flex-start;
    padding: 0 8px;
    touch-action: auto;
    text-align: left;
  }
  .data button.number {
    justify-content: flex-end;
    text-align: right;
  }
  .data button[aria-selected='true'] {
    box-shadow: inset 0 0 0 2px var(--accent);
    background: var(--tint);
  }
  .data button img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .bold {
    font-weight: 700;
  }
  .italic {
    font-style: italic;
  }
  .inspect {
    display: flex;
    gap: 16px;
    padding: 12px var(--page);
    max-height: 25vh;
    overflow: auto;
    align-items: flex-start;
    background: var(--paper);
    border-top: 1px solid var(--line);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    line-height: 1.4;
  }
  .inspect strong {
    color: var(--accent);
    font-size: 0.95rem;
    min-width: 40px;
    padding-top: 2px;
  }
  .inspect code {
    display: block;
    font-size: 0.95rem;
    margin-top: 5px;
    color: var(--muted);
  }
  dialog {
    padding: 12px 20px 20px;
  }
  form {
    margin-block: 12px;
  }
  input {
    background: var(--paper);
    flex: 1;
    min-height: 44px;
    border: 0;
    padding: 0 12px;
    border-radius: 8px;
  }
</style>
