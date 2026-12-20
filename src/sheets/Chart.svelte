<script lang="ts">
  import { untrack } from 'svelte'
  import ChartColumn from '@lucide/svelte/icons/chart-column'
  import ChartLine from '@lucide/svelte/icons/chart-line'
  import { ChevronLeft, ChevronRight } from '../icons'
  import Dialog from '../Dialog.svelte'
  import { display, type Cells } from './model'
  import { chartData, chartGeometry } from './chart'

  let {
    range,
    values,
    cells,
    onsend,
    close
  }: {
    range: string
    values: Record<string, number | string | boolean>
    cells: Cells
    onsend?: (range: string, kind: 'bar' | 'line') => void
    close: () => void
  } = $props()

  const palette = ['var(--accent)', 'var(--violet)', 'var(--warning)', 'var(--danger)']
  let selection = $state(untrack(() => range))
  let bars = $state(false)
  const color = (i: number) =>
    palette[i] ?? 'hsl(' + Math.round(137.51 * i) + 'deg 62% var(--chart-lightness))'
  let index = $state(0)
  let width = $state(640)

  let data = $derived.by(() => {
    try {
      return { plot: chartData(selection, values, cells) }
    } catch (error) {
      return { error: (error as Error).message }
    }
  })
  let chart = $derived.by(() => {
    if (!data.plot) return { error: data.error }
    try {
      return { plot: chartGeometry(data.plot, Math.max(width, 220), bars, color) }
    } catch (error) {
      return { error: (error as Error).message }
    }
  })
  let categories = $derived(data.plot?.categories ?? [])
  let current = $derived(Math.min(index, categories.length - 1))
</script>

