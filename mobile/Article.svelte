<script lang="ts">
  import { onMount, tick } from 'svelte'
  import Search from '@lucide/svelte/icons/search'
  import ChevronDown from '@lucide/svelte/icons/chevron-down'
  import ChevronUp from '@lucide/svelte/icons/chevron-up'
  import Minus from '@lucide/svelte/icons/minus'
  import Plus from '@lucide/svelte/icons/plus'
  import Table2 from '@lucide/svelte/icons/table-2'
  import X from '@lucide/svelte/icons/x'
  import List from '@lucide/svelte/icons/list'
  import type { JSONContent } from '@tiptap/core'
  import type { Figure } from '../src/sheets/figure'
  import { renderChart } from '../src/sheets/chartSvg'
  import { describe, displayCell } from '../src/editor/figure-media'
  import { span, start, level, inline } from '../src/editor/exports'
  import { show, imageURL, type Document, type Manifest, type Deadline, type Kind } from './phone'
  import Picture from './Picture.svelte'

  let {
    doc,
    manifest,
    deadlines,
    size,
    resize,
    top,
    remember
  }: {
    doc: Document
    manifest: Manifest
    deadlines: Deadline[]
    size: number
    resize: (n: number) => void
    top: number
    remember: (top: number) => void
  } = $props()
  let scroll: HTMLElement
  let paper: HTMLElement
  let input = $state<HTMLInputElement>()
  let outline: HTMLDialogElement
  let searching = $state(false)
  let term = $state('')
  let current = $state(0)
  let results = $state.raw<Range[]>([])
  const sections = $derived(doc.content.filter((b) => b.type === 'heading'))
  const linked = $derived(manifest.sheets.filter((s) => s.deadline_id && s.deadline_id === doc.deadline_id))
  const allowed = $derived(
    new Set([
      ...manifest.documents.map((f) => 'document/' + f.id),
      ...manifest.sheets.map((f) => 'sheet/' + f.id),
      ...deadlines.map((f) => 'deadline/' + f.id)
    ])
  )
  const MEDIA = 'data:image/svg+xml;charset=utf-8,'
  function headingText(node: JSONContent): string {
    return node.content ? node.content.map(headingText).join('') : inline(node).text
  }
  async function find() {
    searching = true
    await tick()
    input?.focus()
  }
  function highlight(index: number) {
    if ('highlights' in CSS) CSS.highlights.delete('match')
    else getSelection()?.removeAllRanges()
    current = index
    const range = results[index]
    if (!range) return
    if ('highlights' in CSS) CSS.highlights.set('match', new Highlight(range))
    else getSelection()?.addRange(range)
    const box = range.getBoundingClientRect()
    scroll.scrollTop += box.top - scroll.getBoundingClientRect().top - scroll.clientHeight / 3
    const table = range.startContainer.parentElement?.closest('.wide')
    if (table) table.scrollLeft += box.left - table.getBoundingClientRect().left - table.clientWidth / 3
  }
  function search(needle: string) {
    const matches: Range[] = []
    if (needle) {
      const pattern = new RegExp(needle.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi')
      for (const block of paper.querySelectorAll('p,h2,h3,h4,pre,figcaption,td,th')) {
        if (block.querySelector('p')) continue
        const content = block.textContent || ''
        if (!content) continue
        const walk = document.createTreeWalker(block, NodeFilter.SHOW_TEXT)
        let node = walk.nextNode(),
          offset = 0
        for (const m of content.matchAll(pattern)) {
          const from = m.index!,
            to = from + m[0].length
          while (node && offset + node.textContent!.length <= from) {
            offset += node.textContent!.length
            node = walk.nextNode()
          }
          if (!node) break
          const range = document.createRange()
          range.setStart(node, from - offset)
          while (node && offset + node.textContent!.length < to) {
            offset += node.textContent!.length
            node = walk.nextNode()
          }
          if (!node) break
          range.setEnd(node, to - offset)
          matches.push(range)
          if (matches.length >= 1000) break
        }
        if (matches.length >= 1000) break
      }
    }
    results = matches
    highlight(0)
  }
  $effect(() => {
    const query = term.trim()
    const wait = setTimeout(() => search(query), 140)
    return () => clearTimeout(wait)
  })
  onMount(() => {
    scroll.scrollTop = top
    return () => {
      if ('highlights' in CSS) CSS.highlights.delete('match')
    }
  })
</script>

{#snippet nodes(children: JSONContent[])}
  {#each children as node}
    {const inner = $derived(node.content ?? [])}
    {const attrs = $derived(node.attrs ?? {})}
    {#if node.type === 'heading'}
      <svelte:element this={'h' + (level(node) + 1)}>{@render nodes(inner)}</svelte:element>
    {:else if node.type === 'paragraph'}
      <p>{@render nodes(inner)}</p>
    {:else if node.type === 'text'}
      {const marks = $derived(inline(node).marks)}
      <span
        class={{bold:marks.has('bold'),italic:marks.has('italic'),strike:marks.has('strike'),underline:marks.has('underline') || marks.has('link'),code:marks.has('code')}}
      >
        {node.text}
      </span>
    {:else if node.type === 'internalLink' && allowed.has(attrs.kind + '/' + attrs.id)}
      <button class="ref" onclick={() => show(attrs.kind as Kind, attrs.id)}>{attrs.label}</button>
    {:else if node.type === 'citation' || node.type === 'internalLink'}
      <span class="citation">{inline(node).text}</span>
    {:else if node.type === 'hardBreak'}<br />
    {:else if node.type === 'horizontalRule'}<hr />
    {:else if node.type === 'bulletList' || node.type === 'taskList'}
      <ul class={{tasks:node.type === 'taskList'}}>{@render nodes(inner)}</ul>
    {:else if node.type === 'orderedList'}<ol start={start(node)}>{@render nodes(inner)}</ol>
    {:else if node.type === 'listItem' || node.type === 'taskItem'}
      <li>
        {#if node.type === 'taskItem'}<span
            class="check"
            role="img"
            aria-label={attrs.checked ? 'Done' : 'To do'}
          >
            {attrs.checked ? '☑' : '☐'}
          </span>{/if}{@render nodes(inner)}
      </li>
    {:else if node.type === 'blockquote'}<blockquote>{@render nodes(inner)}</blockquote>
    {:else if node.type === 'codeBlock'}<pre>{@render nodes(inner)}</pre>
    {:else if node.type === 'table'}
      <div class="wide">
        <table>
          <tbody>
            {#each inner as row}<tr>
                {#each row.content ?? [] as cell}
                  <svelte:element
                    this={cell.type === 'tableHeader' ? 'th' : 'td'}
                    colspan={span(cell, 'colspan')}
                    rowspan={span(cell, 'rowspan')}
                  >
                    {@render nodes(cell.content ?? [])}
                  </svelte:element>
                {/each}
              </tr>{/each}
          </tbody>
        </table>
      </div>
    {:else if node.type === 'figure'}
      {const f = $derived(attrs as Figure)}
      <figure>
        {#if f.kind === 'table'}
          <div class="wide">
            <table>
              <tbody>
                {#each f.data as row, i}
                  <tr>
                    {#each row as value, j}
                      {#if i === 0 && typeof value === 'string'}<th>{value}</th>
                      {:else}<td class={{numeric:typeof value === 'number'}}>{displayCell(f, i, j)}</td>{/if}
                    {/each}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {:else if f.kind === 'image'}
          <Picture src={imageURL(f.image?.id ?? '')} title={f.title || f.image?.name || 'Picture'} />
        {:else}
          <Picture src={MEDIA + encodeURIComponent(renderChart(f))} title={f.title || 'Chart'} />
        {/if}
        <figcaption>
          <span>{describe(f)}</span>
          {#if f.sheet_id && allowed.has('sheet/' + f.sheet_id)}
            <button class="link" onclick={() => show('sheet', f.sheet_id!, f.range?.split(':')[0])}>
              <Table2 size={16} />Open sheet
            </button>
          {/if}
        </figcaption>
      </figure>
    {:else if inner.length}
      {@render nodes(inner)}
    {/if}
  {/each}
{/snippet}

<div class="tools line">
  {#if searching}
    <label class="search">
      <Search size={17} /><input
        bind:this={input}
        bind:value={term}
        aria-label="Find in document"
        type="search"
        placeholder="Find…"
      />
    </label>
    <small aria-live="polite">
      {results.length ? current + 1 : 0}/{results.length}{results.length === 1000 ? '+' : ''}
    </small>
    <button
      aria-label="Previous result"
      disabled={!results.length}
      onclick={() => highlight((current + results.length - 1) % results.length)}
    >
      <ChevronUp size={19} />
    </button>
    <button
      aria-label="Next result"
      disabled={!results.length}
      onclick={() => highlight((current + 1) % results.length)}
    >
      <ChevronDown size={19} />
    </button>
    <button
      aria-label="Close search"
      onclick={() => {
        term = ''
        searching = false
      }}
    >
      <X size={19} />
    </button>
  {:else}
    <button aria-label="Search document" onclick={find}><Search size={19} /></button>
    {#if sections.length}<button aria-label="Document outline" onclick={() => outline.showModal()}>
        <List size={21} />
      </button>{/if}
    <span class="grow"></span>
    <button aria-label="Smaller text" disabled={size <= 14} onclick={() => resize(size - 2)}>
      <Minus size={18} />
    </button>
    <span class="sample" aria-label={'Text size ' + size + ' pixels'}>Aa</span>
    <button aria-label="Larger text" disabled={size >= 30} onclick={() => resize(size + 2)}>
      <Plus size={18} />
    </button>
  {/if}
</div>
<main class="scroller" bind:this={scroll} onscroll={() => remember(scroll.scrollTop)}>
  <div class="page">
    <article bind:this={paper} style:font-size={size + 'px'}>
      <h2 class="title">{doc.title}</h2>
      {#if doc.content.length}{@render nodes(doc.content)}{:else}<p>This document is empty.</p>{/if}
    </article>
    {#if linked.length}
      <h2 class="section">Related sheets</h2>
      {#each linked as s}<button class="row" onclick={() => show('sheet', s.id)}>
          <Table2 size={20} class="accent" /><strong>{s.title}</strong>
        </button>{/each}
    {/if}
  </div>
</main>
<dialog bind:this={outline} aria-labelledby="outline">
  <header class="bar">
    <h2 id="outline" class="grow">Outline</h2>
    <button aria-label="Close outline" onclick={() => outline.close()}><X size={20} /></button>
  </header>
  {#each sections as h, i}
    <button
      class="row"
      style:padding-left={level(h) * 16 + 'px'}
      onclick={() => {
        outline.close()
        paper.querySelectorAll('h2:not(.title),h3,h4')[i]?.scrollIntoView()
      }}
    >
      {headingText(h) || 'Heading'}
    </button>
  {/each}
</dialog>

<style>
  .tools {
    border-bottom: 1px solid var(--line);
    padding: 2px 10px;
    background: var(--surface);
    gap: 1px;
  }
  .tools small {
    margin-left: 6px;
  }
  .sample {
    font: 1.3rem var(--serif);
    padding-inline: 4px;
  }
  article {
    font-family: var(--serif);
    line-height: 1.65;
    overflow-wrap: anywhere;
    padding: 12px 2px 38px;
  }
  .title {
    font-size: 1.68em;
    letter-spacing: -0.035em;
    margin: 0 0 0.85em;
  }
  article h2:not(.title),
  article h3,
  article h4 {
    margin: 1.35em 0 0.55em;
    letter-spacing: -0.02em;
    line-height: 1.3;
  }
  article h2:not(.title) {
    font-size: 1.35em;
  }
  article h3 {
    font-size: 1.16em;
  }
  article h4 {
    font-size: 1.04em;
  }
  article p {
    margin: 0 0 0.9em;
    white-space: pre-wrap;
  }
  article li p,
  article tr p {
    margin: 0;
  }
  article ol,
  article ul {
    padding-left: 1.4em;
  }
  .tasks {
    list-style: none;
  }
  .check {
    display: inline-block;
    float: left;
    margin-left: -1.35em;
    color: var(--accent);
  }
  .bold {
    font-weight: 700;
  }
  .italic {
    font-style: italic;
  }
  .strike {
    text-decoration: line-through;
  }
  .underline {
    text-decoration: underline;
  }
  .citation {
    font:
      0.83em Inter,
      sans-serif;
    color: var(--muted);
  }
  .ref {
    display: inline;
    min-height: 0;
    min-width: 0;
    color: var(--accent);
    text-decoration: underline;
    overflow-wrap: anywhere;
    text-align: left;
  }
  .code,
  pre {
    background: var(--paper);
    font: 0.86em/1.6 monospace;
    border-radius: 4px;
    padding: 0.12em 0.28em;
  }
  pre {
    overflow: auto;
    padding: 1em;
  }
  blockquote {
    margin: 1em 0;
    padding-left: 1em;
    border-left: 3px solid var(--accent);
    color: var(--muted);
  }
  hr {
    margin: 1.5em 0;
    border: 0;
    border-top: 1px solid var(--line);
  }
  figure {
    margin: 1.2em 0;
  }
  figcaption {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    font:
      0.83rem/1.45 Inter,
      sans-serif;
    color: var(--muted);
    margin-top: 5px;
  }
  figcaption button {
    flex-shrink: 0;
  }
  .wide {
    max-width: 100%;
    overflow: auto;
  }
  table {
    font:
      0.85em/1.4 Inter,
      sans-serif;
    width: 100%;
    border-collapse: collapse;
  }
  td,
  th {
    text-align: left;
    border: 1px solid var(--line);
    padding: 7px 10px;
    min-width: 6em;
  }
  .numeric {
    text-align: right;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  th {
    background: var(--paper);
    font-weight: 600;
  }
  dialog .row {
    text-align: left;
    padding-right: 16px;
    overflow-wrap: anywhere;
  }
  dialog header {
    position: sticky;
    top: 0;
  }
  :global(::highlight(match)) {
    color: #2f2708;
    background: #ffe17b;
  }
</style>
