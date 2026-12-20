<script lang="ts">
  import type { Figure } from '../sheets/figure'
  import type { FigureActions } from './figure'
  import { describe, figureUrl, displayCell } from './figure-media'
  import { address, position } from '../sheets/model'
  import ExternalLink from '@lucide/svelte/icons/external-link'
  import { RefreshCw, Trash2, ChevronDown, Download } from '../icons'
  import { downloadAttachment, fail } from './research'
  let { figure, blockId, actions }: { figure: Figure; blockId?: string; actions?: FigureActions } = $props()

  let source = $derived(figure.sheet_id ? actions?.source(figure.sheet_id) : undefined)
  let start = $derived(figure.range ? position(figure.range.split(':')[0]) : null)
  let changed = $derived(source && source.revision !== figure.revision)
  let updating = $state(false)
  let detailsOpen = $state(false)
  let visual = $derived(figure.kind === 'table' ? null : figureUrl(figure))

  async function refresh() {
    if (!actions || !blockId || updating) return
    updating = true
    try {
      await actions.update(blockId, figure)
    } catch (e) {
      fail(e)
    } finally {
      updating = false
    }
  }
</script>

<figure class={['snapshot', { preview: !actions }]} data-kind={figure.kind} aria-label={figure.title}>
  {#if visual}
    {#await visual}
      <div class="message">Loading figure…</div>
    {:then url}
      <img class={{ chart: figure.kind !== 'image' }} src={url} alt={figure.title} />
    {:catch error}
      <div class="message" role="alert">{String(error)}</div>
    {/await}
  {:else}
    <div class="cells">
      <table aria-label={figure.title}>
        <tbody>
          {#each figure.data as row, i}
            <tr>
              {#each row as value, j}
                {#if i === 0 && typeof value === 'string'}
                  <th>{value}</th>
                {:else}
                  <td class={{ number: typeof value === 'number' }}>{displayCell(figure, i, j)}</td>
                {/if}
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  {#if actions && blockId}
    <div class="actions">
      {#if figure.sheet_id && source !== null}
        <button type="button" onclick={() => actions?.open(figure.sheet_id!)}>
          <ExternalLink size={13} /> Open sheet
        </button>
      {:else if source === null}
        <span>Sheet removed · Snapshot retained</span>
      {/if}
      {#if changed}
        <button
          class="update"
          disabled={updating}
          title="Replace the snapshot with the latest sheet values"
          onclick={refresh}
        >
          <RefreshCw size={13} />{updating ? 'Updating…' : 'Update'}
        </button>
      {/if}
      {#if figure.image}
        <button type="button" onclick={() => downloadAttachment(figure.image!).catch(fail)}>
          <Download size={13} /> Download image
        </button>
      {/if}
      <button
        type="button"
        class="remove"
        aria-label="Remove figure"
        title="Remove figure"
        onclick={() => actions?.remove(blockId!)}
      >
        <Trash2 size={14} />
      </button>
    </div>
    <details bind:open={detailsOpen}>
      <summary>Source details <ChevronDown size={13} /></summary>
      {#if figure.sheet_id}<p>{describe(figure)}{changed ? ' · Newer revision available' : ''}</p>{/if}
      {#if figure.image}
        <p>{figure.image.name}</p>
        <p class="hash">SHA-256 · {figure.image.id}</p>
      {:else if start && detailsOpen}
        <div class="cells">
          <table aria-label="Snapshot values and formulas">
            <thead><tr><th>Cell</th><th>Value</th><th>Original entry</th></tr></thead>
            <tbody>
              {#each figure.data as row, i}
                {#each row as value, j}
                  <tr>
                    <td>{address(start.row + i, start.col + j)}</td><td>{String(value)}</td><td>
                      {figure.formulas[i][j]}
                    </td>
                  </tr>
                {/each}
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </details>
  {/if}
  <figcaption>{describe(figure)}</figcaption>
</figure>

<style>
  .snapshot {
    display: flex;
    flex-direction: column;
    margin: 20px 0;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
    font:
      400 13px/1.5 Inter,
      system-ui,
      sans-serif;
    color: var(--ink);
    white-space: normal;
  }
  .snapshot.preview {
    margin: 0;
    padding: 10px;
  }
  .snapshot .cells {
    max-height: 340px;
    overflow: auto;
    scrollbar-width: thin;
  }
  .snapshot.preview .cells {
    max-height: 240px;
  }
  .snapshot .cells table {
    border-collapse: collapse;
    table-layout: auto;
    margin: 0;
    width: 100%;
    font-variant-numeric: tabular-nums;
  }
  .snapshot .cells td,
  .snapshot .cells th {
    white-space: pre-wrap;
    text-align: left;
    min-width: 60px;
    max-width: 275px;
    overflow-wrap: anywhere;
    padding: 7px 10px;
    border: 1px solid var(--line);
  }
  .snapshot .cells th {
    background: var(--paper);
    color: var(--ink);
    font-weight: 600;
  }
  .snapshot .cells td.number {
    text-align: right;
  }
  img {
    display: block;
    max-width: 100%;
    max-height: 420px;
    object-fit: contain;
    margin: auto;
    border-radius: 6px;
  }
  img.chart {
    width: 100%;
    height: auto;
  }
  .preview img {
    max-height: 230px;
  }
  .message,
  figcaption {
    color: var(--muted);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  figcaption {
    margin-top: 10px;
  }
  .actions {
    order: 1;
    display: flex;
    align-items: center;
    gap: 5px;
    justify-content: flex-start;
    flex-wrap: wrap;
    margin-top: 9px;
  }
  .actions span {
    font-size: 12px;
    color: var(--muted);
  }
  button,
  summary {
    font-size: 12px;
    font-weight: 550;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--accent);
    cursor: pointer;
  }
  button {
    padding: 5px 7px;
    border-radius: 6px;
  }
  button:hover {
    background: var(--hover);
  }
  button.update {
    background: var(--tint);
  }
  .remove {
    margin-left: auto;
    color: var(--danger);
  }
  details {
    order: 2;
    margin-top: 8px;
    border-top: 1px solid var(--line);
    padding-top: 8px;
  }
  summary {
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary:hover {
    text-decoration: underline;
  }
  details[open] summary :global(svg) {
    transform: rotate(180deg);
  }
  .snapshot details p {
    font-size: 12px;
    margin: 9px 0;
    overflow-wrap: anywhere;
  }
  .hash {
    font-family: monospace;
  }
  @media print {
    .snapshot {
      padding: 0;
      border: 0;
      break-inside: avoid;
    }
    .snapshot .cells {
      overflow: visible;
      max-height: none;
    }
    .snapshot .cells table {
      table-layout: fixed;
    }
    .snapshot .cells td,
    .snapshot .cells th {
      min-width: 0;
      padding: 3px;
    }
    .actions,
    details {
      display: none;
    }
  }
</style>