<Dialog title="Chart" {close}>
  <section class="sheet-chart" bind:clientWidth={width}>
    <div class="controls">
      <label>
        Range
        <input
          aria-label="Chart range"
          bind:value={selection}
          placeholder="A1:C12"
          spellcheck="false"
          oninput={() => {
            index = 0
          }}
        />
      </label>
      <div class="switch" role="group" aria-label="Chart type">
        <button aria-pressed={!bars} onclick={() => (bars = false)}><ChartLine size={16} />Line</button>
        <button aria-pressed={bars} onclick={() => (bars = true)}><ChartColumn size={16} />Bar</button>
      </div>
    </div>
    {#if chart.plot}
      {const p = $derived(chart.plot)}
      <svg
        class="plot"
        role="img"
        aria-label={(bars ? 'Bar' : 'Line') + ' chart for ' + selection}
        viewBox={'0 0 ' + Math.max(220, width) + ' ' + p.height}
        onpointermove={(event) => {
          const pos = event.clientX - event.currentTarget.getBoundingClientRect().left
          index = Math.max(0, Math.min(categories.length - 1, Math.floor((pos - p.left) / p.stride)))
        }}
      >
        {#each p.ticks as tick}
          {const y = $derived(p.top + tick.fraction * (p.bottom - p.top))}
          <line
            x1={p.left}
            x2={width - 8}
            y1={y}
            y2={y}
            stroke={tick.zero ? 'var(--control-border)' : 'var(--line)'}
            stroke-dasharray={tick.zero ? 'none' : '3 4'}
          />
          <text x={p.left - 10} {y} dy=".35em" text-anchor="end">{tick.label}</text>
        {/each}
        {#each p.labels as label}
          <text x={label.position} y={p.bottom + 24} text-anchor="middle">
            <title>{label.value}</title>{label.text}
          </text>
        {/each}
        <line
          x1={p.x(current)}
          x2={p.x(current)}
          y1={p.top}
          y2={p.bottom}
          stroke="var(--control-border)"
          stroke-dasharray="3 3"
        />
        {#each p.series as series}
          {const point = $derived(series.points[current])}
          <path
            d={series.path}
            fill={bars ? series.color : 'none'}
            stroke={bars ? 'none' : series.color}
            stroke-linejoin="round"
            stroke-linecap="round"
            stroke-width="2.5"
          >
            <title>{series.label}</title>
          </path>
          {#if point}
            <circle
              cx={p.x(current)}
              cy={p.y(point.value)}
              r="4.5"
              stroke="var(--surface)"
              stroke-width="2"
              fill={series.color}
              opacity={bars ? 0 : 1}
            />
          {/if}
        {/each}
      </svg>
      <div class="readout">
        <div class="inspect">
          <strong>{categories[current]}</strong>
          {#if categories.length > 1}
            <span>{current + 1} / {categories.length}</span>
            <button
              class="icon"
              aria-label="Previous category"
              disabled={current === 0}
              onclick={() => (index = current - 1)}
            >
              <ChevronLeft size={16} />
            </button>
            <button
              class="icon"
              aria-label="Next category"
              disabled={current === categories.length - 1}
              onclick={() => (index = current + 1)}
            >
              <ChevronRight size={16} />
            </button>
          {/if}
        </div>
        <div class="legend" aria-live="polite">
          {#each p.series as series}
            {const point = $derived(series.points[current])}
            <div title={point?.id}>
              <i style:background={series.color}></i>
              <span>{series.label}</span>
              <strong>{point ? display(point.value, cells[point.id]) : '—'}</strong>
            </div>
          {/each}
        </div>
      </div>
      {#if onsend}
        <div class="actions">
          <button
            class="primary"
            onclick={() => onsend?.(selection.toUpperCase().replace(/[\s$]/g, ''), bars ? 'bar' : 'line')}
          >
            Send to document
          </button>
        </div>
      {/if}
    {:else}
      <p role="alert">{chart.error}</p>
    {/if}
  </section>
</Dialog>

<style>
  :global(dialog:has(.sheet-chart)) {
    width: min(760px, calc(100vw - 24px));
    max-height: calc(100dvh - 36px);
  }
  .sheet-chart {
    --chart-lightness: 35%;
  }
  :global([data-theme='dark']) .sheet-chart {
    --chart-lightness: 73%;
  }
  .controls,
  label,
  .switch,
  .inspect,
  .legend div {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .controls {
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 13px;
  }
  label {
    font-weight: 530;
    min-width: 0;
  }
  input {
    font:
      500 13px Inter,
      sans-serif;
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: 8px;
    padding: 8px 10px;
    width: 138px;
    min-width: 0;
  }
  .switch {
    background: var(--paper);
    border: 1px solid var(--line);
    border-radius: 9px;
    gap: 2px;
    padding: 3px;
  }
  .switch button {
    padding: 5px 10px;
    border-radius: 6px;
    font-weight: 540;
    font-size: 12px;
  }
  .switch button:hover {
    background: var(--hover);
  }
  .switch button[aria-pressed='true'] {
    color: var(--on-accent);
    background: var(--accent);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    margin-top: 16px;
  }
  .plot {
    display: block;
    width: 100%;
    margin: 18px 0 8px;
    cursor: crosshair;
    touch-action: pan-y;
  }
  text {
    fill: var(--muted);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .readout {
    padding: 9px 16px 13px;
    background: var(--paper);
    border-radius: 12px;
    font-size: 13px;
    line-height: 1.4;
    font-variant-numeric: tabular-nums;
  }
  .inspect {
    min-height: 31px;
    gap: 3px;
  }
  .inspect strong {
    margin-right: auto;
    overflow-wrap: anywhere;
  }
  .inspect span {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    margin-right: 5px;
  }
  .legend {
    border-top: 1px solid var(--line);
    padding-top: 10px;
    margin-top: 4px;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(235px, 100%), 1fr));
    column-gap: 30px;
    row-gap: 6px;
  }
  .legend div {
    min-width: 0;
  }
  i {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    flex: none;
  }
  .legend span {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .legend strong {
    margin-left: auto;
    overflow-wrap: anywhere;
  }
  strong {
    font-weight: 600;
  }
  p {
    margin: 28px 0 10px;
    color: var(--danger);
    font-size: 13px;
  }
</style>
